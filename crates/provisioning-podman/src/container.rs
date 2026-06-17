//! The podman service-container surface — the substrate's long-lived service
//! containers (Meilisearch now; the redis trio as those reconciles land), isolated
//! here so the `"podman"` process literal lives in one named file. Distinct from the
//! daemon's agent-container lifecycle (`spawner.rs`, brief-labelled + reaped): these
//! are substrate services, reconciled at bootstrap / redeploy by the
//! `PodmanProvisioner`. The `arch-ban-podman-outside-spawner` fence exempts this file
//! as part of the provisioning context's podman surface.

use std::process::Output;
use tokio::process::Command;

/// Whether a container named `name` exists (`podman container exists` → exit 0),
/// running or stopped.
pub(crate) async fn container_exists(name: &str) -> std::io::Result<bool> {
    let status = Command::new("podman")
        .args(["container", "exists", name])
        .status()
        .await?;
    Ok(status.success())
}

/// Start the container named `name` (`podman start`) — idempotent on a running
/// container, and the #1417 guard that revives one that `Exited` (e.g. on reboot).
pub(crate) async fn container_start(name: &str) -> std::io::Result<Output> {
    Command::new("podman").args(["start", name]).output().await
}

/// Run a detached substrate service container: `podman run -d --name <name>
/// --network <network> [-p 127.0.0.1:<host_port>:<container_port>]
/// [-v <mount>…] <image> [command…]`. The host-port publish is omitted when
/// `host_port` is `None` (the DNS-only sccache instance); the localhost bind
/// otherwise matches the substrate convention (justfile `meilisearch-up` /
/// `dev-redis-up`); each `mounts` entry is a podman `-v` value
/// (`host:container[:opts]`) — the state redis's read-only 0600 `redis.conf` mount
/// (RFC §6.1), empty for the no-mount services; `command` overrides the image
/// entrypoint (the `redis-server …` flags for redis, empty for Meili). Returns the
/// raw output for the adapter to map to a `ConvergeOutcome`.
pub(crate) async fn run_detached(
    name: &str,
    image: &str,
    network: &str,
    host_port: Option<u16>,
    container_port: u16,
    command: &[String],
    mounts: &[String],
) -> std::io::Result<Output> {
    let mut cmd = Command::new("podman");
    cmd.args(["run", "-d", "--name", name, "--network", network]);
    if let Some(host) = host_port {
        cmd.args(["-p", &format!("127.0.0.1:{host}:{container_port}")]);
    }
    for mount in mounts {
        cmd.args(["-v", mount]);
    }
    cmd.arg(image);
    cmd.args(command);
    cmd.output().await
}
