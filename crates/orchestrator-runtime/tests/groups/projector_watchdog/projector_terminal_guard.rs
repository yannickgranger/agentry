//! Regression test for the FSM Lua projector terminal-state guard.
//!
//! Verifies that `RedisStateProjector::write` returns
//! `StateProjectorError::TerminalGuardRejected` — and leaves the `:state`
//! key and `:state_log` stream unchanged — when the existing `:state` is a
//! terminal record (`failed` or `shipped`) and the incoming record is not.
//!
//! Live-Redis: gated on `AGENTRY_REDIS__URL` with an early-return guard so
//! the workspace-wide `cargo test` pass stays green without a Redis
//! dependency. Do NOT add `#[ignore]` — the env-var early-return is the
//! correct pattern per #754.

use orchestrator_runtime::lifecycle_ports::{StateProjector, StateProjectorError};
use orchestrator_runtime::lifecycle_redis::RedisStateProjector;
use orchestrator_types::lifecycle::{BriefState, BriefStateRecord, Reason, RetryBudget};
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

#[tokio::test]
async fn projector_write_rejects_walking_after_failed() {
    let Some(url) = test_redis_url() else {
        return;
    };

    let brief_id_str = "brf_test_terminal_guard";
    let brief_id = BriefId(brief_id_str.to_string());

    let mut conn = open_conn(&url).await;
    cleanup(&mut conn, brief_id_str).await;

    let state_key = format!("agentry:brief:{brief_id_str}:state");
    let state_log_key = format!("agentry:brief:{brief_id_str}:state_log");

    // 1. Seed :state with a failed BriefStateRecord.
    let failed_record = BriefStateRecord {
        brief_id: brief_id.clone(),
        state: BriefState::Failed {
            reason: Reason::BudgetExhausted,
        },
        parent_brief_id: None,
        composition_role: None,
        at: now(),
    };
    let failed_json = serde_json::to_string(&failed_record).expect("serialize failed record");
    let _: () = conn
        .set(&state_key, &failed_json)
        .await
        .expect("seed :state");

    // Record the state_log length before the write attempt (stream absent = 0).
    let count_before: i64 = redis::cmd("XLEN")
        .arg(&state_log_key)
        .query_async(&mut conn)
        .await
        .expect("XLEN before");

    // 2. Construct a RedisStateProjector for the same brief id.
    let conn_for_proj = open_conn(&url).await;
    let mut projector = RedisStateProjector::new(conn_for_proj, brief_id.clone());

    // 3. Call write with a walking record.
    let walking_record = BriefStateRecord {
        brief_id: brief_id.clone(),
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
    };
    let result = projector.write(&walking_record, "step-1").await;

    // 4. Assert TerminalGuardRejected with correct fields.
    match result {
        Err(StateProjectorError::TerminalGuardRejected {
            existing_state_kind,
            attempted_state_kind,
        }) => {
            assert_eq!(
                existing_state_kind, "failed",
                "existing_state_kind must be 'failed', got '{existing_state_kind}'"
            );
            assert_eq!(
                attempted_state_kind, "walking",
                "attempted_state_kind must be 'walking', got '{attempted_state_kind}'"
            );
        }
        other => panic!("expected Err(StateProjectorError::TerminalGuardRejected), got {other:?}"),
    }

    // 5. Assert :state is still the original failed JSON (SET did not happen).
    let state_after: String = conn.get(&state_key).await.expect(":state must still exist");
    assert_eq!(
        state_after, failed_json,
        ":state must be unchanged after guard rejection"
    );

    // 6. Assert :state_log has the same number of entries (XADD did not happen).
    let count_after: i64 = redis::cmd("XLEN")
        .arg(&state_log_key)
        .query_async(&mut conn)
        .await
        .expect("XLEN after");
    assert_eq!(
        count_after, count_before,
        ":state_log entry count must be unchanged after guard rejection"
    );

    cleanup(&mut conn, brief_id_str).await;
}
