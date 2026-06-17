//! The D1 post-boot runner: `run_d1_marker` reads the daemon marker via a
//! `MarkerProbe`, evaluates the embedded SHA against the basis, and labels the
//! verdict `D1`. Exercised here with a fixed (fake) probe, no real redis.
//! See specs/concepts/provisioning.md ## MarkerProbe.

use async_trait::async_trait;
use provisioning::{run_d1_marker, CheckOutcome, MarkerProbe, MarkerProbeResult};

struct FixedMarker(MarkerProbeResult);

#[async_trait]
impl MarkerProbe for FixedMarker {
    async fn marker(&self, _endpoint: &str) -> MarkerProbeResult {
        self.0.clone()
    }
}

#[tokio::test]
async fn marker_at_basis_yields_d1_pass() {
    let probe = FixedMarker(MarkerProbeResult::Observed {
        sha: "deadbeef".to_string(),
    });
    let check = run_d1_marker(&probe, "redis://ignored", "deadbeef").await;
    assert_eq!(check.id, "D1");
    assert_eq!(check.outcome, CheckOutcome::Pass);
}

#[tokio::test]
async fn stale_marker_yields_d1_fail() {
    let probe = FixedMarker(MarkerProbeResult::Observed {
        sha: "oldsha".to_string(),
    });
    let check = run_d1_marker(&probe, "redis://ignored", "newsha").await;
    assert_eq!(check.id, "D1");
    assert!(matches!(check.outcome, CheckOutcome::Fail { .. }));
}

#[tokio::test]
async fn absent_marker_yields_d1_fail() {
    let probe = FixedMarker(MarkerProbeResult::Absent);
    let check = run_d1_marker(&probe, "redis://ignored", "anysha").await;
    assert_eq!(check.id, "D1");
    assert!(matches!(check.outcome, CheckOutcome::Fail { .. }));
}
