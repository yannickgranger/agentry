//! `ProvisionVerdict::outcome()` aggregate-derivation rule + round-trip.
//! See specs/concepts/provisioning.md.

use provisioning::{CheckOutcome, ProvisionCheck, ProvisionVerdict};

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
        reason: "NOAUTH".to_string(),
    }
}

#[test]
fn all_pass_aggregates_to_pass() {
    let v = ProvisionVerdict {
        checks: vec![
            check("R1", CheckOutcome::Pass),
            check("R2", CheckOutcome::Pass),
        ],
    };
    assert_eq!(v.outcome(), CheckOutcome::Pass);
}

#[test]
fn empty_battery_is_vacuously_pass() {
    let v = ProvisionVerdict { checks: vec![] };
    assert_eq!(v.outcome(), CheckOutcome::Pass);
}

#[test]
fn any_fail_aggregates_to_fail_naming_the_check() {
    let v = ProvisionVerdict {
        checks: vec![check("R1", CheckOutcome::Pass), check("R2", fail())],
    };
    match v.outcome() {
        CheckOutcome::Fail { actual, .. } => assert!(actual.contains("R2")),
        other => panic!("expected Fail, got {other:?}"),
    }
}

#[test]
fn fail_takes_precedence_over_degraded() {
    let v = ProvisionVerdict {
        checks: vec![check("R1", degraded()), check("R2", fail())],
    };
    assert!(matches!(v.outcome(), CheckOutcome::Fail { .. }));
}

#[test]
fn degraded_without_fail_aggregates_to_degraded() {
    let v = ProvisionVerdict {
        checks: vec![check("R1", CheckOutcome::Pass), check("R2", degraded())],
    };
    match v.outcome() {
        CheckOutcome::Degraded { reason } => assert!(reason.contains("R2")),
        other => panic!("expected Degraded, got {other:?}"),
    }
}

#[test]
fn round_trips() {
    let v = ProvisionVerdict {
        checks: vec![check("R1", CheckOutcome::Pass)],
    };
    let json = serde_json::to_string(&v).expect("serialize");
    let back: ProvisionVerdict = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, v);
}
