//! `RunnerProvenanceResult::evaluate` — the pure U1 rule: compare a runner's
//! observed build SHA against the deploy basis. No exec, no I/O.
//! See specs/concepts/provisioning.md ## RunnerProvenanceResult.

use provisioning::{CheckOutcome, RunnerProvenanceResult};

#[test]
fn matching_sha_passes() {
    let observed = RunnerProvenanceResult::Observed {
        sha: "abc123".to_string(),
    };
    assert_eq!(observed.evaluate("abc123"), CheckOutcome::Pass);
}

#[test]
fn mismatched_sha_fails_naming_both() {
    let observed = RunnerProvenanceResult::Observed {
        sha: "stale99".to_string(),
    };
    match observed.evaluate("fresh00") {
        CheckOutcome::Fail { expected, actual } => {
            assert!(expected.contains("fresh00"), "expected names the basis");
            assert!(actual.contains("stale99"), "actual names the runner SHA");
        }
        other => panic!("expected Fail, got {other:?}"),
    }
}

#[test]
fn unreadable_fails() {
    let observed = RunnerProvenanceResult::Unreadable {
        detail: "exec failed".to_string(),
    };
    assert!(matches!(
        observed.evaluate("anything"),
        CheckOutcome::Fail { .. }
    ));
}
