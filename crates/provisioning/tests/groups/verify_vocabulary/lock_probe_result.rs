//! `LockProbeResult::classify` maps the D1 observation to a `CheckOutcome`,
//! independent of any real flock. See specs/concepts/provisioning.md ## LockProbeResult.

use provisioning::{CheckOutcome, LockProbeResult};

#[test]
fn free_is_pass() {
    assert_eq!(LockProbeResult::Free.classify(), CheckOutcome::Pass);
}

#[test]
fn held_with_pid_is_fail_naming_the_pid() {
    match (LockProbeResult::Held { holder: Some(1234) }).classify() {
        CheckOutcome::Fail { actual, .. } => assert!(actual.contains("1234")),
        other => panic!("expected Fail, got {other:?}"),
    }
}

#[test]
fn held_without_pid_is_fail() {
    assert!(matches!(
        (LockProbeResult::Held { holder: None }).classify(),
        CheckOutcome::Fail { .. }
    ));
}

#[test]
fn unreadable_is_fail_carrying_the_cause() {
    match (LockProbeResult::Unreadable {
        detail: "boom".to_string(),
    })
    .classify()
    {
        CheckOutcome::Fail { actual, .. } => assert_eq!(actual, "boom"),
        other => panic!("expected Fail, got {other:?}"),
    }
}
