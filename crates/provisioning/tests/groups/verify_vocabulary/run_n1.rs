//! The N1 runner: `run_n1` resolves a container name via a `NetworkProbe` and
//! labels the verdict `N1`. Exercised here with a fixed (fake) probe, no podman.
//! See specs/concepts/provisioning.md ## NetworkProbe.

use async_trait::async_trait;
use provisioning::{run_n1, CheckOutcome, DnsResolution, NetworkProbe};

struct FixedDns(DnsResolution);

#[async_trait]
impl NetworkProbe for FixedDns {
    async fn resolve(&self, _network: &str, _target: &str) -> DnsResolution {
        self.0.clone()
    }
}

#[tokio::test]
async fn resolved_yields_n1_pass() {
    let probe = FixedDns(DnsResolution::Resolved {
        address: "10.89.13.4".to_string(),
    });
    let check = run_n1(&probe, "agentry-net", "agentry-test-redis").await;
    assert_eq!(check.id, "N1");
    assert_eq!(check.outcome, CheckOutcome::Pass);
}

#[tokio::test]
async fn network_missing_yields_n1_fail() {
    let probe = FixedDns(DnsResolution::NetworkMissing {
        detail: "network not found".to_string(),
    });
    let check = run_n1(&probe, "no-such-net", "anything").await;
    assert_eq!(check.id, "N1");
    assert!(matches!(check.outcome, CheckOutcome::Fail { .. }));
}
