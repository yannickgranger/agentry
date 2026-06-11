//! Integration tests for the per-brief abort CLI path (#473).
//!
//! Live-Redis like the rest of this crate's redis-integration suite:
//! gate on `AGENTRY_TEST_REDIS_URL` (default `redis://127.0.0.1:6380`)
//! and stay `#[ignore]` so the workspace-wide `cargo test` pass stays
//! green without a Redis dependency.
//!
//! Run with:
//! `cargo test --package orchestrator-runtime --test cli_abort -- --ignored`

use orchestrator_infra::config::RedisConfig;
use orchestrator_infra::{Config, Error};
use orchestrator_runtime::cli_abort::{run_per_brief_abort, ABORT_AGENT_ID};
use orchestrator_types::lifecycle::{
    BriefEvent, BriefState, BriefStateRecord, Reason, RetryBudget,
};
use orchestrator_types::run_data::RunData;
use orchestrator_types::team::NodeId;
use orchestrator_types::{now, BriefId, Event, EventKind};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;

fn test_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

fn cfg_with_url(url: &str) -> Config {
    Config {
        redis: RedisConfig::for_url(url),
        ..Config::default()
    }
}

async fn open_conn(url: &str) -> ConnectionManager {
    let client = redis::Client::open(url).expect("client");
    ConnectionManager::new(client).await.expect("conn")
}

async fn cleanup(conn: &mut ConnectionManager, brief_ids: &[&str]) {
    for id in brief_ids {
        let _: redis::RedisResult<()> = conn.del(format!("agentry:brief:{id}:state")).await;
        let _: redis::RedisResult<()> = conn.del(format!("agentry:brief:{id}:state_log")).await;
        let _: redis::RedisResult<()> = conn.del(format!("agentry:brief:{id}:trace")).await;
    }
}

fn fresh_retry() -> RetryBudget {
    RetryBudget { attempt: 1, max: 3 }
}

async fn seed_state(conn: &mut ConnectionManager, brief_id: &str, state: BriefState) {
    let record = BriefStateRecord {
        brief_id: BriefId(brief_id.into()),
        state,
        parent_brief_id: None,
        composition_role: None,
        at: now(),
    };
    let json = serde_json::to_string(&record).expect("serialize seed");
    let key = format!("agentry:brief:{brief_id}:state");
    let _: () = conn.set(&key, json.as_str()).await.expect("seed SET");
}

async fn read_state_raw(conn: &mut ConnectionManager, brief_id: &str) -> Option<String> {
    let key = format!("agentry:brief:{brief_id}:state");
    conn.get(&key).await.expect("read state")
}

async fn xlen(conn: &mut ConnectionManager, key: &str) -> i64 {
    let len: redis::RedisResult<i64> = redis::cmd("XLEN").arg(key).query_async(conn).await;
    len.unwrap_or_default()
}

async fn read_trace_brief_events(
    conn: &mut ConnectionManager,
    brief_id: &str,
) -> Vec<(String, BriefEvent)> {
    use redis::streams::StreamRangeReply;
    let key = format!("agentry:brief:{brief_id}:trace");
    let reply: redis::RedisResult<StreamRangeReply> = redis::cmd("XRANGE")
        .arg(&key)
        .arg("-")
        .arg("+")
        .query_async(conn)
        .await;
    let reply = match reply {
        Ok(r) => r,
        Err(_) => return Vec::new(),
    };
    let mut out = Vec::new();
    for entry in reply.ids {
        let agent = match entry.map.get("agent") {
            Some(redis::Value::BulkString(b)) => {
                std::str::from_utf8(b).expect("utf8 agent").to_string()
            }
            Some(redis::Value::SimpleString(s)) => s.clone(),
            _ => continue,
        };
        let body = match entry.map.get("event") {
            Some(redis::Value::BulkString(b)) => {
                std::str::from_utf8(b).expect("utf8 event").to_string()
            }
            Some(redis::Value::SimpleString(s)) => s.clone(),
            _ => continue,
        };
        let event: Event = serde_json::from_str(&body).expect("parse Event");
        if let EventKind::Event { payload } = event.kind {
            if let Ok(brief_event) = serde_json::from_value::<BriefEvent>(payload) {
                out.push((agent, brief_event));
            }
        }
    }
    out
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn abort_pushes_event_for_active_brief() {
    let Some(url) = test_redis_url() else {
        return;
    };
    let mut conn = open_conn(&url).await;
    let id = "brf_test_abort_active_001";
    cleanup(&mut conn, &[id]).await;

    let result = async {
        seed_state(
            &mut conn,
            id,
            BriefState::Walking {
                node_id: NodeId("coder-claude-agentry".into()),
                evidence: std::collections::BTreeMap::new(),
                run_data: RunData::Coder {
                    agent_id: "agt_does_not_exist_001".into(),
                },
                retry: fresh_retry(),
                prior_round_findings: vec![],
                waived_findings: vec![],
            },
        )
        .await;

        let cfg = cfg_with_url(&url);
        run_per_brief_abort(&cfg, id, true, true)
            .await
            .expect("abort must succeed for active brief");

        let entries = read_trace_brief_events(&mut conn, id).await;
        assert!(
            entries.iter().any(|(agent, ev)| {
                agent == ABORT_AGENT_ID
                    && matches!(
                        ev,
                        BriefEvent::AbortRequested { actor, .. } if actor == "operator"
                    )
            }),
            "trace stream must contain at least one AbortRequested event with actor=operator pushed by {ABORT_AGENT_ID}, got {entries:?}",
        );

        Ok::<(), String>(())
    }
    .await;

    cleanup(&mut conn, &[id]).await;
    result.expect("test body");
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn abort_terminal_brief_is_no_op() {
    let Some(url) = test_redis_url() else {
        return;
    };
    let mut conn = open_conn(&url).await;
    let id = "brf_test_abort_terminal_001";
    cleanup(&mut conn, &[id]).await;

    let result = async {
        seed_state(
            &mut conn,
            id,
            BriefState::Failed {
                reason: Reason::BudgetExhausted,
            },
        )
        .await;

        let trace_key = format!("agentry:brief:{id}:trace");
        let before_xlen = xlen(&mut conn, &trace_key).await;
        let before_state = read_state_raw(&mut conn, id).await;

        let cfg = cfg_with_url(&url);
        run_per_brief_abort(&cfg, id, false, false)
            .await
            .expect("idempotent terminal abort must return Ok");

        let after_xlen = xlen(&mut conn, &trace_key).await;
        let after_state = read_state_raw(&mut conn, id).await;
        assert_eq!(
            before_xlen, after_xlen,
            "no new trace entry must be pushed for a terminal brief",
        );
        assert_eq!(
            before_state, after_state,
            "Failed seed must not be rewritten by an idempotent abort",
        );

        Ok::<(), String>(())
    }
    .await;

    cleanup(&mut conn, &[id]).await;
    result.expect("test body");
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn abort_unknown_brief_errors() {
    let Some(url) = test_redis_url() else {
        return;
    };
    let mut conn = open_conn(&url).await;
    let id = "brf_test_abort_unknown_001";
    cleanup(&mut conn, &[id]).await;

    let cfg = cfg_with_url(&url);
    let outcome = run_per_brief_abort(&cfg, id, true, true).await;
    cleanup(&mut conn, &[id]).await;

    match outcome {
        Err(Error::NotFound { kind: "brief", key }) => {
            assert_eq!(key, id, "NotFound must carry the requested brief id");
        }
        Err(other) => panic!("expected NotFound error for missing :state, got {other:?}"),
        Ok(()) => panic!("expected Err for missing :state, got Ok"),
    }
}

// --- #1425: `abort` reaches body-without-state orphans ---
//
// A brief with `:body` (+ maybe `:trace`) but no `:state` is a no-state
// orphan: an intake persisted the body, then the daemon restarted before
// projecting state. The abort/FSM path keyed only on `:state` → returned
// "no such brief", leaving the body as permanent unreachable cruft on the
// dashboard. Abort now GCs it directly (manual counterpart to the daemon's
// `reap_no_state_orphans` auto-sweep, #748).

async fn seed_body_only(conn: &mut ConnectionManager, brief_id: &str) {
    let key = format!("agentry:brief:{brief_id}:body");
    let _: () = conn
        .set(&key, r#"{"submitted_at":"2020-01-01T00:00:00Z"}"#)
        .await
        .expect("seed body");
}

async fn cleanup_body(conn: &mut ConnectionManager, brief_id: &str) {
    let _: redis::RedisResult<()> = conn.del(format!("agentry:brief:{brief_id}:body")).await;
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn abort_cleans_body_without_state_orphan() {
    let Some(url) = test_redis_url() else {
        return;
    };
    let mut conn = open_conn(&url).await;
    let id = "brf_test_abort_no_state_orphan_001";
    cleanup(&mut conn, &[id]).await;
    cleanup_body(&mut conn, id).await;

    // Body + a trace event, but NO :state — the canonical no-state orphan.
    seed_body_only(&mut conn, id).await;
    let _: String = conn
        .xadd(
            format!("agentry:brief:{id}:trace"),
            "*",
            &[("agent", "intake"), ("event", "{}")],
        )
        .await
        .expect("seed trace");

    let cfg = cfg_with_url(&url);
    let outcome = run_per_brief_abort(&cfg, id, false, false).await;

    let body_after: Option<String> = conn
        .get(format!("agentry:brief:{id}:body"))
        .await
        .expect("read body");
    let trace_after = xlen(&mut conn, &format!("agentry:brief:{id}:trace")).await;

    cleanup(&mut conn, &[id]).await;
    cleanup_body(&mut conn, id).await;

    assert!(
        outcome.is_ok(),
        "abort must reach a body-without-state orphan, not NotFound (#1425): {outcome:?}"
    );
    assert!(
        body_after.is_none(),
        "abort must delete the orphan's :body so it leaves the dashboard orphan scan (#1425)"
    );
    assert_eq!(
        trace_after, 0,
        "without keep_trace, the orphan's :trace must be pruned"
    );
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn abort_body_without_state_keep_trace_preserves_trace() {
    let Some(url) = test_redis_url() else {
        return;
    };
    let mut conn = open_conn(&url).await;
    let id = "brf_test_abort_no_state_orphan_keep_002";
    cleanup(&mut conn, &[id]).await;
    cleanup_body(&mut conn, id).await;

    seed_body_only(&mut conn, id).await;
    let _: String = conn
        .xadd(
            format!("agentry:brief:{id}:trace"),
            "*",
            &[("agent", "intake"), ("event", "{}")],
        )
        .await
        .expect("seed trace");

    let cfg = cfg_with_url(&url);
    // keep_trace = true → forensic trace preserved, body still cleaned.
    let outcome = run_per_brief_abort(&cfg, id, false, true).await;

    let body_after: Option<String> = conn
        .get(format!("agentry:brief:{id}:body"))
        .await
        .expect("read body");
    let trace_after = xlen(&mut conn, &format!("agentry:brief:{id}:trace")).await;

    cleanup(&mut conn, &[id]).await;
    cleanup_body(&mut conn, id).await;

    assert!(outcome.is_ok(), "expected Ok, got {outcome:?}");
    assert!(
        body_after.is_none(),
        "body must still be cleaned under keep_trace"
    );
    assert_eq!(
        trace_after, 1,
        "keep_trace must preserve the orphan's :trace for forensics"
    );
}
