//! `emit_terminal_verdict` is invoked from two sites — `projector_task`
//! on FSM-observed terminal transitions, and `daemon::handle_brief` on
//! team-orchestration terminal disposition that bypasses the FSM. Both
//! share this single helper. To prevent double-emission when the two
//! paths race, the helper SETNX-gates emission via
//! `agentry:brief:{id}:verdict_emitted` (24 h TTL). This test pins that
//! gate: a second call against the same brief id is a no-op, while a
//! call against a different brief id proceeds normally.
//!
//! Live-Redis like the rest of this crate's redis-integration suite:
//! gate on `AGENTRY_TEST_REDIS_URL` (default `redis://127.0.0.1:6380`)
//! and stay `#[ignore]` so the workspace-wide `cargo test` pass stays
//! green without a Redis dependency.
//!
//! Run with:
//! `cargo test --package orchestrator-runtime --test terminal_failed_verdict_parity_test -- --ignored`

use orchestrator_runtime::lifecycle_driver::emit_terminal_verdict;
use orchestrator_types::lifecycle::{BriefState, Reason};
use orchestrator_types::BriefId;
use redis::aio::ConnectionManager;
use redis::AsyncCommands;

const STREAM_VERDICTS: &str = "agentry:verdicts";

fn test_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

async fn open_conn(url: &str) -> ConnectionManager {
    let client = redis::Client::open(url).expect("client");
    ConnectionManager::new(client).await.expect("conn")
}

async fn xlen(conn: &mut ConnectionManager, key: &str) -> i64 {
    redis::cmd("XLEN")
        .arg(key)
        .query_async(conn)
        .await
        .expect("XLEN")
}

async fn del_flag(conn: &mut ConnectionManager, brief_id: &str) {
    let _: redis::RedisResult<()> = conn
        .del(format!("agentry:brief:{brief_id}:verdict_emitted"))
        .await;
}

/// SETNX gate at the heart of the two-writer parity fix: the same brief
/// id emits exactly once across multiple `emit_terminal_verdict` calls,
/// while distinct brief ids carry independent flags so each gets its
/// own emission.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn emit_terminal_verdict_is_idempotent_per_brief_id() {
    let Some(url) = test_redis_url() else { return };
    let mut conn = open_conn(&url).await;

    let brief_failed = "brf_test_emit_idem_failed";
    let brief_shipped = "brf_test_emit_idem_shipped";
    // Clean any leftover flag keys from a prior aborted run so SETNX
    // can claim the flag this run.
    del_flag(&mut conn, brief_failed).await;
    del_flag(&mut conn, brief_shipped).await;

    let l0 = xlen(&mut conn, STREAM_VERDICTS).await;

    let failed_id = BriefId(brief_failed.into());
    let failed_state = BriefState::Failed {
        reason: Reason::AcceptanceFailed {
            detail: "test: terminal-failed parity".to_string(),
        },
    };

    // First Failed emission: SETNX claims the flag, XLEN advances by 1.
    emit_terminal_verdict(&mut conn, &failed_id, &failed_state, None)
        .await
        .expect("first Failed emission");
    assert_eq!(
        xlen(&mut conn, STREAM_VERDICTS).await,
        l0 + 1,
        "first call must emit"
    );

    // Second Failed emission with the SAME brief id: SETNX fails, helper
    // returns early, XLEN is unchanged.
    emit_terminal_verdict(&mut conn, &failed_id, &failed_state, None)
        .await
        .expect("idempotent second Failed emission");
    assert_eq!(
        xlen(&mut conn, STREAM_VERDICTS).await,
        l0 + 1,
        "second call against same brief id must NOT emit"
    );

    // Different brief id + Shipped: independent flag key, SETNX claims,
    // XLEN advances by one more.
    let shipped_id = BriefId(brief_shipped.into());
    emit_terminal_verdict(&mut conn, &shipped_id, &BriefState::Shipped, None)
        .await
        .expect("Shipped emission on distinct brief id");
    assert_eq!(
        xlen(&mut conn, STREAM_VERDICTS).await,
        l0 + 2,
        "distinct brief id must emit independently"
    );

    // Clean the per-brief flag keys so the test is replayable.
    del_flag(&mut conn, brief_failed).await;
    del_flag(&mut conn, brief_shipped).await;
}
