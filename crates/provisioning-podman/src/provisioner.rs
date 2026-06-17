//! The local-podman implementation of the engine's [`Provisioner`] port — the
//! `provisioning up` side (RFC §6 step 6). It reconciles the durable substrate
//! toward the declared `SubstrateSpec`, one resource at a time. The podman process
//! literals it needs are owned by the sibling podman-surface files
//! (`network_probe.rs` for the network ops, `container.rs` for service containers),
//! so this adapter composes them and carries no `"podman"` literal itself. See
//! `specs/concepts/provisioning.md ## PodmanProvisioner`.

use std::process::Output;

use async_trait::async_trait;
use provisioning::{ConvergeOutcome, Provisioner};
use provisioning_model::{MeiliManifest, NetworkSpec};

use crate::container::{container_exists, container_start, run_detached};
use crate::network_probe::{network_create, network_exists};

/// The local-podman implementation of [`Provisioner`]: reconciles substrate
/// resources via podman, idempotently. `ensure_network` checks `podman network
/// exists` / `create`; `ensure_meili` checks `podman container exists`, restarts a
/// present container (the #1417 guard) or runs a detached one. Stateless — converge
/// is not a hot path. See `specs/concepts/provisioning.md ## PodmanProvisioner`.
#[derive(Clone, Copy, Debug, Default)]
pub struct PodmanProvisioner;

#[async_trait]
impl Provisioner for PodmanProvisioner {
    async fn ensure_network(&self, network: &NetworkSpec) -> ConvergeOutcome {
        match network_exists(&network.name).await {
            Ok(true) => ConvergeOutcome::AlreadyConverged,
            Ok(false) => interpret(
                network_create(&network.name).await,
                ConvergeOutcome::Created,
                &format!("podman network create {}", network.name),
            ),
            Err(err) => ConvergeOutcome::Failed {
                detail: format!("exec podman network exists {}: {err}", network.name),
            },
        }
    }

    async fn ensure_meili(&self, meili: &MeiliManifest, network: &str) -> ConvergeOutcome {
        match container_exists(&meili.name).await {
            // Present — restart it (idempotent on a running container; revives an
            // `Exited` one, the #1417 guard) and report it already converged.
            Ok(true) => interpret(
                container_start(&meili.name).await,
                ConvergeOutcome::AlreadyConverged,
                &format!("podman start {}", meili.name),
            ),
            Ok(false) => interpret(
                run_detached(
                    &meili.name,
                    meili.image.name(),
                    network,
                    meili.host_port,
                    meili.container_port,
                )
                .await,
                ConvergeOutcome::Created,
                &format!("podman run {}", meili.name),
            ),
            Err(err) => ConvergeOutcome::Failed {
                detail: format!("exec podman container exists {}: {err}", meili.name),
            },
        }
    }
}

/// Map a podman command's result to a `ConvergeOutcome`: a zero exit is `on_success`
/// (the per-call success state — `Created` or `AlreadyConverged`); a non-zero exit or
/// an exec error is `Failed`, with `ctx` (the command) and the cause in `detail`.
fn interpret(
    result: std::io::Result<Output>,
    on_success: ConvergeOutcome,
    ctx: &str,
) -> ConvergeOutcome {
    match result {
        Ok(output) if output.status.success() => on_success,
        Ok(output) => ConvergeOutcome::Failed {
            detail: format!(
                "{ctx} failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ),
        },
        Err(err) => ConvergeOutcome::Failed {
            detail: format!("exec {ctx}: {err}"),
        },
    }
}
