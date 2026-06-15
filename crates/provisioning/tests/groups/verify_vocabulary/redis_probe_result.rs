//! R1's classification rule: `RedisProbeResult::classify()` -> `CheckOutcome`.
//! See specs/concepts/provisioning.md.

use provisioning::{CheckOutcome, RedisProbeResult};

#[test]
fn round_tripped_classifies_as_pass() {
    assert_eq!(
        RedisProbeResult::RoundTripped.classify(),
        CheckOutcome::Pass
    );
}

#[test]
fn auth_required_classifies_as_degraded() {
    assert!(matches!(
        RedisProbeResult::AuthRequired.classify(),
        CheckOutcome::Degraded { .. }
    ));
}

#[test]
fn unreachable_classifies_as_fail_carrying_the_detail() {
    let r = RedisProbeResult::Unreachable {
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
        RedisProbeResult::RoundTripped,
        RedisProbeResult::AuthRequired,
        RedisProbeResult::Unreachable {
            detail: "x".to_string(),
        },
    ] {
        let json = serde_json::to_string(&r).expect("serialize");
        let back: RedisProbeResult = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, r);
    }
}
