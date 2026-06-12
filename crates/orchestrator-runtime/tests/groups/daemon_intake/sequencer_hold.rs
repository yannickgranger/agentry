//! Pending-redeploy admission hold + quiescence-notify tests (#1834b).
//!
//! Pure coverage for `apply_quiescence_notify` — the edge-triggered notify
//! logic extracted from the intake loop. The hold itself is a structural
//! property of `run`: `poll_redeploy_hold` returns `Ok(true)` whenever a
//! marker is present, causing the loop to sleep and `continue` without calling
//! `process_next_brief` (so `last_id` is never advanced). Admission resumes
//! in-order from the persisted cursor when the marker clears.

use orchestrator_runtime::brief_sequencer::apply_quiescence_notify;
use orchestrator_runtime::redeploy_preflight::{InflightBrief, InflightReason};
use orchestrator_types::{now, BriefId, PendingRedeploy, RedeployTarget};

fn test_marker() -> PendingRedeploy {
    PendingRedeploy {
        requesting_session: "test-session".into(),
        merged_base_sha: "deadbeef1234".into(),
        targets: vec![RedeployTarget::Daemon],
        requested_at: now(),
        quiesced_at: None,
    }
}

fn inflight(id: &str) -> InflightBrief {
    InflightBrief {
        brief_id: BriefId(id.to_string()),
        reason: InflightReason::NonTerminalState,
    }
}

/// Empty fleet + unnotified marker: the notify fires, quiesced_at is set.
/// This covers: "notify emitted exactly once on quiescence with marker pending"
/// — first occurrence.
#[test]
fn quiescent_empty_fleet_triggers_notify_and_sets_quiesced_at() {
    let mut marker = test_marker();
    let notified = apply_quiescence_notify(&mut marker, &[]);
    assert!(
        notified,
        "notify must fire on first observation of quiescent fleet"
    );
    assert!(
        marker.quiesced_at.is_some(),
        "quiesced_at must be set after the notification fires"
    );
}

/// Non-empty fleet: hold is active but the fleet has not drained.
/// No notification should fire.
#[test]
fn non_empty_fleet_does_not_trigger_notify() {
    let mut marker = test_marker();
    let notified = apply_quiescence_notify(&mut marker, &[inflight("brf_still_running")]);
    assert!(
        !notified,
        "notify must not fire while fleet has in-flight briefs"
    );
    assert!(
        marker.quiesced_at.is_none(),
        "quiesced_at must remain None when fleet is not quiescent"
    );
}

/// Already-notified marker: quiesced_at is already set (e.g. daemon restarted
/// after the notification was persisted). The notify must not re-fire.
/// This covers: "notify emitted exactly once" — dedup via persisted mark.
#[test]
fn already_notified_marker_does_not_re_notify() {
    let mut marker = test_marker();
    marker.quiesced_at = Some(now());
    let prior_at = marker.quiesced_at;
    let notified = apply_quiescence_notify(&mut marker, &[]);
    assert!(
        !notified,
        "notify must not re-fire when quiesced_at is already set"
    );
    assert_eq!(
        marker.quiesced_at, prior_at,
        "quiesced_at must not be overwritten on a re-poll"
    );
}

/// Already-notified marker with a non-empty fleet: still no re-notify.
/// Belt-and-suspenders: both dedup conditions active simultaneously.
#[test]
fn already_notified_with_inflight_does_not_re_notify() {
    let mut marker = test_marker();
    marker.quiesced_at = Some(now());
    let notified = apply_quiescence_notify(&mut marker, &[inflight("brf_still_running")]);
    assert!(
        !notified,
        "notify must not fire when already notified, even with in-flight briefs"
    );
}
