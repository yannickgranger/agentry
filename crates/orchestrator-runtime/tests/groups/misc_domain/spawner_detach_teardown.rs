//! Issue #999 — `should_detach_finalize` is the predicate that splits the
//! post-event-loop teardown into a synchronous slow path (no terminal event,
//! wall-clock budget exceeded, or permit violation — exit_code is
//! load-bearing for the verdict, so we must wait) and a background fast path
//! (role emitted a terminal `done` event cleanly — the verdict is derivable
//! from the event alone and the daemon can advance the next batch without
//! blocking on podman's stderr drain + child reap).
//!
//! The end-to-end timing claim — that `finalize` returns within milliseconds
//! of the terminal event on the fast path even when the child takes seconds
//! to actually exit — is not exercised here. `tokio::process::Child` provides
//! no introspection API (mirroring the rationale in `spawner_test.rs`); a
//! real-podman timing harness belongs in the integration-live test surface,
//! not the unit boundary. This file pins the predicate that gates the path
//! split; the call-site in `finalize` is a one-liner over its return value.

use orchestrator_runtime::spawner::should_detach_finalize;
use orchestrator_types::{DoneReason, Event, EventKind, EventVerdict};

fn done_event(verdict: EventVerdict) -> Event {
    Event::new(EventKind::Done {
        verdict,
        refusal_count: 0,
        reason: None,
    })
}

fn done_event_with_cause(verdict: EventVerdict, cause: &str) -> Event {
    Event::new(EventKind::Done {
        verdict,
        refusal_count: 0,
        reason: Some(DoneReason {
            cause: cause.to_string(),
            exit_code: None,
            disagreements: Vec::new(),
        }),
    })
}

#[test]
fn detaches_when_terminal_shipped_and_no_other_signal() {
    let terminal = done_event(EventVerdict::Shipped);
    assert!(should_detach_finalize(Some(&terminal), false, None, false));
}

#[test]
fn detaches_when_terminal_rework_needed_and_no_other_signal() {
    let terminal = done_event(EventVerdict::ReworkNeeded);
    assert!(should_detach_finalize(Some(&terminal), false, None, false));
}

#[test]
fn detaches_when_terminal_failed_with_cause_and_no_other_signal() {
    // `cause:self_review_disagreed` flows through compute_verdict's
    // event-cause propagation. The verdict is fully determined by the
    // terminal event; exit_code is not load-bearing on this path.
    let terminal = done_event_with_cause(EventVerdict::Failed, "self_review_disagreed");
    assert!(should_detach_finalize(Some(&terminal), false, None, false));
}

#[test]
fn sync_path_when_no_terminal_event() {
    // No `done` event means compute_verdict falls into the
    // "agent exited without done event (code=...)" branch, which embeds
    // the exit_code in the reason string. exit_code is load-bearing;
    // must wait synchronously.
    assert!(!should_detach_finalize(None, false, None, false));
}

#[test]
fn sync_path_when_timed_out_even_if_terminal_present() {
    // wall-clock budget exceeded: the read loop was dropped, the
    // spawner called `podman stop`; finalize must wait for the kill to
    // resolve before considering the slot free. A spurious terminal
    // event captured before the timeout (rare race) does not unlock
    // the fast path.
    let terminal = done_event(EventVerdict::Shipped);
    assert!(!should_detach_finalize(Some(&terminal), true, None, false));
}

#[test]
fn sync_path_when_permit_violation_even_if_terminal_present() {
    // permit violation: the read loop killed the container mid-stream;
    // finalize must wait synchronously for the same reason as the
    // timeout path. The PermitViolation verdict is constructed from
    // the violation string, not the terminal event.
    let terminal = done_event(EventVerdict::Shipped);
    assert!(!should_detach_finalize(
        Some(&terminal),
        false,
        Some("net:allow:forbidden.example.com"),
        false
    ));
}

#[test]
fn sync_path_when_no_terminal_and_timed_out() {
    // Belt-and-braces: the most degenerate edge case must also stay sync.
    assert!(!should_detach_finalize(None, true, None, false));
}

#[test]
fn sync_path_when_suppressed_recon_pass_even_with_clean_terminal() {
    // #1499 two-pass: the recon pass runs suppressed and emits a clean `done`
    // (run_recon_pass -> emit_done(Shipped)). Detaching its teardown would let
    // dispatch spawn the write pass's `podman run --name agentry-<agent_id>`
    // before the recon container's `--rm` removal completed, colliding on the
    // shared container name and exiting 125. The suppressed pass MUST finalize
    // synchronously so the name is free before the write pass spawns.
    let terminal = done_event(EventVerdict::Shipped);
    assert!(!should_detach_finalize(Some(&terminal), false, None, true));
}
