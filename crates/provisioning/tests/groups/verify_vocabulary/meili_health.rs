//! M1's classification rule: `MeiliHealth::classify()` -> `CheckOutcome`.
//! See specs/concepts/provisioning.md ## MeiliHealth.

use provisioning::{CheckOutcome, MeiliHealth};

#[test]
fn available_classifies_as_pass() {
    assert_eq!(MeiliHealth::Available.classify(), CheckOutcome::Pass);
}

#[test]
fn unavailable_classifies_as_fail_carrying_the_detail() {
    let r = MeiliHealth::Unavailable {
        detail: "GET /health returned 503".to_string(),
    };
    match r.classify() {
        CheckOutcome::Fail { actual, .. } => assert!(actual.contains("503")),
        other => panic!("expected Fail, got {other:?}"),
    }
}

#[test]
fn unreachable_classifies_as_fail_carrying_the_detail() {
    let r = MeiliHealth::Unreachable {
        detail: "connection refused".to_string(),
    };
    match r.classify() {
        CheckOutcome::Fail { actual, .. } => assert!(actual.contains("connection refused")),
        other => panic!("expected Fail, got {other:?}"),
    }
}

#[test]
fn round_trips_serde() {
    for r in [
        MeiliHealth::Available,
        MeiliHealth::Unavailable {
            detail: "x".to_string(),
        },
        MeiliHealth::Unreachable {
            detail: "y".to_string(),
        },
    ] {
        let json = serde_json::to_string(&r).expect("serialize");
        let back: MeiliHealth = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, r);
    }
}
