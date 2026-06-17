//! `PodmanProvisioner::ensure_network` against real podman (Gate-4 reality).
//! `#[ignore]` so the workspace `cargo test` compiles it but never runs it without
//! podman. It creates and removes a uniquely-named test network (NOT the real
//! `agentry-net`), proving the create path and the idempotent re-run. Needs only
//! podman, no external image / network.
//!
//! Run with: `cargo test -p provisioning-podman --test provision -- --ignored`

use provisioning::{ConvergeOutcome, Provisioner};
use provisioning_model::NetworkSpec;
use provisioning_podman::PodmanProvisioner;
use tokio::process::Command;

#[tokio::test]
#[ignore = "requires podman; creates + removes a test network"]
async fn ensure_network_creates_then_is_idempotent() {
    let net = NetworkSpec {
        name: "agentry-up-net-test".to_string(),
    };
    // Pre-clean in case a prior aborted run left it behind.
    let _ = Command::new("podman")
        .args(["network", "rm", "-f", &net.name])
        .status()
        .await;

    // First converge: the network is absent → Created.
    assert_eq!(
        PodmanProvisioner.ensure_network(&net).await,
        ConvergeOutcome::Created,
        "first ensure_network should create the absent network"
    );

    // Second converge: it now exists → AlreadyConverged (idempotent).
    assert_eq!(
        PodmanProvisioner.ensure_network(&net).await,
        ConvergeOutcome::AlreadyConverged,
        "re-running ensure_network on a present network is idempotent"
    );

    // Cleanup.
    let _ = Command::new("podman")
        .args(["network", "rm", "-f", &net.name])
        .status()
        .await;
}
