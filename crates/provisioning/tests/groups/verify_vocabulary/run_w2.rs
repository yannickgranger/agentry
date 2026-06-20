//! The W2 runner: `run_w2` executes a member's declared `ContainerProbe` via a
//! `ReadinessProbe`, classifies the observation, and labels the verdict `W2`.
//! Exercised here with a fixed (fake) probe, no live container.
//! See specs/concepts/provisioning.md ## ReadinessProbe.

use async_trait::async_trait;
use provisioning::{run_w2, CheckOutcome, ReadinessProbe, ReadinessResult};
use provisioning_model::ContainerProbe;

struct FixedReadiness(ReadinessResult);

#[async_trait]
impl ReadinessProbe for FixedReadiness {
    async fn check(&self, _target: &str, _declared: &ContainerProbe) -> ReadinessResult {
        self.0.clone()
    }
}

fn mcp_probe() -> ContainerProbe {
    ContainerProbe::Http {
        path: "/mcp".to_string(),
        timeout_secs: 5,
        retries: 3,
    }
}

#[tokio::test]
async fn ready_yields_w2_pass() {
    let probe = FixedReadiness(ReadinessResult::Ready);
    let check = run_w2(&probe, "ra-query-sidecar:9100", &mcp_probe()).await;
    assert_eq!(check.id, "W2");
    assert_eq!(check.outcome, CheckOutcome::Pass);
}

#[tokio::test]
async fn unready_yields_w2_fail_the_2004_case() {
    let probe = FixedReadiness(ReadinessResult::Unready {
        detail: "mcp endpoint returned 503".to_string(),
    });
    let check = run_w2(&probe, "ra-query-sidecar:9100", &mcp_probe()).await;
    assert_eq!(check.id, "W2");
    assert!(matches!(check.outcome, CheckOutcome::Fail { .. }));
}
