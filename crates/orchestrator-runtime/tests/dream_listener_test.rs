//! Integration tests for `run_dream_listener` — Failed-verdict relay that
//! emits `brief_failed` `Trigger` envelopes onto `agentry:dreaming:triggers`.
//!
//! Live-Redis: gates on `AGENTRY_TEST_REDIS_URL` and is `#[ignore]` so the
//! workspace-wide `cargo test` pass stays green without a Redis
//! dependency. Each test pins itself to a dedicated Redis DB index (`/1`,
//! `/2`, `/3`) so all three may run in parallel without colliding on the
//! hardcoded `agentry:verdicts` / `agentry:dreaming:triggers` stream keys.
//!
//! Run with:
//! `cargo test --package orchestrator-runtime --test dream_listener_test -- --ignored`.

use ed25519_dalek::SigningKey;
use orchestrator_runtime::dream_listener::run_dream_listener;
use orchestrator_runtime::redis_io::connect;
use orchestrator_runtime::RedisConfig;
use orchestrator_types::{now, Brief, BriefId, Verdict, VerdictKind, VersionedRef};
use rand_core::OsRng;
use redis::AsyncCommands;
use std::time::Duration;

fn base_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

/// Append `/<db>` to the base URL, replacing any existing trailing
/// `/<digits>` so each test owns its own logical DB namespace.
fn url_for_db(base: &str, db: u8) -> String {
    let trimmed = base.trim_end_matches('/');
    let stripped = trimmed
        .rsplit_once('/')
        .filter(|(_, tail)| tail.chars().all(|c| c.is_ascii_digit()) && !tail.is_empty())
        .map_or(trimmed, |(head, _)| head);
    format!("{stripped}/{db}")
}

fn fresh_signing_key() -> SigningKey {
    SigningKey::generate(&mut OsRng)
}

async fn flushdb(conn: &mut redis::aio::ConnectionManager) {
    let _: redis::Value = redis::cmd("FLUSHDB")
        .query_async(conn)
        .await
        .expect("FLUSHDB");
}

async fn xadd_verdict(conn: &mut redis::aio::ConnectionManager, v: &Verdict) -> String {
    let body = serde_json::to_string(v).expect("serialize verdict");
    conn.xadd::<_, _, _, _, String>("agentry:verdicts", "*", &[("verdict", body.as_str())])
        .await
        .expect("xadd verdict")
}

/// Plant a non-dream brief body so the listener reaches the emit path:
/// Fence 2 skips a Failed verdict whose `:body` key is missing, and the
/// self-topology guard skips a dream-topology body. A non-dream body
/// clears both so the relay emits a `brief_failed` trigger.
async fn set_non_dream_body(conn: &mut redis::aio::ConnectionManager, brief_id: &str) {
    let body = serde_json::json!({
        "id": brief_id,
        "topology": { "name": "agentry-self-host-v0", "version": 1 },
        "payload": { "target_repo": "yg/agentry" },
    })
    .to_string();
    let key = format!("agentry:brief:{brief_id}:body");
    let _: () = conn.set(&key, body.as_str()).await.expect("SET brief body");
}

/// Read every `trigger` envelope on `agentry:dreaming:triggers`, parsed as
/// JSON, in stream order. Each envelope carries an inner `trigger` tag and
/// a sibling `failed_brief_id`.
async fn read_triggers(conn: &mut redis::aio::ConnectionManager) -> Vec<serde_json::Value> {
    let reply: redis::Value = redis::cmd("XRANGE")
        .arg("agentry:dreaming:triggers")
        .arg("-")
        .arg("+")
        .query_async(conn)
        .await
        .expect("XRANGE");
    let mut out = Vec::new();
    if let redis::Value::Array(entries) = reply {
        for entry in entries {
            if let redis::Value::Array(parts) = entry {
                if let Some(redis::Value::Array(fields)) = parts.get(1) {
                    let mut i = 0;
                    while i + 1 < fields.len() {
                        if let (redis::Value::BulkString(name), redis::Value::BulkString(value)) =
                            (&fields[i], &fields[i + 1])
                        {
                            if name == b"trigger" {
                                if let Ok(s) = std::str::from_utf8(value) {
                                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(s) {
                                        out.push(v);
                                    }
                                }
                            }
                        }
                        i += 2;
                    }
                }
            }
        }
    }
    out
}

async fn wait_for_triggers_at_least(
    conn: &mut redis::aio::ConnectionManager,
    n: usize,
    deadline: Duration,
) -> Vec<serde_json::Value> {
    let started = std::time::Instant::now();
    loop {
        let triggers = read_triggers(conn).await;
        if triggers.len() >= n || started.elapsed() >= deadline {
            return triggers;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Block until the listener has both emitted `n` triggers AND persisted
/// its cursor past the latest verdict. Required for the cursor-
/// persistence test: aborting the listener between XADD and SET cursor
/// would leave the cursor key un-updated and cause round 2 to re-process
/// round 1's verdict.
async fn wait_for_triggers_and_cursor(
    conn: &mut redis::aio::ConnectionManager,
    n: usize,
    deadline: Duration,
) -> Vec<serde_json::Value> {
    let started = std::time::Instant::now();
    loop {
        let triggers = read_triggers(conn).await;
        let cursor: Option<String> = conn
            .get("agentry:cursor:dreaming-listener")
            .await
            .ok()
            .flatten();
        if (triggers.len() >= n && cursor.is_some()) || started.elapsed() >= deadline {
            return triggers;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn basic_chain() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 1);
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut conn).await;

    // Plant a non-dream body so the listener reaches the emit path; Fence 2
    // would otherwise skip this Failed verdict for a missing `:body`.
    set_non_dream_body(&mut conn, "brf_test_failed").await;

    let verdict = Verdict::new(BriefId("brf_test_failed".into()), VerdictKind::Failed);
    xadd_verdict(&mut conn, &verdict).await;

    let listener_conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let listener = tokio::spawn(run_dream_listener(listener_conn, fresh_signing_key()));

    let triggers = wait_for_triggers_at_least(&mut conn, 1, Duration::from_secs(5)).await;
    listener.abort();

    assert_eq!(
        triggers.len(),
        1,
        "exactly one brief_failed trigger expected"
    );
    let envelope = &triggers[0];
    assert_eq!(
        envelope.get("trigger").and_then(|v| v.as_str()),
        Some("brief_failed")
    );
    assert_eq!(
        envelope.get("failed_brief_id").and_then(|v| v.as_str()),
        Some("brf_test_failed")
    );
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn cursor_persistence() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 2);
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut conn).await;

    // Plant non-dream bodies for both briefs so each verdict reaches the
    // emit path (Fence 2 skips a Failed verdict whose `:body` is missing).
    set_non_dream_body(&mut conn, "brf_test_a").await;
    set_non_dream_body(&mut conn, "brf_test_b").await;

    // Round 1: write Verdict A and let listener process it.
    let va = Verdict::new(BriefId("brf_test_a".into()), VerdictKind::Failed);
    xadd_verdict(&mut conn, &va).await;
    let listener_conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let listener = tokio::spawn(run_dream_listener(listener_conn, fresh_signing_key()));
    let after_a = wait_for_triggers_and_cursor(&mut conn, 1, Duration::from_secs(5)).await;
    listener.abort();
    assert_eq!(after_a.len(), 1, "round 1: one trigger for A");
    assert_eq!(
        after_a[0].get("failed_brief_id").and_then(|v| v.as_str()),
        Some("brf_test_a")
    );

    // Round 2: drop the listener, write Verdict B, recreate listener.
    let vb = Verdict::new(BriefId("brf_test_b".into()), VerdictKind::Failed);
    xadd_verdict(&mut conn, &vb).await;
    let listener_conn2 = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let listener2 = tokio::spawn(run_dream_listener(listener_conn2, fresh_signing_key()));
    let after_b = wait_for_triggers_and_cursor(&mut conn, 2, Duration::from_secs(5)).await;
    listener2.abort();

    assert_eq!(
        after_b.len(),
        2,
        "round 2: only one NEW trigger (for B); A must not be re-processed"
    );
    let ids: Vec<Option<&str>> = after_b
        .iter()
        .map(|e| e.get("failed_brief_id").and_then(|v| v.as_str()))
        .collect();
    assert_eq!(
        ids,
        vec![Some("brf_test_a"), Some("brf_test_b")],
        "exactly one trigger per distinct verdict, in stream order"
    );
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn self_trigger_guard() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 3);
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut conn).await;

    // Stash a brief body whose topology IS the dream topology — this is
    // what the listener must filter out to avoid feedback loops.
    let self_brief = Brief {
        id: BriefId("brf_dream_test".into()),
        project: None,
        topology: VersionedRef {
            name: "agentry-self-dream-v0".into(),
            version: 1,
        },
        payload: serde_json::json!({}),
        kind: None,
        contract: None,
        budget: Default::default(),
        escalation: Default::default(),
        parent_brief: None,
        cohort_labels: Vec::new(),
        redeploy_required: Vec::new(),
        submitted_by: "test".into(),
        submitted_at: now(),
    };
    let body = serde_json::to_string(&self_brief).expect("serialize brief");
    let _: () = conn
        .set("agentry:brief:brf_dream_test:body", body.as_str())
        .await
        .expect("SET brief body");

    let verdict = Verdict::new(BriefId("brf_dream_test".into()), VerdictKind::Failed);
    xadd_verdict(&mut conn, &verdict).await;

    let listener_conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let listener = tokio::spawn(run_dream_listener(listener_conn, fresh_signing_key()));

    // Give the listener enough wall time to read, classify, and persist the cursor.
    tokio::time::sleep(Duration::from_secs(3)).await;
    let triggers = read_triggers(&mut conn).await;
    listener.abort();

    assert!(
        triggers.is_empty(),
        "self-trigger guard must suppress emit; got {} trigger(s)",
        triggers.len()
    );
}
