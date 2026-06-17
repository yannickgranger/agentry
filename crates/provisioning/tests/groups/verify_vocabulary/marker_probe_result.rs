//! `MarkerProbeResult::evaluate` maps the D1 post-boot observation to a
//! `CheckOutcome` by comparing the daemon's marker SHA against the basis,
//! independent of any real redis. See specs/concepts/provisioning.md ## MarkerProbeResult.

use provisioning::{CheckOutcome, MarkerProbeResult};

#[test]
fn matching_sha_is_pass() {
    let observed = MarkerProbeResult::Observed {
        sha: "abc123".to_string(),
    };
    assert_eq!(observed.evaluate("abc123"), CheckOutcome::Pass);
}

#[test]
fn differing_sha_is_fail_naming_both() {
    let observed = MarkerProbeResult::Observed {
        sha: "daemonsha".to_string(),
    };
    match observed.evaluate("basissha") {
        CheckOutcome::Fail { expected, actual } => {
            assert!(expected.contains("basissha"));
            assert!(actual.contains("daemonsha"));
        }
        other => panic!("expected Fail, got {other:?}"),
    }
}

#[test]
fn absent_marker_is_fail() {
    assert!(matches!(
        MarkerProbeResult::Absent.evaluate("anysha"),
        CheckOutcome::Fail { .. }
    ));
}

#[test]
fn unreadable_is_fail_carrying_the_cause() {
    let result = MarkerProbeResult::Unreadable {
        detail: "boom".to_string(),
    };
    match result.evaluate("anysha") {
        CheckOutcome::Fail { actual, .. } => assert_eq!(actual, "boom"),
        other => panic!("expected Fail, got {other:?}"),
    }
}
