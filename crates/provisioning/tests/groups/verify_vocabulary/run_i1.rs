//! The I1 runner: `run_i1` reads an image's content digest via an `ImageProbe`,
//! evaluates it against the pinned digest, and labels the verdict `I1`. Exercised
//! here with a fixed (fake) probe, no podman.
//! See specs/concepts/provisioning.md ## ImageProbe.

use async_trait::async_trait;
use provisioning::{run_i1, CheckOutcome, ImageDigestResult, ImageProbe, ToolSmokeResult};

struct FixedDigest(ImageDigestResult);

#[async_trait]
impl ImageProbe for FixedDigest {
    async fn digest(&self, _image: &str) -> ImageDigestResult {
        self.0.clone()
    }
    // Not exercised by the I1 runner tests.
    async fn smoke(&self, _image: &str, _tool: &str) -> ToolSmokeResult {
        ToolSmokeResult::Linked
    }
}

#[tokio::test]
async fn matching_digest_yields_i1_pass() {
    let probe = FixedDigest(ImageDigestResult::Present {
        digest: "sha256:pinned".to_string(),
    });
    let check = run_i1(&probe, "agentry-agent", "sha256:pinned").await;
    assert_eq!(check.id, "I1");
    assert_eq!(check.outcome, CheckOutcome::Pass);
}

#[tokio::test]
async fn absent_image_yields_i1_fail() {
    let probe = FixedDigest(ImageDigestResult::Absent);
    let check = run_i1(&probe, "agentry-agent", "sha256:pinned").await;
    assert_eq!(check.id, "I1");
    assert!(matches!(check.outcome, CheckOutcome::Fail { .. }));
}
