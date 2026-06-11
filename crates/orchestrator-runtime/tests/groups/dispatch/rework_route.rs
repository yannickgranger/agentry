//! Regression tests for the cause-routed `ReworkNeeded` classification
//! (`outcome.md ## ReworkRoute`, brf_work_1762_v4 RCA).
//!
//! A `ReworkNeeded` verdict is not one thing: the ci-watcher emits it for
//! a code-red CI result (a genuine, budget-consuming rework), for a poll
//! window exhausted with CI still pending/unreachable (stay — respawn the
//! watcher), and for an infrastructure-classified red (`infra_ci`,
//! INV-InfraBlockerNoBump — never budget-consuming). Collapsing them into
//! one rework class made the driver's `await_fsm_settled` barrier wait on
//! a retry bump the FSM (seeing `CiResult(Pending)`, a no-op) never
//! performs — a guaranteed 10-minute stall and an opaque
//! `acceptance_failed: fsm_settled barrier timeout` terminal.

use orchestrator_runtime::outcome_processing::{rework_route, ReworkRoute};

#[test]
fn no_reason_routes_rework() {
    assert_eq!(rework_route(None), ReworkRoute::Rework);
}

#[test]
fn reviewer_style_uncaused_reason_routes_rework() {
    // A reason without the `cause:` prefix (free text) is a code rework.
    assert_eq!(rework_route(Some("findings attached")), ReworkRoute::Rework);
}

#[test]
fn unrecognized_cause_routes_rework() {
    // Conservative default: a future cause slug must take an explicit
    // position in the routing table before it can stop consuming budget.
    assert_eq!(
        rework_route(Some("cause:some_future_cause")),
        ReworkRoute::Rework
    );
}

#[test]
fn ci_runner_pending_routes_stay() {
    assert_eq!(
        rework_route(Some("cause:ci_runner_pending")),
        ReworkRoute::Stay
    );
}

#[test]
fn ci_runner_unreachable_routes_stay() {
    assert_eq!(
        rework_route(Some("cause:ci_runner_unreachable")),
        ReworkRoute::Stay
    );
}

#[test]
fn infra_ci_routes_infra_fail() {
    assert_eq!(rework_route(Some("cause:infra_ci")), ReworkRoute::InfraFail);
}

#[test]
fn infra_acceptance_routes_infra_fail() {
    // cause:infra_acceptance — reviewer-mechanical emits this when the
    // acceptance command exited non-zero but no failure marker was
    // identifiable (INV-review-mechanical-blocker-actionable). An
    // unidentifiable acceptance failure is not actionable by a coder
    // rework and must not consume the retry budget (INV-InfraBlockerNoBump).
    assert_eq!(
        rework_route(Some("cause:infra_acceptance")),
        ReworkRoute::InfraFail
    );
}

#[test]
fn stay_cause_without_prefix_routes_rework() {
    // The slug must arrive `cause:`-prefixed (spawner::compute_verdict's
    // propagation contract); a bare slug is free text, not a cause.
    assert_eq!(rework_route(Some("ci_runner_pending")), ReworkRoute::Rework);
}
