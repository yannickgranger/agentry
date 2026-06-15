//! The M1 runner: `run_m1` probes meili `/health` via a `MeiliProbe` and labels
//! the verdict `M1`. Exercised here with a fixed (fake) probe, no HTTP server.
//! See specs/concepts/provisioning.md ## MeiliProbe.

use async_trait::async_trait;
use provisioning::{run_m1, CheckOutcome, MeiliHealth, MeiliProbe};

struct FixedHealth(MeiliHealth);

#[async_trait]
impl MeiliProbe for FixedHealth {
    async fn health(&self, _url: &str) -> MeiliHealth {
        self.0.clone()
    }
}

#[tokio::test]
async fn available_yields_m1_pass() {
    let probe = FixedHealth(MeiliHealth::Available);
    let check = run_m1(&probe, "http://ignored").await;
    assert_eq!(check.id, "M1");
    assert_eq!(check.outcome, CheckOutcome::Pass);
}

#[tokio::test]
async fn unreachable_yields_m1_fail() {
    let probe = FixedHealth(MeiliHealth::Unreachable {
        detail: "connection refused".to_string(),
    });
    let check = run_m1(&probe, "http://ignored").await;
    assert_eq!(check.id, "M1");
    assert!(matches!(check.outcome, CheckOutcome::Fail { .. }));
}
