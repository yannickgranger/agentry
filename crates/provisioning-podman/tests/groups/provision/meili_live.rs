//! `PodmanProvisioner::ensure_meili` against real podman (Gate-4 reality).
//! `#[ignore]` + env-gated on `AGENTRY_TEST_PROVISION_IMAGE` (env-injected, never
//! hardcoded): the real `getmeili/meilisearch` image is not locally available
//! offline, so the test exercises the converge *mechanism* with an operator-provided
//! local image. It chains the two reconciles (network then meili) and cleans up the
//! throwaway network + container.
//!
//! Run with, e.g.:
//! `AGENTRY_TEST_PROVISION_IMAGE=docker.io/library/alpine:3.21 \
//!   cargo test -p provisioning-podman --test provision -- --ignored`

use provisioning::{ConvergeOutcome, Provisioner};
use provisioning_model::{ImageRef, MeiliManifest, NetworkSpec};
use provisioning_podman::PodmanProvisioner;
use tokio::process::Command;

#[tokio::test]
#[ignore = "requires podman + a local image (AGENTRY_TEST_PROVISION_IMAGE)"]
async fn ensure_meili_creates_then_is_idempotent() {
    let Some(image) = std::env::var("AGENTRY_TEST_PROVISION_IMAGE").ok() else {
        return;
    };
    let net = NetworkSpec {
        name: "agentry-provision-test-net".to_string(),
    };
    let meili = MeiliManifest {
        name: "agentry-provision-test-meili".to_string(),
        image: ImageRef::from(image),
        host_port: 17777,
        container_port: 7700,
    };
    // Pre-clean in case a prior aborted run left them behind.
    let _ = Command::new("podman")
        .args(["rm", "-f", &meili.name])
        .status()
        .await;
    let _ = Command::new("podman")
        .args(["network", "rm", "-f", &net.name])
        .status()
        .await;

    // The network is the prior reconcile — it must exist before the container.
    assert_eq!(
        PodmanProvisioner.ensure_network(&net).await,
        ConvergeOutcome::Created
    );

    // First converge: the container is absent → Created.
    assert_eq!(
        PodmanProvisioner.ensure_meili(&meili, &net.name).await,
        ConvergeOutcome::Created,
        "first ensure_meili should create the absent container"
    );
    // Second converge: present → restarted (idempotent), AlreadyConverged.
    assert_eq!(
        PodmanProvisioner.ensure_meili(&meili, &net.name).await,
        ConvergeOutcome::AlreadyConverged,
        "re-running ensure_meili on a present container is idempotent"
    );

    // Cleanup.
    let _ = Command::new("podman")
        .args(["rm", "-f", &meili.name])
        .status()
        .await;
    let _ = Command::new("podman")
        .args(["network", "rm", "-f", &net.name])
        .status()
        .await;
}
