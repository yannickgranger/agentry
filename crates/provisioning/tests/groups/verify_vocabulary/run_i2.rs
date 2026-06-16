//! The I2 runner: `run_i2` smoke-tests a tool inside an image via an `ImageProbe`,
//! classifies the observation, and labels the verdict `I2`. Exercised here with a
//! fixed (fake) probe, no podman.
//! See specs/concepts/provisioning.md ## ImageProbe.

use async_trait::async_trait;
use provisioning::{run_i2, CheckOutcome, ImageDigestResult, ImageProbe, ToolSmokeResult};

struct FixedSmoke(ToolSmokeResult);

#[async_trait]
impl ImageProbe for FixedSmoke {
    // Not exercised by the I2 runner tests.
    async fn digest(&self, _image: &str) -> ImageDigestResult {
        ImageDigestResult::Absent
    }
    async fn smoke(&self, _image: &str, _tool: &str) -> ToolSmokeResult {
        self.0.clone()
    }
}

#[tokio::test]
async fn linked_tool_yields_i2_pass() {
    let probe = FixedSmoke(ToolSmokeResult::Linked);
    let check = run_i2(&probe, "agentry-agent", "git").await;
    assert_eq!(check.id, "I2");
    assert_eq!(check.outcome, CheckOutcome::Pass);
}

#[tokio::test]
async fn failed_tool_yields_i2_fail() {
    let probe = FixedSmoke(ToolSmokeResult::Failed {
        detail: "cannot link".to_string(),
    });
    let check = run_i2(&probe, "agentry-agent", "git").await;
    assert_eq!(check.id, "I2");
    assert!(matches!(check.outcome, CheckOutcome::Fail { .. }));
}
