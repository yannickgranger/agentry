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
fn auth_rejected_classifies_as_fail_naming_divergence() {
    // A supplied-but-rejected secret (WRONGPASS) is a create/connect divergence —
    // a verify-time Fail whose message names the candidate cause (RFC §6.1).
    let r = RedisProbeResult::AuthRejected {
        detail: "WRONGPASS invalid username-password pair".to_string(),
    };
    match r.classify() {
        CheckOutcome::Fail { actual, .. } => {
            assert!(
                actual.contains("create/connect password divergence"),
                "Fail should name the divergence cause: {actual}"
            );
            assert!(
                actual.contains("WRONGPASS"),
                "Fail should carry the cause: {actual}"
            );
        }
        other => panic!("expected Fail, got {other:?}"),
    }
}

#[test]
fn round_trips_serde() {
    for r in [
        RedisProbeResult::RoundTripped,
        RedisProbeResult::AuthRequired,
        RedisProbeResult::AuthRejected {
            detail: "WRONGPASS".to_string(),
        },
        RedisProbeResult::Unreachable {
            detail: "x".to_string(),
        },
    ] {
        let json = serde_json::to_string(&r).expect("serialize");
        let back: RedisProbeResult = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, r);
    }
}
