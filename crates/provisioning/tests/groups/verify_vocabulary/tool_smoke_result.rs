//! `ToolSmokeResult::classify` — the pure I2 rule (the glibc smoke-fence verdict).
//! No podman, no I/O. See specs/concepts/provisioning.md ## ToolSmokeResult.

use provisioning::{CheckOutcome, ToolSmokeResult};

#[test]
fn linked_passes() {
    assert_eq!(ToolSmokeResult::Linked.classify(), CheckOutcome::Pass);
}

#[test]
fn failed_to_run_fails() {
    let observed = ToolSmokeResult::Failed {
        detail: "error while loading shared libraries".to_string(),
    };
    assert!(matches!(observed.classify(), CheckOutcome::Fail { .. }));
}

#[test]
fn unreachable_image_fails() {
    let observed = ToolSmokeResult::Unreachable {
        detail: "no such image".to_string(),
    };
    assert!(matches!(observed.classify(), CheckOutcome::Fail { .. }));
}
