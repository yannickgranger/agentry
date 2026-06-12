//! Daemon-liveness heartbeat fence (#1968) — regression coverage for
//! `INV-orchestration-liveness-in-every-silent-state`
//! (`orchestration.md ## BriefSequencer`, "Liveness surface").
//!
//! The INV: every state in which the intake loop can be silent indefinitely
//! (idle stream read, pending-redeploy hold, per-project permit wait)
//! refreshes the liveness record; there is no reachable loop state that is
//! both long-lived and liveness-mute. A log-mtime liveness watcher cannot tell
//! any silent state from a wedge, and on 2026-06-12 that ambiguity killed two
//! healthy daemons. The fix routes a heartbeat through `record_liveness` at
//! each silent state.
//!
//! Like `sequencer_hold.rs`, the heartbeat *wiring* is a structural property
//! of `run` / `acquire_project_permit` (an `async fn` infinite loop and a
//! `pub(crate)` helper, neither directly drivable from the peer test crate):
//!
//! - `run`'s `poll_redeploy_hold => Ok(true)` branch records `RedeployHold`;
//! - `run`'s `read_next_brief => Ok(None)` branch records `Idle`;
//! - `run`'s `read_next_brief => Ok(Some)` branch records `Dispatching`;
//! - `acquire_project_permit`, when the non-blocking `try_acquire_owned` probe
//!   fails (slot contended), records `AwaitingPermit` *before* the blocking
//!   `acquire_owned().await` — and writes nothing on the free-slot fast path.
//!
//! What this module locks deterministically is the contract those call sites
//! depend on: the four silent/active states are a *closed, distinct* set with
//! stable wire tags. Collapsing two states, renaming a tag, or dropping one
//! breaks the watcher's attribution and fails here.

use orchestrator_types::LivenessState;

/// The three silent states plus the active dispatch state must each carry a
/// distinct, stable tag. A watcher keys its attribution off these tags; a
/// collision or silent rename would make "idle" indistinguishable from
/// "redeploy hold" again — the exact #1968 regression.
#[test]
fn silent_states_have_distinct_stable_tags() {
    let all = [
        LivenessState::Idle,
        LivenessState::RedeployHold,
        LivenessState::AwaitingPermit,
        LivenessState::Dispatching,
    ];
    let tags: Vec<&str> = all.iter().map(|s| s.tag()).collect();
    assert_eq!(
        tags,
        vec!["idle", "redeploy_hold", "awaiting_permit", "dispatching"],
        "the watcher depends on these exact tags; a rename needs a coordinated watcher change"
    );

    let mut deduped = tags.clone();
    deduped.sort_unstable();
    deduped.dedup();
    assert_eq!(
        deduped.len(),
        all.len(),
        "every liveness state must have a distinct tag — no two silent states may collapse"
    );
}

/// The three *silent* states named by
/// `INV-orchestration-liveness-in-every-silent-state` (idle stream read,
/// pending-redeploy hold, per-project permit wait) are each present and named.
/// This is the explicit enumeration the loop wiring above relies on: every
/// infinite-silence branch maps to one of these, so the INV's "no reachable
/// loop state is both long-lived and liveness-mute" has a typed home.
#[test]
fn three_silent_states_are_named() {
    // Idle (empty XREAD), RedeployHold (admission hold), AwaitingPermit
    // (project cap reached) — the three states that emitted no log line.
    assert_eq!(LivenessState::Idle.tag(), "idle");
    assert_eq!(LivenessState::RedeployHold.tag(), "redeploy_hold");
    assert_eq!(LivenessState::AwaitingPermit.tag(), "awaiting_permit");
}
