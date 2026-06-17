//! The local-podman implementation of the engine's [`Provisioner`] port — the
//! `provisioning up` side (RFC §6 step 6). It reconciles the durable substrate
//! toward the declared `SubstrateSpec`, one resource at a time. The podman process
//! literals it needs are owned by the sibling podman-surface files
//! (`network_probe.rs` for the network ops, `container.rs` for service containers),
//! so this adapter composes them and carries no `"podman"` literal itself. See
//! `specs/concepts/provisioning.md ## PodmanProvisioner`.

use std::process::Output;

use async_trait::async_trait;
use provisioning::{ConvergeOutcome, Provisioner, RedactedPassword};
use provisioning_model::{ImageRef, MeiliManifest, NetworkSpec, RedisInstance, RedisPolicy};

use crate::container::{container_exists, container_start, run_detached};
use crate::network_probe::{network_create, network_exists};
use crate::redis_conf::{redis_conf_path, write_redis_conf, REDIS_CONF_CONTAINER_PATH};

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
        password: Option<&RedactedPassword>,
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
            Ok(false) => match redis_run_inputs(instance, password) {
                Ok((command, mounts)) => interpret(
                    run_detached(
                        &instance.name,
                        image.name(),
                        network,
                        instance.host_port,
                        instance.container_port,
                        &command,
                        &mounts,
                    )
                    .await,
                    ConvergeOutcome::Created,
                    &format!("podman run {}", instance.name),
                ),
                Err(detail) => ConvergeOutcome::Failed { detail },
            },
            Err(err) => ConvergeOutcome::Failed {
                detail: format!("exec podman container exists {}: {err}", instance.name),
            },
        }
    }
}

/// Build the `redis-server` command and the podman mounts for a redis create. An
/// `requires_auth` instance gets its secret written to a 0600 host `redis.conf`
/// mounted read-only at [`REDIS_CONF_CONTAINER_PATH`] (the secret NEVER on argv —
/// RFC §6.1); the command runs `redis-server <conf> …`. A no-auth instance gets no
/// conf and no mount and ignores `password` (the same password is threaded to every
/// instance, so only `requires_auth` consumes it). A conf-write failure is the
/// reconcile's `Failed` detail.
fn redis_run_inputs(
    instance: &RedisInstance,
    password: Option<&RedactedPassword>,
) -> Result<(Vec<String>, Vec<String>), String> {
    if instance.policy.requires_auth {
        let pw = password.ok_or_else(|| {
            format!(
                "redis {} requires auth but no password was provided",
                instance.name
            )
        })?;
        let conf = redis_conf_path(&instance.name);
        write_redis_conf(&conf, pw.expose())
            .map_err(|err| format!("write redis.conf for {}: {err}", instance.name))?;
        Ok((
            redis_args(&instance.policy, Some(REDIS_CONF_CONTAINER_PATH)),
            vec![format!("{}:{REDIS_CONF_CONTAINER_PATH}:ro", conf.display())],
        ))
    } else {
        Ok((redis_args(&instance.policy, None), Vec::new()))
    }
}

/// Derive the `redis-server` command + NON-SECRET flags a redis instance is run
/// with, from its `policy`: the durable instance's `--appendonly yes`, the cache's
/// `--maxmemory … --maxmemory-policy …` — the typed form of the justfile's
/// `redis-server …` invocations (`dev-redis-up` / the sccache + test recipes). Pure
/// — no I/O, and NO secret: the auth secret is never on argv (RFC §6.1). When
/// `conf_path` is `Some` (an `requires_auth` instance), the command runs
/// `redis-server <conf_path> …` so the mounted 0600 `redis.conf` supplies
/// `requirepass`; when `None`, plain `redis-server …`.
#[must_use]
pub fn redis_args(policy: &RedisPolicy, conf_path: Option<&str>) -> Vec<String> {
    let mut args = vec!["redis-server".to_string()];
    if let Some(conf) = conf_path {
        args.push(conf.to_string());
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
