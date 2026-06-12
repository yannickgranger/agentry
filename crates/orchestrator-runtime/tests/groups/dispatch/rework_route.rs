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

// ---------------------------------------------------------------------------
// findings_are_substrate_only — #1985 budget-neutral routing of substrate rounds
// ---------------------------------------------------------------------------

use orchestrator_runtime::outcome_processing::findings_are_substrate_only;
use orchestrator_types::{FindingOrigin, ReviewFinding, Severity};

fn substrate_blocker() -> ReviewFinding {
    ReviewFinding {
        file: None,
        line: None,
        severity: Severity::Blocker,
        origin: FindingOrigin::Mechanical {
            tool: "ra-query".into(),
            rule: Some("ra_query_unavailable".into()),
        },
        category: "fence".into(),
        message: "ra-query unavailable — substrate must be repaired".into(),
        suggested_fix: None,
        prohibitions: vec![],
        requirements: vec![],
    }
}

fn cargo_blocker() -> ReviewFinding {
    ReviewFinding {
        file: None,
        line: None,
        severity: Severity::Blocker,
        origin: FindingOrigin::Mechanical {
            tool: "cargo".into(),
            rule: None,
        },
        category: "compile".into(),
        message: "type error".into(),
        suggested_fix: None,
        prohibitions: vec![],
        requirements: vec![],
    }
}

#[test]
fn substrate_only_findings_route_infra_fail_not_rework() {
    // The #1985 budget-neutrality pin: a round whose only Blocker is the
    // ra_query_unavailable substrate signal is infra-shaped — it must NOT
    // become a budget-consuming rework (INV-InfraBlockerNoBump). The driver
    // routes it to InfraFail (terminal, no budget bump, no blind respawn).
    assert!(
        findings_are_substrate_only(&[substrate_blocker()]),
        "a substrate-only round is infra-shaped (#1985)"
    );
}

#[test]
fn mixed_substrate_and_code_blocker_is_not_substrate_only() {
    // Substrate noise must not launder a genuine code failure: a round
    // carrying a real cargo blocker alongside a substrate blocker keeps its
    // normal (budget-consuming) rework route.
    assert!(
        !findings_are_substrate_only(&[substrate_blocker(), cargo_blocker()]),
        "a mixed round is NOT substrate-only — the real blocker keeps its route"
    );
}

#[test]
fn no_blockers_is_not_substrate_only() {
    // An empty set, or Warns only, has no infra cause to surface.
    assert!(
        !findings_are_substrate_only(&[]),
        "no findings → not substrate-only"
    );
    let warn = ReviewFinding {
        severity: Severity::Warn,
        ..substrate_blocker()
    };
    assert!(
        !findings_are_substrate_only(&[warn]),
        "a substrate-shaped Warn (not a Blocker) is not a substrate-only round"
    );
}
