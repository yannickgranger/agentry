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
use provisioning_model::{ImageRef, MeiliManifest, NetworkSpec, RedisInstance, RedisPolicy};

use crate::container::{container_exists, container_start, run_detached};
use crate::network_probe::{network_create, network_exists};

/// The local-podman implementation of [`Provisioner`]: reconciles substrate
/// resources via podman, idempotently. `ensure_network` checks `podman network
/// exists` / `create`; `ensure_meili` / `ensure_redis` check `podman container
/// exists`, restart a present container (the #1417 guard) or run a detached one (the
/// redis one with its policy-derived `redis-server` flags). Stateless — converge is
/// not a hot path. See `specs/concepts/provisioning.md ## PodmanProvisioner`.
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
                    Some(meili.host_port),
                    meili.container_port,
                    &[],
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

    async fn ensure_redis(
        &self,
        instance: &RedisInstance,
        image: &ImageRef,
        network: &str,
        password: Option<&str>,
    ) -> ConvergeOutcome {
        if instance.policy.requires_auth && password.is_none() {
            return ConvergeOutcome::Failed {
                detail: format!(
                    "redis {} requires auth but no password was provided",
                    instance.name
                ),
            };
        }
        match container_exists(&instance.name).await {
            // Present — restart it (idempotent; revives an `Exited` one, #1417).
            Ok(true) => interpret(
                container_start(&instance.name).await,
                ConvergeOutcome::AlreadyConverged,
                &format!("podman start {}", instance.name),
            ),
            Ok(false) => interpret(
                run_detached(
                    &instance.name,
                    image.name(),
                    network,
                    instance.host_port,
                    instance.container_port,
                    &redis_args(&instance.policy, password),
                )
                .await,
                ConvergeOutcome::Created,
                &format!("podman run {}", instance.name),
            ),
            Err(err) => ConvergeOutcome::Failed {
                detail: format!("exec podman container exists {}: {err}", instance.name),
            },
        }
    }
}

/// Derive the `redis-server` command + flags a redis instance is run with, from its
/// `policy` (and the injected `password` when the policy requires auth): the durable
/// instance's `--appendonly yes`, the cache's `--maxmemory … --maxmemory-policy …`,
/// the `--requirepass …` for the state instance — the typed form of the justfile's
/// `redis-server …` invocations (`dev-redis-up` / the sccache + test recipes). Pure
/// — no I/O. A `requires_auth` policy with no `password` simply omits the flag (the
/// adapter rejects that combination before reaching here).
#[must_use]
pub fn redis_args(policy: &RedisPolicy, password: Option<&str>) -> Vec<String> {
    let mut args = vec!["redis-server".to_string()];
    if policy.requires_auth {
        if let Some(pw) = password {
            args.push("--requirepass".to_string());
            args.push(pw.to_string());
        }
    }
    args.push("--appendonly".to_string());
    args.push(if policy.appendonly { "yes" } else { "no" }.to_string());
    if let Some(max) = &policy.maxmemory {
        args.push("--maxmemory".to_string());
        args.push(max.clone());
    }
    if let Some(eviction) = &policy.maxmemory_policy {
        args.push("--maxmemory-policy".to_string());
        args.push(eviction.clone());
    }
    args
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
