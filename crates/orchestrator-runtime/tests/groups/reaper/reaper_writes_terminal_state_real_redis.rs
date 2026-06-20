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
use tokio::sync::Notify;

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

/// Event-driven wait: poll the supplied closure under a bounded total
/// budget, returning as soon as the predicate succeeds. Uses a
/// `tokio::sync::Notify` for an immediate first probe + bounded yields
/// between subsequent probes so no fixed sleep accumulates. The bounded
/// total guards against an infinite hang on a regression — a failing
/// assertion after the budget exhausts is the test's signal.
async fn wait_for<F, Fut, T>(budget: std::time::Duration, mut probe: F) -> Option<T>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Option<T>>,
{
    let notify = std::sync::Arc::new(Notify::new());
    let deadline = tokio::time::Instant::now() + budget;
    notify.notify_one();
    loop {
        tokio::select! {
            _ = notify.notified() => {
                if let Some(v) = probe().await {
                    return Some(v);
                }
                if tokio::time::Instant::now() >= deadline {
                    return None;
                }
                let n = std::sync::Arc::clone(&notify);
                tokio::spawn(async move {
                    tokio::task::yield_now().await;
                    n.notify_one();
                });
            }
            _ = tokio::time::sleep_until(deadline) => return None,
        }
    }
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
    let mut sink = RedisReaperSink::new(conn.clone());
    let reaped = reaper_ports::tick(
        &mut inv,
        &mut sink,
        &ProbeExecutor::all_alive(),
        reaper_ports::DEFAULT_WALL_CLOCK_SECONDS,
        now,
    )
    .await
    .expect("reaper tick must not error");

    // Within a generous 5s budget, poll `:state` until it becomes
    // terminal AND verdict_emitted lands. Event-driven probe — no bare
    // sleep per `feedback_test_no_hardcoded_conn_no_poll` memory.
    let state_key = format!("agentry:brief:{id}:state");
    let verdict_key = format!("agentry:brief:{id}:verdict_emitted");
    let probe_conn = conn.clone();
    let probe_state_key = state_key.clone();
    let probe_verdict_key = verdict_key.clone();
    let terminal = wait_for(std::time::Duration::from_secs(5), move || {
        let mut c = probe_conn.clone();
        let sk = probe_state_key.clone();
        let vk = probe_verdict_key.clone();
        async move {
            let raw: Option<String> = c.get(&sk).await.ok()?;
            let record: BriefStateRecord = serde_json::from_str(&raw?).ok()?;
            let verdict_set: bool = c.exists(&vk).await.ok()?;
            if matches!(
                record.state,
                BriefState::Failed {
                    reason: Reason::BudgetExhausted
                }
            ) && verdict_set
            {
                Some(record)
            } else {
                None
            }
        }
    })
    .await;

    // Cleanup BEFORE asserting so a failing assertion never leaves
    // residue in the shared host redis.
    cleanup(&mut conn, &id).await;

    assert_eq!(
        reaped, 1,
        "reaper must classify the budget-exhausted brief as reaped",
    );
    let record =
        terminal.expect("reaper must write Failed{BudgetExhausted} to :state and set verdict_emitted within 5s of orphan detection — projector_task liveness MUST NOT be required (issues #1261, #1313)");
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
