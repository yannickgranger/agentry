//! `ImageDigestResult::evaluate` — the pure I1 rule: compare an observed image
//! digest against the manifest's pinned digest. No podman, no I/O.
//! See specs/concepts/provisioning.md ## ImageDigestResult.

use provisioning::{CheckOutcome, ImageDigestResult};

#[test]
fn matching_digest_passes() {
    let observed = ImageDigestResult::Present {
        digest: "sha256:abc".to_string(),
    };
    assert_eq!(observed.evaluate("sha256:abc"), CheckOutcome::Pass);
}

#[test]
fn differing_digest_fails_naming_both() {
    let observed = ImageDigestResult::Present {
        digest: "sha256:actual".to_string(),
    };
    match observed.evaluate("sha256:pinned") {
        CheckOutcome::Fail { expected, actual } => {
            assert!(expected.contains("sha256:pinned"));
            assert!(actual.contains("sha256:actual"));
        }
        other => panic!("expected Fail, got {other:?}"),
    }
}

#[test]
fn absent_image_fails() {
    assert!(matches!(
        ImageDigestResult::Absent.evaluate("sha256:pinned"),
        CheckOutcome::Fail { .. }
    ));
}

#[test]
fn unreadable_fails() {
    let observed = ImageDigestResult::Unreadable {
        detail: "inspect failed".to_string(),
    };
    assert!(matches!(
        observed.evaluate("sha256:pinned"),
        CheckOutcome::Fail { .. }
    ));
}
