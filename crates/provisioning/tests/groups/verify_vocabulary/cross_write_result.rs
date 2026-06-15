//! R3's behavioural classification rule: `CrossWriteResult::classify()` ->
//! `CheckOutcome`. See specs/concepts/provisioning.md ## CrossWriteResult.

use provisioning::{CheckOutcome, CrossWriteResult};

#[test]
fn isolated_classifies_as_pass() {
    assert_eq!(CrossWriteResult::Isolated.classify(), CheckOutcome::Pass);
}

#[test]
fn leaked_classifies_as_fail_carrying_the_detail() {
    // The #1268/#1270 shape: a write to one instance surfaced in another.
    let r = CrossWriteResult::Leaked {
        detail: "state -> sccache".to_string(),
    };
    match r.classify() {
        CheckOutcome::Fail { actual, .. } => assert!(actual.contains("state -> sccache")),
        other => panic!("expected Fail, got {other:?}"),
    }
}

#[test]
fn auth_required_classifies_as_degraded() {
    assert!(matches!(
        CrossWriteResult::AuthRequired.classify(),
        CheckOutcome::Degraded { .. }
    ));
}

#[test]
fn unreachable_classifies_as_fail_carrying_the_detail() {
    let r = CrossWriteResult::Unreachable {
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
        CrossWriteResult::Isolated,
        CrossWriteResult::Leaked {
            detail: "a -> b".to_string(),
        },
        CrossWriteResult::AuthRequired,
        CrossWriteResult::Unreachable {
            detail: "x".to_string(),
        },
    ] {
        let json = serde_json::to_string(&r).expect("serialize");
        let back: CrossWriteResult = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, r);
    }
}
