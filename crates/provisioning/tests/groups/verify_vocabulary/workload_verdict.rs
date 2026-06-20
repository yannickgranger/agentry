//! `WorkloadVerdict::outcome()` aggregate-derivation rule + round-trip.
//! See specs/concepts/provisioning.md.

use provisioning::{CheckOutcome, ProvisionCheck, WorkloadVerdict};

fn check(id: &str, outcome: CheckOutcome) -> ProvisionCheck {
    ProvisionCheck {
        id: id.to_string(),
        outcome,
    }
}

fn fail() -> CheckOutcome {
    CheckOutcome::Fail {
        expected: "x".to_string(),
        actual: "y".to_string(),
    }
}

fn degraded() -> CheckOutcome {
    CheckOutcome::Degraded {
        reason: "skipped".to_string(),
    }
}

#[test]
fn all_pass_aggregates_to_pass() {
    let v = WorkloadVerdict {
        checks: vec![
            check("W1", CheckOutcome::Pass),
            check("W2", CheckOutcome::Pass),
            check("W3", CheckOutcome::Pass),
        ],
    };
    assert_eq!(v.outcome(), CheckOutcome::Pass);
}

#[test]
fn empty_battery_is_vacuously_pass() {
    let v = WorkloadVerdict { checks: vec![] };
    assert_eq!(v.outcome(), CheckOutcome::Pass);
}

#[test]
fn any_fail_aggregates_to_fail_naming_the_check() {
    let v = WorkloadVerdict {
        checks: vec![check("W1", CheckOutcome::Pass), check("W2", fail())],
    };
    match v.outcome() {
        CheckOutcome::Fail { actual, .. } => assert!(actual.contains("W2")),
        other => panic!("expected Fail, got {other:?}"),
    }
}

#[test]
fn fail_takes_precedence_over_degraded() {
    let v = WorkloadVerdict {
        checks: vec![check("W1", degraded()), check("W2", fail())],
    };
    assert!(matches!(v.outcome(), CheckOutcome::Fail { .. }));
}

#[test]
fn degraded_without_fail_aggregates_to_degraded() {
    let v = WorkloadVerdict {
        checks: vec![check("W1", CheckOutcome::Pass), check("W3", degraded())],
    };
    match v.outcome() {
        CheckOutcome::Degraded { reason } => assert!(reason.contains("W3")),
        other => panic!("expected Degraded, got {other:?}"),
    }
}

#[test]
fn round_trips() {
    let v = WorkloadVerdict {
        checks: vec![check("W1", CheckOutcome::Pass)],
    };
    let json = serde_json::to_string(&v).expect("serialize");
    let back: WorkloadVerdict = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, v);
}
