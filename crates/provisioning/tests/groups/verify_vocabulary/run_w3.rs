//! The W3 runner: `run_w3` resolves a member's name on the unit network via a
//! `NetworkProbe` (reused) and labels the verdict `W3`. Exercised here with a
//! fixed (fake) probe, no podman.
//! See specs/concepts/provisioning.md ## NetworkProbe.

use async_trait::async_trait;
use provisioning::{run_w3, CheckOutcome, DnsResolution, NetworkProbe};

struct FixedDns(DnsResolution);

#[async_trait]
impl NetworkProbe for FixedDns {
    async fn resolve(&self, _network: &str, _target: &str) -> DnsResolution {
        self.0.clone()
    }
}

#[tokio::test]
async fn member_resolves_yields_w3_pass() {
    let probe = FixedDns(DnsResolution::Resolved {
        address: "10.89.13.7".to_string(),
    });
    let check = run_w3(&probe, "agentry-net", "ra-query-sidecar").await;
    assert_eq!(check.id, "W3");
    assert_eq!(check.outcome, CheckOutcome::Pass);
}

#[tokio::test]
async fn member_unresolved_yields_w3_fail() {
    let probe = FixedDns(DnsResolution::Unresolved {
        detail: "name not found on network".to_string(),
    });
    let check = run_w3(&probe, "agentry-net", "ra-query-sidecar").await;
    assert_eq!(check.id, "W3");
    assert!(matches!(check.outcome, CheckOutcome::Fail { .. }));
}
