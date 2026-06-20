//! The W1 runner: `run_w1` observes a workspace volume via a `VolumeProbe`,
//! compares against the declared sha, and labels the verdict `W1`. Exercised
//! here with a fixed (fake) probe, no filesystem.
//! See specs/concepts/provisioning.md ## VolumeProbe.

use async_trait::async_trait;
use provisioning::{run_w1, CheckOutcome, VolumePopulationResult, VolumeProbe};

struct FixedVolume(VolumePopulationResult);

#[async_trait]
impl VolumeProbe for FixedVolume {
    async fn population(&self, _location: &str) -> VolumePopulationResult {
        self.0.clone()
    }
}

#[tokio::test]
async fn populated_at_declared_sha_yields_w1_pass() {
    let probe = FixedVolume(VolumePopulationResult::Populated {
        sha: "abc123".to_string(),
    });
    let check = run_w1(&probe, "/workspace", "abc123").await;
    assert_eq!(check.id, "W1");
    assert_eq!(check.outcome, CheckOutcome::Pass);
}

#[tokio::test]
async fn unpopulated_yields_w1_fail_the_boot_blocker() {
    let probe = FixedVolume(VolumePopulationResult::Unpopulated);
    let check = run_w1(&probe, "/workspace", "abc123").await;
    assert_eq!(check.id, "W1");
    assert!(matches!(check.outcome, CheckOutcome::Fail { .. }));
}
