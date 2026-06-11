//! Direct unit tests for `RedisStateProjector::write` cursor-advancement invariant.
//!
//! Verifies that the `state_projector_cursor` key is set to `last_trace_id` on
//! every successful `RedisStateProjector::write`, and advances on subsequent
//! writes — per `specs/concepts/brief_state_stream.md:21-26` and
//! `LUA_PROJECTOR_WRITE` (`lifecycle_redis.rs:178-194`).
//!
//! Live-Redis: gated on `AGENTRY_REDIS__URL` with an early-return guard so
//! the workspace-wide `cargo test` pass stays green without a Redis
//! dependency. Do NOT add `#[ignore]` — the env-var early-return is the
//! correct pattern per #754.

use orchestrator_runtime::lifecycle_ports::StateProjector;
use orchestrator_runtime::lifecycle_redis::RedisStateProjector;
use orchestrator_types::lifecycle::{BriefState, BriefStateRecord, RetryBudget};
use orchestrator_types::run_data::RunData;
use orchestrator_types::team::NodeId;
use orchestrator_types::{now, BriefId};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use std::collections::BTreeMap;

fn test_redis_url() -> Option<String> {
    std::env::var("AGENTRY_REDIS__URL").ok()
}

async fn open_conn(url: &str) -> ConnectionManager {
    let client = redis::Client::open(url).expect("client");
    ConnectionManager::new(client).await.expect("conn")
}

async fn cleanup(conn: &mut ConnectionManager, brief_id: &str) {
    for suffix in ["state", "state_log", "state_projector_cursor"] {
        let _: redis::RedisResult<()> =
            conn.del(format!("agentry:brief:{brief_id}:{suffix}")).await;
    }
}

fn walking_record(brief_id: BriefId) -> BriefStateRecord {
    BriefStateRecord {
        brief_id,
        state: BriefState::Walking {
            node_id: NodeId("test-node".to_string()),
            evidence: BTreeMap::new(),
            run_data: RunData::None,
            retry: RetryBudget { attempt: 1, max: 3 },
            prior_round_findings: vec![],
            waived_findings: vec![],
        },
        parent_brief_id: None,
        composition_role: None,
        at: now(),
    }
}

#[tokio::test]
async fn projector_write_sets_cursor_to_last_trace_id() {
    let Some(url) = test_redis_url() else {
        return;
    };

    let brief_id_str = "brf_test_cursor_advancement_a";
    let brief_id = BriefId(brief_id_str.to_string());

    let mut conn = open_conn(&url).await;
    cleanup(&mut conn, brief_id_str).await;

    let cursor_key = format!("agentry:brief:{brief_id_str}:state_projector_cursor");
    let state_log_key = format!("agentry:brief:{brief_id_str}:state_log");

    let conn_for_proj = open_conn(&url).await;
    let mut projector = RedisStateProjector::new(conn_for_proj, brief_id.clone());

    let record = walking_record(brief_id.clone());
    projector
        .write(&record, "trace-1")
        .await
        .expect("write must succeed");

    let cursor: String = conn
        .get(&cursor_key)
        .await
        .expect("cursor key must exist after write");
    assert_eq!(
        cursor, "trace-1",
        "cursor key must equal last_trace_id after first write"
    );

    let xlen: i64 = redis::cmd("XLEN")
        .arg(&state_log_key)
        .query_async(&mut conn)
        .await
        .expect("XLEN state_log");
    assert_eq!(
        xlen, 1,
        "state_log must have exactly one entry after one write"
    );

    cleanup(&mut conn, brief_id_str).await;
}

#[tokio::test]
async fn projector_write_advances_cursor_on_subsequent_writes() {
    let Some(url) = test_redis_url() else {
        return;
    };

    let brief_id_str = "brf_test_cursor_advancement_b";
    let brief_id = BriefId(brief_id_str.to_string());

    let mut conn = open_conn(&url).await;
    cleanup(&mut conn, brief_id_str).await;

    let cursor_key = format!("agentry:brief:{brief_id_str}:state_projector_cursor");
    let state_log_key = format!("agentry:brief:{brief_id_str}:state_log");

    let conn_for_proj = open_conn(&url).await;
    let mut projector = RedisStateProjector::new(conn_for_proj, brief_id.clone());

    let record_1 = walking_record(brief_id.clone());
    projector
        .write(&record_1, "trace-1")
        .await
        .expect("first write must succeed");

    let record_2 = walking_record(brief_id.clone());
    projector
        .write(&record_2, "trace-2")
        .await
        .expect("second write must succeed");

    let cursor: String = conn
        .get(&cursor_key)
        .await
        .expect("cursor key must exist after second write");
    assert_eq!(
        cursor, "trace-2",
        "cursor key must equal last_trace_id of the most recent write"
    );

    let xlen: i64 = redis::cmd("XLEN")
        .arg(&state_log_key)
        .query_async(&mut conn)
        .await
        .expect("XLEN state_log");
    assert_eq!(
        xlen, 2,
        "state_log must have exactly two entries after two writes"
    );

    cleanup(&mut conn, brief_id_str).await;
}
