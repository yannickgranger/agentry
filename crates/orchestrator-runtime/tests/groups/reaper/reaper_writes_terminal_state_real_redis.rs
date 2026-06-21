//! Real-redis regression for #1261 + #1313: the wall-clock reaper MUST
//! write the brief's `:state` directly to terminal
//! `Failed { BudgetExhausted }` on orphan detection, independent of
//! whether a `projector_task` is alive consuming the brief's trace
//! stream.
//!
//! Root cause: `lifecycle_driver::projector_task` dies on non-transient
//! Redis errors after `PROJECTOR_NEXT_MAX_ATTEMPTS` retries and is
//! never respawned. Reaper's `XADD` of `BudgetExhausted` to the brief's
//! `:trace` lands on a stream nobody reads, leaving the brief frozen in
//! `Walking` forever — holding its project semaphore permit and
//! cascading to intake stall (#1298).
//!
//! Live repro (#1313): a 2026-05-27 brief observed past wall-clock
//! budget with reaper having emitted `BudgetExhausted` to the trace
//! BUT `:state` still `Walking`. Mirrors team-failure direct-write
//! pattern (`brief_execution_driver::write_team_terminal_state` at
//! `brief_execution_driver.rs:1117-1144`).
//!
//! It is NOT `#[ignore]`d for the same reason as the sister
//! `reaper_no_state_orphan_real_redis_test`: the
//! `behavior-anchor-verifier-*` substrate runs `cargo test
//! reaper_writes_terminal_failed_state_real_redis` WITHOUT `--ignored`,
//! so an ignored test would read as a vacuous pass. The
//! `AGENTRY_REDIS__URL`-absent branch returns PASS early, keeping CI /
//! reviewer-mechanical / coder container green; the verifier substrate
//! always provides redis so that branch is never taken there.

use crate::probe_executor::ProbeExecutor;
use orchestrator_runtime::lifecycle_ports::{StateProjector, StateProjectorError};
use orchestrator_runtime::lifecycle_redis::RedisStateProjector;
use orchestrator_runtime::reaper_ports;
use orchestrator_runtime::reaper_redis::{RedisInventory, RedisReaperSink};
use orchestrator_types::lifecycle::{
    BriefState, BriefStateRecord, Reason, RetryBudget, DEFAULT_ATTEMPT_CAP,
};
use orchestrator_types::run_data::RunData;
use orchestrator_types::team::NodeId;
use orchestrator_types::{now, BriefId, Ts};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use serde_json::json;
use std::collections::BTreeMap;

/// Env-injected Redis URL — no hardcoded connection string. Tests that
/// can't reach Redis pass trivially so CI without a redis container
/// stays green.
fn redis_url() -> Option<String> {
    std::env::var("AGENTRY_REDIS__URL").ok()
}

fn fresh_retry() -> RetryBudget {
    RetryBudget {
        attempt: 1,
        max: DEFAULT_ATTEMPT_CAP,
    }
}

/// Seed `agentry:brief:<id>:state` with a non-terminal `Walking` record
/// whose `at` is far in the past (so `is_orphan` fires) and an
/// `agentry:brief:<id>:body` with a budget the reaper will consult.
async fn seed_walking_orphan(conn: &mut ConnectionManager, id: &str, now: Ts) {
    // 2 hours past — well over the body's 60s wall-clock budget below.
    let stale = now - chrono::Duration::hours(2);
    let record = BriefStateRecord {
        brief_id: BriefId(id.to_string()),
        state: BriefState::Walking {
            node_id: NodeId("coder-claude-agentry".into()),
            evidence: BTreeMap::new(),
            run_data: RunData::Coder {
                agent_id: "stale-coder".into(),
            },
            retry: fresh_retry(),
            prior_round_findings: vec![],
            waived_findings: vec![],
        },
        parent_brief_id: None,
        composition_role: None,
        at: stale,
    };
    let body = json!({
        "id": id,
        "submitted_at": stale,
        "budget": { "max_wall_seconds": 60 },
    });
    let state_key = format!("agentry:brief:{id}:state");
    let body_key = format!("agentry:brief:{id}:body");
    let _: () = conn
        .set(
            &state_key,
            serde_json::to_string(&record).expect("encode record"),
        )
        .await
        .expect("seed :state");
    let _: () = conn
        .set(&body_key, body.to_string())
        .await
        .expect("seed :body");
}

/// Remove every `agentry:brief:<id>:*` sibling so a failing assertion
/// never leaves residue in the shared host redis. Idempotent.
async fn cleanup(conn: &mut ConnectionManager, id: &str) {
    let _: redis::RedisResult<i64> = redis::cmd("DEL")
        .arg(format!("agentry:brief:{id}:state"))
        .arg(format!("agentry:brief:{id}:body"))
        .arg(format!("agentry:brief:{id}:trace"))
        .arg(format!("agentry:brief:{id}:state_log"))
        .arg(format!("agentry:brief:{id}:state_projector_cursor"))
        .arg(format!("agentry:brief:{id}:verdict_emitted"))
        .query_async(conn)
        .await;
}

#[tokio::test]
async fn reaper_writes_terminal_failed_state_real_redis() {
    let Some(url) = redis_url() else {
        eprintln!("AGENTRY_REDIS__URL absent; skipping real-redis reaper terminal-write test");
        return;
    };
    let client = redis::Client::open(url).expect("redis client");
    let mut conn = ConnectionManager::new(client).await.expect("redis conn");

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock before unix epoch")
        .as_nanos();
    let id = format!("test_reaper_terminal_{}_{}", std::process::id(), nanos);

    let now = now();
    seed_walking_orphan(&mut conn, &id, now).await;

    // Wire the production adapters and drive one tick. No projector_task
    // is started — the fix's whole point is that the reaper writes
    // `:state` even when no consumer is reading `:trace`.
    let mut inv = RedisInventory::new(conn.clone());
    let mut sink = RedisReaperSink::new(
        conn.clone(),
        std::sync::Arc::new(ProbeExecutor::all_alive()),
    );
    let reaped = reaper_ports::tick(
        &mut inv,
        &mut sink,
        &ProbeExecutor::all_alive(),
        reaper_ports::DEFAULT_WALL_CLOCK_SECONDS,
        now,
    )
    .await
    .expect("reaper tick must not error");

    // `reaper_ports::tick(...).await` above ran the sweep synchronously: it
    // wrote `:state` and `:verdict_emitted` inline before returning, with NO
    // projector_task or any other background consumer in play (that absence is
    // this regression's whole point — #1261, #1313). The effect is therefore
    // already durable; read it straight back — no poll, no wait.
    let state_key = format!("agentry:brief:{id}:state");
    let verdict_key = format!("agentry:brief:{id}:verdict_emitted");
    let raw: Option<String> = conn.get(&state_key).await.expect("GET :state");
    let verdict_set: bool = conn
        .exists(&verdict_key)
        .await
        .expect("EXISTS :verdict_emitted");

    // Cleanup BEFORE asserting so a failing assertion never leaves
    // residue in the shared host redis.
    cleanup(&mut conn, &id).await;

    assert_eq!(
        reaped, 1,
        "reaper must classify the budget-exhausted brief as reaped",
    );
    let raw = raw.expect(
        "reaper must write :state inline on orphan detection — projector_task liveness MUST NOT be required (issues #1261, #1313)",
    );
    let record: BriefStateRecord =
        serde_json::from_str(&raw).expect(":state must hold a BriefStateRecord JSON");
    assert!(
        matches!(
            record.state,
            BriefState::Failed {
                reason: Reason::BudgetExhausted
            }
        ),
        "terminal :state must be Failed{{BudgetExhausted}}, observed: {:?}",
        record.state
    );
    assert!(
        verdict_set,
        "reaper must set :verdict_emitted inline alongside the terminal :state write",
    );
}

/// Regression for #1587: TERMINAL_GUARD must reject a terminal→terminal
/// write (first-terminal-wins is absolute). An operator-abort
/// `Failed{AbortRequested}` written first must survive a subsequent
/// `Failed{AcceptanceFailed}` write attempt — the second write must
/// return `TerminalGuardRejected` and `:state` must still hold the abort
/// reason.
///
/// Not `#[ignore]`d: `AGENTRY_REDIS__URL`-absent branch returns PASS early;
/// the behavior-anchor-verifier substrate always provides redis.
#[tokio::test]
async fn terminal_guard_rejects_abort_then_acceptance_clobber_real_redis() {
    let Some(url) = redis_url() else {
        eprintln!("AGENTRY_REDIS__URL absent; skipping terminal-guard abort-clobber test");
        return;
    };
    let client = redis::Client::open(url).expect("redis client");
    let mut conn = ConnectionManager::new(client).await.expect("redis conn");

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock before unix epoch")
        .as_nanos();
    let id = format!("test_tguard_{}_{}", std::process::id(), nanos);
    let brief_id = BriefId(id.clone());

    cleanup(&mut conn, &id).await;

    // Write the first terminal: Failed{AbortRequested}.
    let abort_record = BriefStateRecord {
        brief_id: brief_id.clone(),
        state: BriefState::Failed {
            reason: Reason::AbortRequested {
                actor: "operator".to_string(),
                message: "abort requested by operator".to_string(),
            },
        },
        parent_brief_id: None,
        composition_role: None,
        at: now(),
    };
    let mut projector = RedisStateProjector::new(conn.clone(), brief_id.clone());
    projector
        .write(&abort_record, "step-1")
        .await
        .expect("first write must succeed");

    // Attempt second terminal write: Failed{AcceptanceFailed}.
    let acceptance_record = BriefStateRecord {
        brief_id: brief_id.clone(),
        state: BriefState::Failed {
            reason: Reason::AcceptanceFailed {
                detail: "terminal role ci-watcher-agentry did not ship".to_string(),
            },
        },
        parent_brief_id: None,
        composition_role: None,
        at: now(),
    };
    let result = projector.write(&acceptance_record, "step-2").await;

    // Read :state before cleanup so residue is never left on assertion failure.
    let state_key = format!("agentry:brief:{id}:state");
    let raw: Option<String> = conn.get(&state_key).await.expect("GET :state");
    cleanup(&mut conn, &id).await;

    // Assert second write was rejected by TERMINAL_GUARD (terminal→terminal).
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
                attempted_state_kind, "failed",
                "attempted_state_kind must be 'failed', got '{attempted_state_kind}'"
            );
        }
        other => panic!(
            "expected Err(StateProjectorError::TerminalGuardRejected) on terminal→terminal write, got {other:?}"
        ),
    }

    // Assert :state still holds the first terminal reason (AbortRequested survives).
    let record: BriefStateRecord =
        serde_json::from_str(&raw.expect(":state must still exist after guard rejection"))
            .expect("parse :state record");
    assert!(
        matches!(
            record.state,
            BriefState::Failed {
                reason: Reason::AbortRequested { .. }
            }
        ),
        ":state must still be Failed{{AbortRequested}} after guard rejection, got {:?}",
        record.state
    );
}
