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
use orchestrator_infra::redis_io::connect;
use orchestrator_infra::RedisConfig;
use orchestrator_runtime::dream_listener::run_dream_listener;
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

/// Parse `trigger` field JSON payloads out of an XREAD reply.
fn parse_xread_triggers(reply: &redis::Value) -> Vec<serde_json::Value> {
    let mut out = Vec::new();
    if let redis::Value::Array(streams) = reply {
        for stream in streams {
            if let redis::Value::Array(stream_parts) = stream {
                if let Some(redis::Value::Array(entries)) = stream_parts.get(1) {
                    for entry in entries {
                        if let redis::Value::Array(entry_parts) = entry {
                            if let Some(redis::Value::Array(fields)) = entry_parts.get(1) {
                                let mut i = 0;
                                while i + 1 < fields.len() {
                                    if let (
                                        redis::Value::BulkString(name),
                                        redis::Value::BulkString(value),
                                    ) = (&fields[i], &fields[i + 1])
                                    {
                                        if name == b"trigger" {
                                            if let Ok(s) = std::str::from_utf8(value) {
                                                if let Ok(v) =
                                                    serde_json::from_str::<serde_json::Value>(s)
                                                {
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
            }
        }
    }
    out
}

/// Extract the last stream entry ID from an XREAD reply, for use as the
/// exclusive lower bound of a subsequent XREAD BLOCK call.
fn last_entry_id_from_xread(reply: &redis::Value) -> Option<String> {
    if let redis::Value::Array(streams) = reply {
        if let Some(redis::Value::Array(stream_parts)) = streams.first() {
            if let Some(redis::Value::Array(entries)) = stream_parts.get(1) {
                if let Some(redis::Value::Array(entry_parts)) = entries.last() {
                    if let Some(redis::Value::BulkString(id_bytes)) = entry_parts.first() {
                        return std::str::from_utf8(id_bytes).ok().map(String::from);
                    }
                }
            }
        }
    }
    None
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

    let xread_reply = tokio::time::timeout(
        Duration::from_secs(30),
        redis::cmd("XREAD")
            .arg("BLOCK")
            .arg(0u64)
            .arg("STREAMS")
            .arg("agentry:dreaming:triggers")
            .arg("0")
            .query_async::<redis::Value>(&mut conn),
    )
    .await
    .unwrap_or_else(|_| panic!("no trigger received within 30 s — dream_listener did not emit"))
    .expect("XREAD BLOCK agentry:dreaming:triggers");

    let triggers = parse_xread_triggers(&xread_reply);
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

    listener.abort();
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

    let xread_reply_a = tokio::time::timeout(
        Duration::from_secs(30),
        redis::cmd("XREAD")
            .arg("BLOCK")
            .arg(0u64)
            .arg("STREAMS")
            .arg("agentry:dreaming:triggers")
            .arg("0")
            .query_async::<redis::Value>(&mut conn),
    )
    .await
    .unwrap_or_else(|_| panic!("no trigger received for A within 30 s"))
    .expect("XREAD BLOCK agentry:dreaming:triggers (round 1)");

    let after_a = parse_xread_triggers(&xread_reply_a);
    assert_eq!(after_a.len(), 1, "round 1: one trigger for A");
    assert_eq!(
        after_a[0].get("failed_brief_id").and_then(|v| v.as_str()),
        Some("brf_test_a")
    );

    let last_id_a = last_entry_id_from_xread(&xread_reply_a)
        .expect("could not extract entry ID from round-1 XREAD reply");

    // Wait for cursor to be persisted before aborting — avoids the race
    // between XADD (trigger emitted) and SET cursor in the listener.
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let cursor: Option<String> = conn
                .get("agentry:cursor:dreaming-listener")
                .await
                .ok()
                .flatten();
            if cursor.is_some() {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("cursor not persisted within 5 s (round 1)");

    listener.abort();

    // Round 2: drop the listener, write Verdict B, recreate listener.
    let vb = Verdict::new(BriefId("brf_test_b".into()), VerdictKind::Failed);
    xadd_verdict(&mut conn, &vb).await;
    let listener_conn2 = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let listener2 = tokio::spawn(run_dream_listener(listener_conn2, fresh_signing_key()));

    let xread_reply_b = tokio::time::timeout(
        Duration::from_secs(30),
        redis::cmd("XREAD")
            .arg("BLOCK")
            .arg(0u64)
            .arg("STREAMS")
            .arg("agentry:dreaming:triggers")
            .arg(last_id_a.as_str())
            .query_async::<redis::Value>(&mut conn),
    )
    .await
    .unwrap_or_else(|_| panic!("no trigger received for B within 30 s"))
    .expect("XREAD BLOCK agentry:dreaming:triggers (round 2)");

    let after_b_new = parse_xread_triggers(&xread_reply_b);
    listener2.abort();

    assert_eq!(
        after_b_new.len(),
        1,
        "round 2 emitted exactly one new trigger (for B)"
    );
    assert_eq!(
        after_b_new[0]
            .get("failed_brief_id")
            .and_then(|v| v.as_str()),
        Some("brf_test_b")
    );

    // Full stream must have exactly two entries: A from round 1, B from round 2;
    // A must not have been re-processed by round 2's listener.
    let all_triggers = read_triggers(&mut conn).await;
    assert_eq!(
        all_triggers.len(),
        2,
        "round 2: only one NEW trigger (for B); A must not be re-processed"
    );
    let ids: Vec<Option<&str>> = all_triggers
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
    // allow-sleep: bounded-duration negative property — dream_listener self-trigger guard MUST suppress emit; per boundary_signaling.md INV-no-bare-sleep exception (b).
    tokio::time::sleep(Duration::from_secs(3)).await;
    let triggers = read_triggers(&mut conn).await;
    listener.abort();

    assert!(
        triggers.is_empty(),
        "self-trigger guard must suppress emit; got {} trigger(s)",
        triggers.len()
    );
}
