//! Lifecycle FSM driver task per brief.
//!
//! The daemon spawns one of these tasks per brief. The task drives the
//! lifecycle FSM (`orchestrator_fsm::handle`) by pulling
//! `BriefEvent`s from an [`EventSource`], applying each one, and writing
//! the resulting [`BriefStateRecord`] via a [`StateProjector`]. On
//! reaching a terminal state (`Shipped` or `Failed`), the task XADDs a
//! [`Verdict`] to `agentry:verdicts`. The terminal-state transition is
//! single by construction, so this is the sole writer to the verdicts
//! stream.

use crate::fsm_merge_status;
use crate::lifecycle_ports::{
    EventSource, StateProjector, StateProjectorError, TraceReader, TraceWriter,
    NO_OP_SHORT_CIRCUIT_CAUSE, NO_OP_VERDICT_REASON,
};
use crate::lifecycle_redis::RedisTraceWriter;
use crate::reaper_ports::ReaperSink;
use crate::workspace::{self, BriefWorkspace, TerminationDisposition};
use orchestrator_fsm::handle;
use orchestrator_infra::config::ForgeConfig;
use orchestrator_infra::redis_io;
use orchestrator_infra::{Error, Result};
use orchestrator_types::lifecycle::{BriefEvent, BriefState, BriefStateRecord, InvalidTransition};
use orchestrator_types::{now, BriefId, Event, EventKind, RoutedMessage, Verdict, VerdictKind};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// Maximum number of attempts (initial + retries) for `EventSource::next()`
/// when it returns a transient backend error. Kept private — the test
/// suite pins the expected value (5) by behavioural observation in the
/// exhaustion test, not by importing this constant.
const PROJECTOR_NEXT_MAX_ATTEMPTS: u32 = 5;

/// Returns the backoff sleep between attempts. Schedule for attempts
/// 2..=5 is 200ms, 500ms, 1000ms, 2000ms, 5000ms. Saturates at 5000ms
/// for any later attempt — under sustained Redis unavailability the
/// projector still reports status (warn logs) within a bounded window.
fn projector_next_backoff(next_attempt: u32) -> Duration {
    match next_attempt {
        2 => Duration::from_millis(200),
        3 => Duration::from_millis(500),
        4 => Duration::from_millis(1000),
        5 => Duration::from_millis(2000),
        _ => Duration::from_millis(5000),
    }
}

/// A transient error is one whose `Display` text contains either
/// `timed out` or `connection reset` (lowercase substring match).
/// Matching on substring is the minimal-coupling approach — it does
/// not depend on redis-rs error-kind internals.
fn is_transient_event_source_error(err: &crate::lifecycle_ports::EventSourceError) -> bool {
    let text = err.to_string();
    text.contains("timed out") || text.contains("connection reset")
}

// The daemon's per-brief lifecycle factories are spelled out inline in
// `daemon::run`'s parameter list — type-aliasing them here would surface
// new pub items not covered by `specs/concepts/brief_state_stream.md`,
// which is ratified for L.2 / L.3a and intentionally not amended in
// this slice. Callers in the orchestratord binary construct the values
// via `Arc::new(move |brief_id| Box::new(...))` and rely on inference.

/// Drive the lifecycle FSM for a single brief.
///
/// Pulls events from `source` and walks
/// `orchestrator_fsm::handle` from `BriefState::Submitted`
/// to a terminal state, writing each valid transition through
/// `projector`. Events the FSM rejects in the current state are logged
/// at WARN and skipped — the FSM is the source of truth for what is
/// legal, the source may yield events that race the FSM's view of the
/// brief.
///
/// On reaching a terminal state, also emits a [`Verdict`] to
/// `agentry:verdicts` via `verdict_conn` (when supplied). The
/// production caller passes `Some(conn)`; in-process tests pass `None`
/// to exercise the projector pipeline without a Redis dependency.
///
/// The cursor written by `projector.write` is a synthetic `step-N`
/// counter local to this driver — the spec invariant is that the
/// cursor advances per processed event, which the counter satisfies.
/// L.3b will replace it with the real trace-stream entry id once the
/// L.2 adapter exposes its internal cursor.
#[allow(clippy::too_many_arguments)]
pub async fn projector_task(
    brief_id: BriefId,
    mut source: Box<dyn EventSource + Send>,
    mut projector: Box<dyn StateProjector + Send>,
    mut verdict_conn: Option<ConnectionManager>,
    walk_config: std::sync::Arc<orchestrator_types::lifecycle::WalkConfig>,
    entry_node: std::sync::Arc<orchestrator_types::NodeId>,
    forge: Option<Arc<ForgeConfig>>,
    mut reaper_sink: Option<Box<dyn ReaperSink + Send>>,
    walker_claim_holder: Option<String>,
) -> Result<()> {
    tracing::info!(
        brief = %brief_id.0,
        "projector_task: entered"
    );
    let mut loop_state = FsmLoopState {
        state: BriefState::Submitted,
        no_op_reason: None,
    };
    let result = {
        let mut ports = TransitionPorts {
            projector: projector.as_mut(),
            verdict_conn: &mut verdict_conn,
            forge: forge.as_ref(),
        };
        drive_fsm_loop(
            &brief_id,
            source.as_mut(),
            &mut ports,
            &walk_config,
            &entry_node,
            &mut loop_state,
        )
        .await
    };
    // #1298 — every Err exit from `drive_fsm_loop` previously left the
    // brief :state in whatever non-terminal value the FSM had reached
    // (Submitted or Walking). The dispatch_brief caller detaches after
    // 60s, so propagating Err loses the signal and the brief orphans
    // until the wall-clock reaper kicks in. Best-effort orphan-guard
    // write of Failed{DaemonError}: gated on the in-memory `state` so we
    // never overwrite a Shipped record (TERMINAL_GUARD accepts
    // terminal→terminal overwrites today, hence the Rust-side gate).
    if let Err(ref e) = result {
        if matches!(
            loop_state.state,
            BriefState::Submitted | BriefState::Walking { .. }
        ) {
            write_orphan_guard_terminal(
                &brief_id,
                projector.as_mut(),
                verdict_conn.as_mut(),
                &format!("projector_task exit on error: {e}"),
            )
            .await;
        } else {
            tracing::warn!(
                brief = %brief_id.0,
                error = %e,
                "projector_task: error after terminal state — orphan-guard skipped (#1298)"
            );
        }
    }
    // INV-brief_lifecycle-terminal-reaps-agents: kill any still-live agent
    // containers after the brief reaches terminal. Best-effort (kill_containers
    // swallows errors). Fires unconditionally: on the Ok path the FSM has
    // already written the terminal state; on the Err path the orphan-guard
    // above attempted the terminal write. Never alters the verdict.
    if let Some(ref mut sink) = reaper_sink {
        sink.kill_containers(&brief_id).await;
    }
    // INV-brief_lifecycle-single-walker: release the walker claim after the
    // terminal state is durably written and containers are reaped. Uses
    // compare-and-delete so a TTL-expiry + reacquisition race cannot delete
    // another driver's claim. Best-effort (errors logged, never alter verdict).
    if let Some(ref holder) = walker_claim_holder {
        if let Some(ref conn) = verdict_conn {
            let mut claim_conn = conn.clone();
            crate::walker_claim::release(&mut claim_conn, &brief_id, holder).await;
        }
    }
    // Caller has detached: propagating Err loses the signal and the
    // orphan-guard write above is the meaningful side effect. Return Ok
    // so the task drops cleanly.
    Ok(())
}

async fn drive_fsm_loop(
    brief_id: &BriefId,
    source: &mut (dyn EventSource + Send),
    ports: &mut TransitionPorts<'_>,
    walk_config: &orchestrator_types::lifecycle::WalkConfig,
    entry_node: &orchestrator_types::NodeId,
    loop_state: &mut FsmLoopState,
) -> Result<()> {
    let mut step: u64 = 0;
    loop {
        let event = match fetch_next_event(source, brief_id, step).await? {
            Some(ev) => ev,
            None => {
                // #1298 — the production RedisEventSource never returns
                // Ok(None) (its outer loop blocks on XREAD forever).
                // In-process test impls may. Treat as an orphan-exit so
                // the outer orphan-guard writes terminal Failed.
                return Err(Error::Config(format!(
                    "event source for brief {} yielded Ok(None) while non-terminal",
                    brief_id.0
                )));
            }
        };
        // Latch the no-op short-circuit reason BEFORE FSM dispatch so
        // the terminal Shipped verdict carries the operator-visible
        // text instead of the generic "fsm: shipped".
        if let BriefEvent::CoderDoneNoOp { reason } = &event {
            loop_state.no_op_reason = Some(reason.clone());
        }
        step = step.saturating_add(1);
        let cursor = format!("step-{step}");

        let outcome = match handle(&loop_state.state, &event, walk_config, entry_node) {
            Ok(new_state) => {
                apply_ok_transition(new_state, brief_id, loop_state, ports, &cursor).await?
            }
            Err(invalid) => {
                apply_err_transition(
                    invalid,
                    brief_id,
                    ports,
                    &cursor,
                    loop_state.no_op_reason.as_deref(),
                )
                .await?
            }
        };
        if matches!(outcome, StepOutcome::Break) {
            break;
        }
    }
    Ok(())
}

/// Best-effort terminal-Failed write for the #1298 orphan-brief class.
/// Invoked from `projector_task`'s error-exit path AFTER `drive_fsm_loop`
/// bails on a fetch / apply / projector failure with the in-memory state
/// still non-terminal. The Lua TERMINAL_GUARD on the projector port
/// reconciles cleanly when a competing writer (reaper, daemon::handle_brief)
/// has already landed terminal — that path returns Ok early. Cannot return
/// Err: this is the last-chance writer; further error propagation would
/// lose the signal and re-orphan the brief.
async fn write_orphan_guard_terminal(
    brief_id: &BriefId,
    projector: &mut (dyn StateProjector + Send),
    verdict_conn: Option<&mut ConnectionManager>,
    detail: &str,
) {
    tracing::error!(
        brief = %brief_id.0,
        detail = %detail,
        "projector_task: writing orphan-guard terminal Failed{{DaemonError}} before exit (#1298)"
    );
    let terminal = BriefState::Failed {
        reason: orchestrator_types::lifecycle::Reason::DaemonError {
            detail: detail.to_string(),
        },
    };
    let record = BriefStateRecord {
        brief_id: brief_id.clone(),
        state: terminal.clone(),
        parent_brief_id: None,
        composition_role: None,
        at: now(),
    };
    match projector.write(&record, "projector-orphan-guard").await {
        Ok(()) => {
            if let Some(conn) = verdict_conn {
                if let Err(e) = emit_terminal_verdict(conn, brief_id, &terminal, None).await {
                    tracing::warn!(
                        brief = %brief_id.0,
                        error = %e,
                        "projector_task: orphan-guard verdict emit failed (state was written)"
                    );
                }
            }
        }
        Err(StateProjectorError::TerminalGuardRejected { .. }) => {
            // Competing writer already landed terminal — nothing to do.
        }
        Err(e) => {
            tracing::error!(
                brief = %brief_id.0,
                error = %e,
                "projector_task: orphan-guard terminal write FAILED — brief may orphan"
            );
        }
    }
}

/// Loop-control verdict from one `projector_task` step. Pulled into a
/// named type so the per-step helpers (`apply_ok_transition`,
/// `apply_err_transition`) can return loop-control intent without the
/// `break`/`continue` keywords leaking across function boundaries.
enum StepOutcome {
    /// Keep polling the event source.
    Continue,
    /// Stop the loop. Returned on terminal-state reach, on
    /// `write_state_record` returning `false` (terminal-guard
    /// rejection), and on every successful Err-arm completion (since
    /// `fail_brief_on_invalid_transition` always transitions to a
    /// terminal `Failed`).
    Break,
}

/// I/O handles threaded through FSM state-transition helpers. Groups
/// the projector, verdict-stream connection, and forge config that every
/// transition helper reads or writes — one context parameter instead of
/// three separate ones.
struct TransitionPorts<'a> {
    projector: &'a mut (dyn StateProjector + Send),
    verdict_conn: &'a mut Option<ConnectionManager>,
    forge: Option<&'a Arc<ForgeConfig>>,
}

/// Mutable FSM state tracked across iterations of `drive_fsm_loop` and
/// forwarded into `apply_ok_transition`. Groups the current FSM state
/// and the no-op short-circuit reason that are read and written
/// together at each step.
struct FsmLoopState {
    state: BriefState,
    no_op_reason: Option<String>,
}

/// Apply the FSM's `Ok(new_state)` arm — write the new state record,
/// publish merge-rail status (when configured), emit the terminal
/// verdict if `new_state` is terminal, and report whether the loop
/// should break. Extracted from `projector_task` per #1035 — the
/// outer loop's cognitive complexity scoped down by collapsing the
/// per-step branching here.
async fn apply_ok_transition(
    new_state: BriefState,
    brief_id: &BriefId,
    loop_state: &mut FsmLoopState,
    ports: &mut TransitionPorts<'_>,
    cursor: &str,
) -> Result<StepOutcome> {
    if !write_state_record(ports.projector, brief_id, &new_state, cursor).await? {
        return Ok(StepOutcome::Break);
    }
    loop_state.state = new_state;
    if let Some(conn) = ports.verdict_conn.as_mut() {
        let mut conn_clone = conn.clone();
        let brief_id_clone = brief_id.clone();
        let state_clone = loop_state.state.clone();
        let forge_clone = ports.forge.cloned();
        tokio::spawn(async move {
            fsm_merge_status::publish_fsm_status(
                &mut conn_clone,
                &brief_id_clone,
                &state_clone,
                forge_clone.as_ref(),
            )
            .await;
        });
    }
    if matches!(
        loop_state.state,
        BriefState::Shipped | BriefState::Failed { .. }
    ) {
        handle_terminal_state(
            brief_id,
            &loop_state.state,
            loop_state.no_op_reason.as_deref(),
            ports.verdict_conn.as_mut(),
        )
        .await?;
        return Ok(StepOutcome::Break);
    }
    Ok(StepOutcome::Continue)
}

/// Apply the FSM's `Err(invalid)` arm — drop late-RoleDone-in-Walking
/// events as a warning (no state change), otherwise fail the brief,
/// publish + emit the terminal verdict, clean up the workspace, and
/// signal the loop to break. Extracted from `projector_task` per
/// #1035 for the same cognitive-complexity reason as
/// [`apply_ok_transition`].
async fn apply_err_transition(
    invalid: Box<InvalidTransition>,
    brief_id: &BriefId,
    ports: &mut TransitionPorts<'_>,
    cursor: &str,
    no_op_reason: Option<&str>,
) -> Result<StepOutcome> {
    if is_late_role_done_in_walking(&invalid) {
        tracing::warn!(
            brief = %brief_id.0,
            from = ?invalid.from,
            event = ?invalid.event,
            outcome = "dropped_late_role_done_in_walking",
            "FSM rejected late RoleDone in Walking; dropping event without state transition"
        );
        return Ok(StepOutcome::Continue);
    }
    let new_state =
        fail_brief_on_invalid_transition(ports.projector, brief_id, invalid, cursor).await?;
    if let Some(conn) = ports.verdict_conn.as_mut() {
        let mut conn_clone = conn.clone();
        let brief_id_clone = brief_id.clone();
        let state_clone = new_state.clone();
        let forge_clone = ports.forge.cloned();
        tokio::spawn(async move {
            fsm_merge_status::publish_fsm_status(
                &mut conn_clone,
                &brief_id_clone,
                &state_clone,
                forge_clone.as_ref(),
            )
            .await;
        });
        emit_terminal_verdict(conn, brief_id, &new_state, no_op_reason).await?;
    }
    cleanup_failed_brief(brief_id, ports.verdict_conn.as_mut()).await;
    Ok(StepOutcome::Break)
}

/// Pull the next event from `source`, retrying on transient errors per
/// the [`PROJECTOR_NEXT_MAX_ATTEMPTS`] / [`projector_next_backoff`]
/// schedule. Returns `Ok(Some(event))` on success, `Ok(None)` when the
/// source has run dry (caller exits the loop without writing a terminal
/// state), and `Err` on a permanent or retry-exhausted failure.
async fn fetch_next_event(
    source: &mut (dyn EventSource + Send),
    brief_id: &BriefId,
    step: u64,
) -> Result<Option<BriefEvent>> {
    let mut attempt: u32 = 1;
    loop {
        match source.next().await {
            Ok(Some(event)) => {
                tracing::info!(
                    brief = %brief_id.0,
                    step = step + 1,
                    event = ?std::mem::discriminant(&event),
                    "projector_task: source.next() returned event"
                );
                return Ok(Some(event));
            }
            Ok(None) => {
                tracing::warn!(
                    brief = %brief_id.0,
                    step = step,
                    "projector_task: source.next() returned None — exiting loop (no terminal state written)"
                );
                return Ok(None);
            }
            Err(e) => {
                if !is_transient_event_source_error(&e) {
                    tracing::error!(
                        brief = %brief_id.0,
                        error = %e,
                        "projector_task: source.next() returned Err — task exiting"
                    );
                    return Err(Error::Config(format!("event source: {e}")));
                }
                if attempt >= PROJECTOR_NEXT_MAX_ATTEMPTS {
                    tracing::error!(
                        brief = %brief_id.0,
                        attempts = attempt,
                        error = %e,
                        "projector_task: source.next() exhausted transient retries; exiting"
                    );
                    return Err(Error::Config(format!("event source: {e}")));
                }
                let next_attempt = attempt + 1;
                tracing::warn!(
                    brief = %brief_id.0,
                    attempt = attempt,
                    error = %e,
                    "projector_task: source.next() transient error; retrying"
                );
                tokio::time::sleep(projector_next_backoff(next_attempt)).await;
                attempt = next_attempt;
            }
        }
    }
}

/// Build a [`BriefStateRecord`] for `new_state` and write it via
/// `projector`. Returns `Ok(true)` on success, `Ok(false)` when the
/// terminal-state guard rejects the write (brief already terminal in
/// Redis — caller should exit the loop), and `Err` on other failures.
async fn write_state_record(
    projector: &mut (dyn StateProjector + Send),
    brief_id: &BriefId,
    new_state: &BriefState,
    cursor: &str,
) -> Result<bool> {
    let record = BriefStateRecord {
        brief_id: brief_id.clone(),
        state: new_state.clone(),
        parent_brief_id: None,
        composition_role: None,
        at: now(),
    };
    match projector.write(&record, cursor).await {
        Ok(()) => {}
        Err(StateProjectorError::TerminalGuardRejected {
            existing_state_kind,
            attempted_state_kind,
        }) => {
            tracing::warn!(
                brief = %brief_id.0,
                cursor = %cursor,
                existing_state_kind = %existing_state_kind,
                attempted_state_kind = %attempted_state_kind,
                "projector_task: terminal-state guard rejected non-terminal write; FSM already shipped/failed, dropping this record"
            );
            return Ok(false);
        }
        Err(e) => {
            tracing::error!(
                brief = %brief_id.0,
                cursor = %cursor,
                error = %e,
                "projector_task: projector.write() returned Err — state write failed, brief orphaning likely"
            );
            return Err(Error::Config(format!("state projector: {e}")));
        }
    }
    tracing::info!(
        brief = %brief_id.0,
        cursor = %cursor,
        state_kind = match new_state {
            BriefState::Submitted => "submitted",
            BriefState::Walking { .. } => "walking",
            BriefState::Shipped => "shipped",
            BriefState::Failed { .. } => "failed",
        },
        "projector_task: wrote state"
    );
    Ok(true)
}

/// Run the terminal-state side effects: emit the verdict (when a
/// `verdict_conn` is supplied) and dispatch to the disposition-correct
/// workspace cleanup helper. `state` is guaranteed by the caller to be
/// either `Shipped` or `Failed { .. }`.
async fn handle_terminal_state(
    brief_id: &BriefId,
    state: &BriefState,
    no_op_reason: Option<&str>,
    mut verdict_conn: Option<&mut ConnectionManager>,
) -> Result<()> {
    if let Some(ref mut conn) = verdict_conn {
        emit_terminal_verdict(conn, brief_id, state, no_op_reason).await?;
    }
    if matches!(state, BriefState::Failed { .. }) {
        cleanup_failed_brief(brief_id, verdict_conn).await;
    } else if no_op_reason.is_some() {
        // No-op short-circuit: the daemon's handle_brief never reaches
        // finalize_shipped_team (it only sees the coder's outcome and
        // there was no fan-out), so the workspace teardown must fire
        // here. Uses the dedicated no-op helper so the log line and
        // Redis trace event identify the cause as "no-op short-circuit"
        // rather than mislabeling the audit log with "terminal Failed"
        // wording.
        cleanup_shipped_no_op_brief(brief_id, verdict_conn).await;
    }
    Ok(())
}

/// Late-event fence: a `RoleDone` for a node that was already passed by
/// the walker is silently dropped at the FSM layer (handle() returns
/// state unchanged via is_late_event). If the FSM rejects a `RoleDone`
/// with `InvalidTransition`, that's a genuinely-late event arriving when
/// the walker has progressed past its dependent gate — warn and continue
/// rather than fail.
fn is_late_role_done_in_walking(
    invalid: &orchestrator_types::lifecycle::InvalidTransition,
) -> bool {
    matches!(invalid.event, BriefEvent::RoleDone { .. })
        && matches!(invalid.from, BriefState::Walking { .. })
}

/// On a non-late `InvalidTransition`, log the rejection and write a
/// terminal `Failed { DaemonError }` state via `projector`. Returns the
/// failed state so the caller can emit the verdict and fire cleanup.
async fn fail_brief_on_invalid_transition(
    projector: &mut (dyn StateProjector + Send),
    brief_id: &BriefId,
    invalid: Box<orchestrator_types::lifecycle::InvalidTransition>,
    cursor: &str,
) -> Result<BriefState> {
    tracing::error!(
        brief = %brief_id.0,
        from = ?invalid.from,
        event = ?invalid.event,
        "FSM rejected event; failing brief with DaemonError"
    );
    let detail = format!(
        "FSM rejected event {:?} in state {:?}",
        invalid.event, invalid.from
    );
    let failed_state = BriefState::Failed {
        reason: orchestrator_types::lifecycle::Reason::DaemonError { detail },
    };
    let record = BriefStateRecord {
        brief_id: brief_id.clone(),
        state: failed_state.clone(),
        parent_brief_id: None,
        composition_role: None,
        at: now(),
    };
    match projector.write(&record, cursor).await {
        Ok(()) => {}
        Err(StateProjectorError::TerminalGuardRejected { .. }) => {}
        Err(e) => return Err(Error::Config(format!("state projector: {e}"))),
    }
    Ok(failed_state)
}

/// Emit the terminal [`Verdict`] for a brief.
///
/// Called from two sites:
///   1. `projector_task` on every FSM-observed terminal transition
///      (Shipped or Failed).
///   2. `daemon::handle_brief` on team-orchestration terminal
///      disposition. The team-aggregate failure decision is owned by
///      `daemon.rs` (not by the pure FSM), so a Failed disposition
///      must emit directly rather than wait for a per-role `RoleDone`
///      trace event that may never come.
///
/// The two call paths are idempotency-gated inside this helper via a
/// SETNX on `agentry:brief:{id}:verdict_emitted` (24 h TTL): whichever
/// caller fires first wins, the second returns early. Double-emission
/// is therefore impossible regardless of which path ran first.
///
/// `pub` (rather than `pub(crate)`) because the integration test under
/// `tests/terminal_failed_verdict_parity_test.rs` exercises it across
/// the crate boundary; `pub(crate)` would not be reachable from there
/// and inline `#[cfg(test)]` modules in `src/` are banned by
/// `arch-ban-inline-cfg-test-in-src.cypher`.
pub async fn emit_terminal_verdict(
    conn: &mut ConnectionManager,
    brief_id: &BriefId,
    state: &BriefState,
    no_op_reason: Option<&str>,
) -> Result<()> {
    let (kind, reason) = match state {
        BriefState::Shipped => match no_op_reason {
            Some(text) if !text.is_empty() => (VerdictKind::Shipped, text.to_string()),
            _ if no_op_reason.is_some() => (VerdictKind::Shipped, NO_OP_VERDICT_REASON.to_string()),
            _ => (VerdictKind::Shipped, "fsm: shipped".to_string()),
        },
        BriefState::Failed { reason } => (VerdictKind::Failed, format!("fsm: {reason:?}")),
        // Callers only invoke this on terminal states, so this arm is
        // unreachable in practice. Returning Ok keeps the function
        // total without panicking.
        _ => return Ok(()),
    };
    // Idempotency claim: atomically SET the per-brief flag with a 24h
    // TTL (86_400 seconds). If the key already exists, another path
    // (projector_task or daemon::handle_brief) has already emitted —
    // skip this call. TTL is operational hygiene; brief ids are
    // stream-id monotonic so collisions are impossible.
    let flag_key = brief_id.key_verdict_emitted();
    let claimed = redis_io::set_nx_ex(conn, &flag_key, "1", 86_400).await?;
    if !claimed {
        tracing::info!(
            brief = %brief_id.0,
            "emit_terminal_verdict: skipped — verdict_emitted flag already set"
        );
        return Ok(());
    }
    let verdict = Verdict::new(brief_id.clone(), kind).with_reason(reason);
    let stream_id = redis_io::append_verdict(conn, &verdict).await?;
    tracing::info!(
        brief = %verdict.brief.0,
        kind = ?verdict.kind,
        stream_id = %stream_id,
        "fsm: terminal verdict emitted"
    );
    Ok(())
}

/// Which terminal disposition triggered the workspace cleanup. Drives
/// the wording of the tracing logs and the Redis trace event so the
/// audit log truthfully labels successful no-op short-circuits separate
/// from terminal Failed cleanups (the two paths are otherwise
/// mechanically identical — same workspace dir tear-down, same
/// idempotency / error-swallowing semantics).
#[derive(Debug, Clone, Copy)]
enum CleanupDisposition {
    /// Cleanup fired because the FSM reached `BriefState::Failed`.
    Failed,
    /// Cleanup fired because the FSM short-circuited
    /// `Authoring → Shipped` on a no-op brief (acceptance passed but
    /// the coder's diff against base was empty).
    ShippedNoOp,
}

impl CleanupDisposition {
    /// Operator-facing wording for the disposition, used in both the
    /// `tracing` info/warn lines and the `msg` field of the Redis
    /// trace event appended at cleanup. Kept short — fits inline in
    /// log scans and `agentry:brief:<id>:trace` tails.
    fn label(self) -> &'static str {
        match self {
            Self::Failed => "terminal Failed",
            Self::ShippedNoOp => "no-op short-circuit",
        }
    }

    /// Machine-greppable cause sentinel emitted as a structured
    /// `cause` field on the no-op cleanup trace event so operators
    /// scanning `agentry:brief:<id>:trace` for the
    /// `NO_OP_SHORT_CIRCUIT_CAUSE` constant value find both the
    /// coder's terminal `Done` event and this cleanup event without
    /// having to also know the human-readable disposition wording.
    /// `None` for `Failed` — the existing `terminal Failed` label
    /// already pins that disposition unambiguously.
    fn cause_sentinel(self) -> Option<&'static str> {
        match self {
            Self::Failed => None,
            Self::ShippedNoOp => Some(NO_OP_SHORT_CIRCUIT_CAUSE),
        }
    }
}

/// On terminal `BriefState::Failed`, tear down the brief's per-brief
/// clone dir, and (when `conn` is provided) append a trace event
/// recording the cleanup.
///
/// Replaces the prior "retain on failure for audit" rule: failures are
/// reconstructable from Redis (the trace stream and state log are the
/// audit log), and retained workspaces produced ~6 dispatch-blocking
/// stale-worktree incidents in the EPIC #255/#256 drain.
///
/// Idempotent — `workspace::destroy` treats a missing dir as a no-op.
/// Errors are logged and swallowed: cleanup failure must not crash the
/// projector_task at the terminal step.
///
/// The thin wrapper resolves the workspace root from the process-wide
/// `WORKSPACE_ROOT` static (set by `BriefWorkspace::init` at daemon boot)
/// and delegates to [`cleanup_failed_brief_at`]. Tests should call
/// [`cleanup_failed_brief_at`] directly with an explicit root so they
/// are not sensitive to the process-wide static.
pub async fn cleanup_failed_brief(brief_id: &BriefId, conn: Option<&mut ConnectionManager>) {
    cleanup_brief_at(
        brief_id,
        &crate::workspace::root(),
        CleanupDisposition::Failed,
        conn,
    )
    .await;
}

/// Test-friendly variant of [`cleanup_failed_brief`] that takes an
/// explicit workspace root rather than reading the process-wide static.
/// Production code should call the wrapper.
pub async fn cleanup_failed_brief_at(
    brief_id: &BriefId,
    root: &Path,
    conn: Option<&mut ConnectionManager>,
) {
    cleanup_brief_at(brief_id, root, CleanupDisposition::Failed, conn).await;
}

/// On a no-op short-circuit `BriefState::Shipped`, tear down the
/// brief's per-brief clone dir, and (when `conn` is provided) append
/// a trace event truthfully labeled `"workspace cleaned (no-op
/// short-circuit)"`.
///
/// The cleanup mechanics are identical to [`cleanup_failed_brief`]
/// (same `workspace::destroy_with_disposition` call, same idempotency,
/// same error-swallowing semantics) — only the audit-log wording
/// differs. Lives as a sibling helper rather than a parameter on the
/// existing function so callers cannot accidentally tag a Failed
/// cleanup as a no-op or vice-versa: the disposition is fixed at the
/// call site by the function name.
pub async fn cleanup_shipped_no_op_brief(brief_id: &BriefId, conn: Option<&mut ConnectionManager>) {
    cleanup_brief_at(
        brief_id,
        &crate::workspace::root(),
        CleanupDisposition::ShippedNoOp,
        conn,
    )
    .await;
}

/// Test-friendly variant of [`cleanup_shipped_no_op_brief`] that takes
/// an explicit workspace root rather than reading the process-wide static.
/// Production code should call the wrapper.
pub async fn cleanup_shipped_no_op_brief_at(
    brief_id: &BriefId,
    root: &Path,
    conn: Option<&mut ConnectionManager>,
) {
    cleanup_brief_at(brief_id, root, CleanupDisposition::ShippedNoOp, conn).await;
}

/// Shared body of the per-disposition cleanup helpers. The disposition
/// only influences the wording of the tracing log lines and the `msg`
/// field of the Redis trace event — the workspace dir teardown,
/// idempotency, and error-swallowing behavior are identical across
/// dispositions.
#[tracing::instrument(skip_all, fields(brief = %brief_id.0, disposition = %disposition.label()))]
async fn cleanup_brief_at(
    brief_id: &BriefId,
    root: &Path,
    disposition: CleanupDisposition,
    conn: Option<&mut ConnectionManager>,
) {
    let host_path = root.join("briefs").join(&brief_id.0);
    // Recon scratch sibling (#1501): reuse the single-source-of-truth formula
    // so terminal cleanup tears down exactly the dir the spawner mounted. A
    // local copy of the formula would risk pointing the recon and write passes
    // at different scratch dirs.
    let scratch_path = workspace::brief_scratch_path(root, brief_id);
    let ws = BriefWorkspace {
        brief_id: brief_id.clone(),
        host_path,
        scratch_path,
        // Terminal cleanup operates on paths only — no git identity needed.
        git: None,
    };
    let label = disposition.label();
    if let Err(e) = workspace::destroy_with_disposition(&ws, TerminationDisposition::TearDown).await
    {
        tracing::warn!(
            brief = %brief_id.0,
            error = %e,
            disposition = label,
            "workspace cleanup failed"
        );
    } else {
        tracing::info!(
            brief = %brief_id.0,
            path = %ws.host_path.display(),
            disposition = label,
            "workspace cleaned"
        );
    }
    if let Some(conn) = conn {
        let mut payload = serde_json::json!({
            "msg": format!("workspace cleaned ({label})"),
            "brief_id": brief_id.0,
            "disposition": label,
        });
        if let Some(cause) = disposition.cause_sentinel() {
            payload["cause"] = serde_json::Value::String(cause.to_string());
        }
        let event = Event::new(EventKind::Event { payload });
        let mut writer = RedisTraceWriter::new(conn.clone());
        if let Err(e) = writer.append(brief_id, "lifecycle-driver", &event).await {
            tracing::warn!(
                brief = %brief_id.0,
                error = %e,
                "trace append for workspace-cleanup event failed"
            );
        }
        apply_terminal_ttl(conn, brief_id).await;
        delete_trace_and_body(conn, brief_id).await;
    }
}

/// Best-effort `DEL` of the `:trace` and `:body` keys for a brief. Runs
/// after [`apply_terminal_ttl`] (which covers the `:state` key) so a
/// partial-failure scenario leaves the brief recoverable: if `:trace`
/// and `:body` persist, the brief can still be resumed from the state
/// log; deleting them first would leave a brief with `:state` but no
/// events. Without this step, briefs whose `:state` key was wiped (via
/// terminal Failed cleanup or operator action) but whose `:trace` +
/// `:body` linger become invisible to the state-store-enumerated
/// reapers while still showing up in the dashboard's trace-key scan as
/// orphans — they accumulate indefinitely until manual cleanup. DEL is
/// idempotent; a count of 0 (key already absent) is not an error.
async fn delete_trace_and_body(conn: &mut ConnectionManager, brief_id: &BriefId) {
    let trace_key = brief_id.key_trace();
    if let Err(e) = conn.del::<_, ()>(&trace_key).await {
        tracing::warn!(
            brief = %brief_id.0,
            key = %trace_key,
            error = %e,
            "DEL :trace failed during cleanup"
        );
    }
    let body_key = brief_id.key_body();
    if let Err(e) = conn.del::<_, ()>(&body_key).await {
        tracing::warn!(
            brief = %brief_id.0,
            key = %body_key,
            error = %e,
            "DEL :body failed during cleanup"
        );
    }
}

/// Retention window applied to every `agentry:brief:{id}:*` sibling key
/// when a brief reaches a terminal disposition (Failed or no-op
/// Shipped). 30 days = 2_592_000 seconds. Long enough for operator
/// forensics, short enough to keep Redis bounded in steady state.
/// Single source of truth per the "no metric ratchets" rule generalised
/// to retention: tunable here, no env var, no allowlist.
pub const TERMINAL_BRIEF_TTL_SECONDS: usize = 30 * 24 * 60 * 60;

/// Best-effort TTL pass over every `agentry:brief:{brief_id}:*` sibling
/// key. Discovers keys via `SCAN` (future-proof against new sibling keys
/// landing without an audit of this list) and sets `EXPIRE` on each to
/// [`TERMINAL_BRIEF_TTL_SECONDS`]. Failures (key already gone, transient
/// Redis blip) are logged at DEBUG and skipped — TTL is best-effort and
/// must not block the FSM driver's terminal step.
#[tracing::instrument(skip_all, fields(brief = %brief_id.0))]
async fn apply_terminal_ttl(conn: &mut ConnectionManager, brief_id: &BriefId) {
    let pattern = brief_id.key_siblings_pattern();
    let keys = match redis_io::scan_match(conn, &pattern, 100).await {
        Ok(k) => k,
        Err(e) => {
            tracing::debug!(
                brief = %brief_id.0,
                error = %e,
                "terminal TTL SCAN failed; skipping remainder"
            );
            return;
        }
    };
    for key in keys {
        let res: redis::RedisResult<i64> =
            conn.expire(&key, TERMINAL_BRIEF_TTL_SECONDS as i64).await;
        if let Err(e) = res {
            tracing::debug!(
                brief = %brief_id.0,
                key = %key,
                error = %e,
                "terminal TTL EXPIRE failed; skipping"
            );
        }
    }
}

/// Project a team's topology into the per-node `WalkConfig` consumed by
/// the lifecycle DAG walker. Beta-b deleted the legacy `build_phase_gates`
/// helper and routes the FSM through the walker built from this output.
///
/// Adjacency: walks `team.message_graph` and groups each `MessageEdge` by
/// `from`, with the `to` collected as `NodeId(to.name.0)`.
///
/// Per-node configs: walks `team.roles`, then for each role
///   - `class` is `team.node_classes.get(role.name)`, falling back to
///     `NodeClass("container_bound")` when the role is not pinned in
///     `node_classes` (legacy topologies and operator-gated vertices);
///   - `expected_inbound` is the deduplicated upstream role list from
///     `team.inbound_roles`, mapped to `NodeId`;
///   - `policy` is the first inbound edge's `gate_policy` if any are
///     pinned, falling back to `GatePolicy::AllMustPass` (the legacy
///     hardcoded default that beta-a's `build_phase_gates` already
///     applies for both phases).
#[must_use]
pub fn build_walk_config(
    team: &orchestrator_types::TeamTopology,
) -> orchestrator_types::lifecycle::WalkConfig {
    use orchestrator_types::lifecycle::WalkConfig;
    use orchestrator_types::NodeId;
    use std::collections::HashMap;

    let adjacency: HashMap<NodeId, Vec<NodeId>> =
        team.message_graph
            .iter()
            .fold(HashMap::new(), |mut acc, edge| {
                let from = NodeId(edge.from.name.0.clone());
                let to = NodeId(edge.to.name.0.clone());
                acc.entry(from).or_default().push(to);
                acc
            });

    let node_configs: HashMap<NodeId, _> = team
        .roles
        .iter()
        .map(|role| (NodeId(role.name.0.clone()), node_config_for(team, role)))
        .collect();

    WalkConfig {
        adjacency,
        node_configs,
        // INV-ReworkHardCap: cap at REWORK_HARD_CAP so no topology parameter can
        // yield an effective max above the hard const. `max_retries: 0` still means
        // "no retry" (floor of 1), and topologies may declare fewer rounds than the
        // cap. The cap is NOT raised here — that would be a reviewed PR changing the
        // const, not a topology config.
        max_attempts: team
            .max_retries
            .clamp(1, orchestrator_types::lifecycle::REWORK_HARD_CAP),
    }
}

/// Resolve the per-node configuration for a single `role`. Falls back
/// to `NodeClass("container_bound")` when the role is not pinned in
/// `team.node_classes` (legacy topologies and operator-gated vertices)
/// and to `GatePolicy::AllMustPass` when no inbound edge declares a
/// policy (the hardcoded default that beta-a's `build_phase_gates`
/// applied for both phases).
fn node_config_for(
    team: &orchestrator_types::TeamTopology,
    role: &orchestrator_types::RoleRef,
) -> orchestrator_types::lifecycle::NodeConfig {
    use orchestrator_types::lifecycle::{GatePolicy, NodeConfig};
    use orchestrator_types::team::NodeClass;
    use orchestrator_types::NodeId;

    let class = team
        .node_classes
        .get(&role.name)
        .cloned()
        .unwrap_or_else(|| NodeClass("container_bound".to_string()));
    let expected_inbound: Vec<NodeId> = team
        .inbound_roles(role)
        .into_iter()
        .map(|r| NodeId(r.name.0.clone()))
        .collect();
    let policy = team
        .incoming(role)
        .iter()
        .find_map(|e| e.gate_policy.clone())
        .unwrap_or(GatePolicy::AllMustPass);
    NodeConfig {
        class,
        expected_inbound,
        policy,
    }
}

/// Derive the topology root from a `WalkConfig` — the unique node whose
/// `expected_inbound` is empty. Returns `Err(Reason::TopologyInvalid)`
/// when no such node exists or when more than one does (a topology-data
/// bug that the projector flags by failing the brief rather than
/// silently routing through an arbitrary node).
pub fn derive_entry_node(
    walk_config: &orchestrator_types::lifecycle::WalkConfig,
) -> std::result::Result<orchestrator_types::NodeId, orchestrator_types::lifecycle::Reason> {
    let roots: Vec<&orchestrator_types::NodeId> = walk_config
        .node_configs
        .iter()
        .filter(|(_, cfg)| cfg.expected_inbound.is_empty())
        .map(|(id, _)| id)
        .collect();
    match roots.len() {
        0 => Err(orchestrator_types::lifecycle::Reason::TopologyInvalid {
            detail: "no entry vertex (every node has at least one expected_inbound)".to_string(),
        }),
        1 => Ok(roots[0].clone()),
        n => Err(orchestrator_types::lifecycle::Reason::TopologyInvalid {
            detail: format!("expected exactly one entry vertex, found {n}"),
        }),
    }
}

/// Scan a brief's trace stream and return the per-role inbox map via
/// [`crate::brief_execution_driver::group_messages_by_role`]. Trace read errors return
/// an empty map with a WARN log — a transient Redis hiccup must not
/// crash a brief in flight; the caller falls back to the in-process
/// slice. See `brief_execution_driver::group_messages_by_role` for the reconstruction
/// semantics and the phase-5 equivalence invariant.
///
/// RFC v4 step 6: moved from `daemon.rs` and threaded behind a
/// `&mut impl TraceReader` so the daemon does not invoke
/// `orchestrator_infra::redis_io::read_trace_range` directly. The
/// transient-error policy (warn + empty fallback) stays on this side
/// — that decision is brief-lifecycle policy, not infra policy.
pub async fn messages_by_role_from_trace(
    reader: &mut impl TraceReader,
    brief_id: &BriefId,
) -> HashMap<String, Vec<RoutedMessage>> {
    let entries = match reader.read_range(brief_id, 4096).await {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(
                brief = %brief_id,
                error = %e,
                "messages_by_role_from_trace xrange failed; returning empty map"
            );
            return HashMap::new();
        }
    };
    crate::brief_execution_driver::group_messages_by_role(&entries)
}
