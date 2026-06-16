//! The U1 runner: `run_u1` reads a runner's `--version` provenance via a
//! `RunnerProbe`, evaluates it against the basis, and labels the verdict `U1`.
//! Exercised here with a fixed (fake) probe, no real exec.
//! See specs/concepts/provisioning.md ## RunnerProbe.

use async_trait::async_trait;
use provisioning::{run_u1, CheckOutcome, RunnerProbe, RunnerProvenanceResult};

struct FixedProvenance(RunnerProvenanceResult);

#[async_trait]
impl RunnerProbe for FixedProvenance {
    async fn provenance(&self, _runner: &str) -> RunnerProvenanceResult {
        self.0.clone()
    }
}

#[tokio::test]
async fn matching_sha_yields_u1_pass() {
    let probe = FixedProvenance(RunnerProvenanceResult::Observed {
        sha: "deadbeef".to_string(),
    });
    let check = run_u1(&probe, "/ignored/coder-runner", "deadbeef").await;
    assert_eq!(check.id, "U1");
    assert_eq!(check.outcome, CheckOutcome::Pass);
}

#[tokio::test]
async fn stale_sha_yields_u1_fail() {
    let probe = FixedProvenance(RunnerProvenanceResult::Observed {
        sha: "oldsha".to_string(),
    });
    let check = run_u1(&probe, "/ignored/coder-runner", "newsha").await;
    assert_eq!(check.id, "U1");
    assert!(matches!(check.outcome, CheckOutcome::Fail { .. }));
}
