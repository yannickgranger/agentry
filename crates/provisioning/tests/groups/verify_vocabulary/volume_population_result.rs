//! `VolumePopulationResult::evaluate()` — the W1 observation→verdict mapping.
//! See specs/concepts/provisioning.md.

use provisioning::{CheckOutcome, VolumePopulationResult};

#[test]
fn populated_at_declared_sha_passes() {
    let r = VolumePopulationResult::Populated {
        sha: "abc123".to_string(),
    };
    assert_eq!(r.evaluate("abc123"), CheckOutcome::Pass);
}

#[test]
fn populated_at_wrong_sha_fails_naming_both() {
    let r = VolumePopulationResult::Populated {
        sha: "deadbeef".to_string(),
    };
    match r.evaluate("abc123") {
        CheckOutcome::Fail { expected, actual } => {
            assert!(expected.contains("abc123"));
            assert!(actual.contains("deadbeef"));
        }
        other => panic!("expected Fail, got {other:?}"),
    }
}

#[test]
fn unpopulated_is_the_boot_blocker_fail() {
    let r = VolumePopulationResult::Unpopulated;
    match r.evaluate("abc123") {
        CheckOutcome::Fail { actual, .. } => assert!(actual.contains("empty")),
        other => panic!("expected Fail, got {other:?}"),
    }
}

#[test]
fn unreadable_carries_the_cause() {
    let r = VolumePopulationResult::Unreadable {
        detail: "permission denied".to_string(),
    };
    match r.evaluate("abc123") {
        CheckOutcome::Fail { actual, .. } => assert!(actual.contains("permission denied")),
        other => panic!("expected Fail, got {other:?}"),
    }
}

#[test]
fn round_trips() {
    let r = VolumePopulationResult::Populated {
        sha: "abc123".to_string(),
    };
    let json = serde_json::to_string(&r).expect("serialize");
    let back: VolumePopulationResult = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, r);
}
