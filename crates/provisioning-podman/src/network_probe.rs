//! The podman network surface — isolated here so the `"podman"` process literal
//! lives in one named, documented file. It carries both the N1 inter-container DNS
//! probe (verify) and the network reconcile (`network_create`, the converge side the
//! `PodmanProvisioner` composes). The `arch-ban-podman-outside-spawner` fence exempts
//! this file as the provisioning context's podman-surface owner
//! (RFC-provisioning-bounded-context.md §3.2 / §7), mirroring how `spawner.rs` owns
//! the podman surface for the daemon. The rest of `provisioning-podman` carries no
//! podman process literal except the sibling `image_probe.rs` / `baker.rs`.

use std::process::Output;
use tokio::process::Command;

/// Whether the podman `network` exists (`podman network exists` → exit 0).
pub(crate) async fn network_exists(network: &str) -> std::io::Result<bool> {
    let status = Command::new("podman")
        .args(["network", "exists", network])
        .status()
        .await?;
    Ok(status.success())
}

/// Create the podman `network` (`podman network create <network>`), returning the
/// raw process output for the `Provisioner` adapter to map to a `ConvergeOutcome`.
/// Called only after `network_exists` reports it absent (the idempotency check), so
/// a non-zero exit here is a genuine create failure.
pub(crate) async fn network_create(network: &str) -> std::io::Result<Output> {
    Command::new("podman")
        .args(["network", "create", network])
        .output()
        .await
}

/// Run `getent hosts <target>` from an ephemeral container of `image` attached to
/// `network`, returning the raw process output for the engine rule to classify.
pub(crate) async fn run_getent(
    image: &str,
    network: &str,
    target: &str,
) -> std::io::Result<Output> {
    Command::new("podman")
        .args([
            "run",
            "--rm",
            "--network",
            network,
            image,
            "getent",
            "hosts",
            target,
        ])
        .output()
        .await
}
