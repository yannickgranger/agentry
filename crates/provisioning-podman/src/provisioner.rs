//! The local-podman implementation of the engine's [`Provisioner`] port — the
//! `provisioning up` side (RFC §6 step 6). It reconciles the durable substrate
//! toward the declared `SubstrateSpec`, one resource at a time. The podman
//! process literals it needs are owned by the sibling podman-surface files
//! (`network_probe.rs` for the network ops), so this adapter composes them and
//! carries no `"podman"` literal itself. See
//! `specs/concepts/provisioning.md ## PodmanProvisioner`.

use async_trait::async_trait;
use provisioning::{ConvergeOutcome, Provisioner};
use provisioning_model::NetworkSpec;

use crate::network_probe::{network_create, network_exists};

/// The local-podman implementation of [`Provisioner`]: reconciles substrate
/// resources via podman. `ensure_network` checks `podman network exists` and, when
/// absent, runs `podman network create` — idempotent, so a network that already
/// exists is `AlreadyConverged`. Stateless — converge is not a hot path. See
/// `specs/concepts/provisioning.md ## PodmanProvisioner`.
#[derive(Clone, Copy, Debug, Default)]
pub struct PodmanProvisioner;

#[async_trait]
impl Provisioner for PodmanProvisioner {
    async fn ensure_network(&self, network: &NetworkSpec) -> ConvergeOutcome {
        match network_exists(&network.name).await {
            Ok(true) => return ConvergeOutcome::AlreadyConverged,
            Ok(false) => {}
            Err(err) => {
                return ConvergeOutcome::Failed {
                    detail: format!("exec podman network exists {}: {err}", network.name),
                };
            }
        }
        match network_create(&network.name).await {
            Ok(output) if output.status.success() => ConvergeOutcome::Created,
            Ok(output) => ConvergeOutcome::Failed {
                detail: format!(
                    "podman network create {} failed: {}",
                    network.name,
                    String::from_utf8_lossy(&output.stderr).trim()
                ),
            },
            Err(err) => ConvergeOutcome::Failed {
                detail: format!("exec podman network create {}: {err}", network.name),
            },
        }
    }
}
