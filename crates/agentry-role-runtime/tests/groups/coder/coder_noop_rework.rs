//! Behavior tests for the v0 exitpoint zero-change rework-awareness path.
//!
//! Spec: specs/concepts/brief_lifecycle.md ## DisagreementSummary
//! (no-op rework paragraph). A zero-change short-circuit on a rework iteration
//! (bundle carries blocker findings) must park a coder↔verifier disagreement
//! for captain adjudication — never ship. A first-attempt no-op (no prior
//! findings) remains a legitimate ship.

use agentry_role_runtime::bundle::PriorFinding;
use agentry_role_runtime::precommit_gate::rework_noop_park_decision;

#[test]
fn noop_rework_with_findings_parks_disagreements_not_shipped() {
    let findings = vec![
        PriorFinding {
            message: "fn run cognitive complexity exceeds threshold".into(),
            prohibitions: vec!["do not add branches to fn run".into()],
            requirements: vec!["extract decision to a focused unit".into()],
            ordinal: 0,
        },
        PriorFinding {
            message: "position-less model blocker".into(),
            prohibitions: vec![],
            requirements: vec![],
            ordinal: 1,
        },
    ];
    let outcome = rework_noop_park_decision(&findings);
    assert!(
        outcome.is_some(),
        "rework no-op with blocker findings must produce park disagreements, not ship"
    );
    let disagreements = outcome.expect("asserted Some above");
    assert_eq!(
        disagreements.len(),
        findings.len(),
        "one disagreement per blocker finding"
    );
    assert!(
        disagreements[0].applied_form.contains("no change"),
        "applied_form must record the no-change outcome"
    );
    assert!(
        !disagreements[0].rationale.is_empty(),
        "rationale must explain why the coder parked"
    );
    assert_eq!(
        disagreements[0].spec_ref, None,
        "no spec_ref on noop-rework disagreements"
    );
    assert_eq!(disagreements[0].verb, findings[0].message);
    assert_eq!(disagreements[1].verb, findings[1].message);
}

#[test]
fn noop_first_attempt_without_findings_ships() {
    let outcome = rework_noop_park_decision(&[]);
    assert!(
        outcome.is_none(),
        "first-attempt no-op (no prior blocker findings) must ship — None signals the caller to emit done(Shipped)"
    );
}
