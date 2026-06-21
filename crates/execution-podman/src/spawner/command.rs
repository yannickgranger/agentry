//! `podman run` command assembly for [`super::PodmanSpawner::run_agent`] —
//! the [`build_run_command`] composition spine plus base args, entrypoint
//! delivery, and the container bootstrap script.
//!
//! Mechanically relocated from the spawner module root (#1949 S1-S3);
//! behaviourally identical to the bytes it replaced.

use super::env::{
    apply_brief_env, apply_dreaming_env, apply_passthrough_env, apply_redis_endpoint_override,
    apply_sccache_env, apply_tls_bypass_env, recon_pass_env_arg,
};
use super::mounts::{apply_role_mounts, apply_workspace_mount};
use orchestrator_infra::Result;
use orchestrator_types::{AgentRole, Brief, PackageManager};
use provisioning_model::ContainerSpec;
use std::path::Path;
use tokio::process::Command;

/// Assemble the `podman run` command for a role spawn by composing 9
/// file-private `apply_*` helpers in fixed order: base args, sccache env,
/// dreaming-cluster env, SSL-bypass env, passthru env, brief env, role
/// mounts, workspace mount, entrypoint / image / bootstrap. Returns the
/// fully-configured `Command` for the caller to pipe stdio on and spawn.
///
/// **Order is load-bearing.** `apply_tls_bypass_env` MUST precede
/// `apply_passthrough_env` so a role-declared override of `GIT_SSL_NO_VERIFY` /
/// `CARGO_NET_GIT_FETCH_WITH_CLI` can still win (per #506 Option B);
/// `apply_role_mounts` MUST precede `apply_workspace_mount` so the
/// `label=disable` security-opt (gated on either mount class being present)
/// is emitted before either mount-class loop.
///
/// Extracted from `PodmanSpawner::run_agent` (godobj sweep W16a of #968 §3
/// Phase 4), then carved into 9 `apply_*` helpers (W16b of the same EPIC
/// slice). Behaviourally identical to the inlined 215-line block it
/// replaced — the `apply_*` order above reproduces side-effects byte-for-byte.
///
/// Config-sourced spawn inputs resolved at the `RunAgentCtx` boundary and
/// bundled to keep [`build_run_command`] under the argument-count ceiling; the
/// spawn script merely applies them. Two are injected as env on every
/// container (`forge.tls_insecure`, `dreaming.cluster_window_seconds`); the
/// third is the workspace root the worktree-clones bind-mount is derived from.
pub(super) struct SpawnDefaults<'a> {
    /// `cfg.forge.tls_insecure` — inject the git/cargo TLS bypass when true.
    pub(super) forge_tls_insecure: bool,
    /// `cfg.dreaming.cluster_window_seconds`.
    pub(super) cluster_window_seconds: u64,
    /// `cfg.workspace.workspace_root`, threaded from the daemon composition
    /// root: the spawn script derives the bare-clone `.clones` bind-mount path
    /// from it instead of reading `orchestrator-runtime`'s process-global
    /// `workspace::root()` (RFC-provisioning §11 back-dep inversion).
    pub(super) workspace_root: &'a Path,
}

/// File-private on purpose — `pub` would mandate a `## BuildRunCommand` H2
/// in `specs/concepts/spawner.md`; the helper is an implementation detail of
/// `PodmanSpawner::run_agent` (already covered by `## PodmanSpawner`).
///
/// Returns `(command, mcp_config_guard)`. The guard is `Some` when the role
/// declares `mcp_servers`; the caller MUST hold it alive for the full
/// container lifetime — its `Drop` unlinks the per-spawn MCP config file.
/// `None` means `mcp_servers` is empty; behavior is byte-identical to the
/// pre-A1b path (no extra mount, no extra file).
pub(super) async fn build_run_command(
    container: &ContainerSpec,
    role: &AgentRole,
    brief: &Brief,
    agent_id: &str,
    workspace: Option<&orchestrator_types::BriefWorkspace>,
    spawn_defaults: &SpawnDefaults<'_>,
    recon_pass: bool,
) -> Result<(Command, Option<tempfile::NamedTempFile>)> {
    // The declared facts come off `container` — the primary member `render`
    // produced from the resolved role (image, the passthru env keys, the
    // workspace volume mount). The runtime realisation (sccache / dreaming / TLS
    // / redis-loopback-rewrite / brief env, role mounts, MCP config, the `/recon`
    // and bare-clone `.clones` binds, the entrypoint + prebaked-aware bootstrap)
    // is the podman backend's, layered on top — render declares it nothing
    // (render.rs "the declared/realised boundary"). The primary is realised from
    // the declared `Workload` exactly as the co-scheduled members are; it is not
    // a separate concept, only a different interaction (stdin bundle + event loop).
    // `name` is derived from `agent_id` (deterministic), so it is computed here
    // rather than passed — keeping the declared `container` addition under the
    // argument-count ceiling without an `#[allow]`. `run_agent` computes the same
    // value for its post-spawn bookkeeping.
    let name = super::container_name(agent_id);
    let mut cmd = Command::new("podman");
    apply_base_args(&mut cmd, &name, brief, role, agent_id);
    apply_sccache_env(&mut cmd, role);
    apply_dreaming_env(&mut cmd, spawn_defaults.cluster_window_seconds);
    apply_tls_bypass_env(&mut cmd, spawn_defaults.forge_tls_insecure, role);
    apply_passthrough_env(&mut cmd, container.env(), role);
    apply_redis_endpoint_override(&mut cmd, role);
    apply_brief_env(&mut cmd, brief);
    let mcp_guard = apply_role_mounts(&mut cmd, brief, role)?;
    apply_workspace_mount(
        &mut cmd,
        container,
        role,
        brief,
        workspace,
        spawn_defaults.workspace_root,
    )
    .await?;
    apply_entrypoint(&mut cmd, container, role, recon_pass);
    Ok((cmd, mcp_guard))
}

/// `podman run --rm -i --pull=missing --network=agentry-net --name <n>
/// --label agentry.brief=<id> --label agentry.role=<role> --label agentry.agent=<id>`.
/// Network is created out-of-band via `just agentry-net-up`; spawn fails
/// loudly if it doesn't exist.
fn apply_base_args(cmd: &mut Command, name: &str, brief: &Brief, role: &AgentRole, agent_id: &str) {
    cmd.arg("run")
        .arg("--rm")
        .arg("-i")
        // Stock public base images (alpine:3.21, debian:bookworm-slim) are
        // pulled once and cached. `missing` downloads only when absent;
        // subsequent spawns reuse the cached layer.
        .arg("--pull=missing")
        // Every agentry-spawned container joins the shared `agentry-net`
        // network so roles can reach the sccache-redis (and future
        // per-brief services) by container name. The network is created
        // out-of-band via `just agentry-net-up` — the spawn fails loudly
        // if it doesn't exist.
        .arg("--network=agentry-net")
        .arg("--name")
        .arg(name)
        .arg("--label")
        .arg(format!("agentry.brief={}", brief.id))
        .arg("--label")
        .arg(format!("agentry.role={}", role.name))
        .arg("--label")
        .arg(format!("agentry.agent={agent_id}"));
}

/// Deliver the inline entrypoint script via the `AGENTRY_SCRIPT` env var
/// and override the image command with a bootstrap that installs `binaries`
/// via the declared package manager and execs the script. Optional
/// `AGENTRY_EXITPOINT` env var carries the role's exitpoint script; the
/// bootstrap traps EXIT to run it after the main script returns.
///
/// On the recon pass of the coder two-pass lifecycle (`recon_pass`),
/// also inject `AGENTRY_RECON_PASS=1` (see [`recon_pass_env_arg`]) so the
/// in-container coder runner branches into recon mode; on the write pass and
/// every non-recon role no new env is injected and the spawn is byte-identical
/// to the pre-recon path.
fn apply_entrypoint(
    cmd: &mut Command,
    container: &ContainerSpec,
    role: &AgentRole,
    recon_pass: bool,
) {
    cmd.arg("--env")
        .arg(format!("AGENTRY_SCRIPT={}", role.entrypoint_script));
    if let Some(ep) = &role.exitpoint_script {
        cmd.arg("--env").arg(format!("AGENTRY_EXITPOINT={ep}"));
    }
    if let Some(recon_env) = recon_pass_env_arg(recon_pass) {
        cmd.arg("--env").arg(recon_env);
    }
    // The image identity is the declared member's, not re-read off the role:
    // `render` substituted `role.image` into the primary `ContainerSpec`, and
    // that declared value is the single source the backend realises.
    cmd.arg(container.image().to_string());
    let effective_binaries = effective_binaries(role);
    cmd.arg("sh").arg("-c").arg(bootstrap_command(
        role.package_manager,
        &effective_binaries,
        &role.extra_bootstrap,
        !role.mcp_servers.is_empty(),
        role.exitpoint_script.is_some(),
        role.prebaked,
    ));
}

/// Build the `sh -c` argument that the container runs as its command.
///
/// Installs a baseline (`bash ca-certificates coreutils jq`) plus role-specific
/// `binaries` via the declared `package_manager`, then execs the script
/// delivered via the `AGENTRY_SCRIPT` env var.
/// Merge the role's declared `binaries` with any implicit extras derived
/// from other role fields. Today: `sccache=true` adds the `sccache` package
/// to the install list so it can run as `RUSTC_WRAPPER`.
fn effective_binaries(role: &AgentRole) -> Vec<String> {
    let mut out = role.binaries.clone();
    if role.sccache && !out.iter().any(|b| b == "sccache") {
        out.push("sccache".into());
    }
    out
}

/// Build the container entrypoint script: package install, role
/// `extra_bootstrap` lines, optional MCP-config copy, then the `exec` of the
/// role's `$AGENTRY_SCRIPT` (and optional `$AGENTRY_EXITPOINT`).
///
/// When `prebaked`, the spawn-time package install is OMITTED entirely (RFC §5
/// zero-spawn-install): the role runs on a baked image-class that already
/// embeds the baseline (`bash ca-certificates coreutils jq`) plus its
/// `extra_binaries`, so the container brings up the image and customises with
/// code only. `extra_bootstrap` still runs — it is code customisation, not a
/// package install. A non-prebaked (stock-image) role installs the baseline +
/// `extra_binaries` via `pm` as before.
///
/// When `has_mcp_config`, the materialized MCP config is bind-mounted
/// read-only at `/run/agentry/claude.json` (see [`apply_mcp_config_mount`]);
/// this entrypoint copies it to a WRITABLE `/root/.claude.json` so claude can
/// replace that file via temp+`rename(2)` at startup. A read-only mount placed
/// directly at `/root/.claude.json` makes the rename fail and hangs headless
/// claude (0-byte transcript).
///
/// `pub` so the peer test in `tests/spawner_mcp_config_test.rs` can assert the
/// copy line without Podman; the arch ban on inline `#[cfg(test)]` items in
/// `src/` forbids the embedded-tests alternative (mirrors
/// [`materialize_mcp_config`]).
pub fn bootstrap_command(
    pm: PackageManager,
    extra_binaries: &[String],
    extra_bootstrap: &[String],
    has_mcp_config: bool,
    has_exitpoint: bool,
    prebaked: bool,
) -> String {
    let mut script = String::from("set -e\n");
    // Prebaked image-classes carry their packages from the bake, so the
    // spawn-time install is skipped entirely (RFC §5). Stock images install
    // the baseline + role extras at spawn — the transitional path the
    // install-drop removes once every class a role uses is baked.
    if !prebaked {
        const BASELINE: &[&str] = &["bash", "ca-certificates", "coreutils", "jq"];
        let all: Vec<&str> = BASELINE
            .iter()
            .copied()
            .chain(extra_binaries.iter().map(String::as_str))
            .collect();
        let pkgs = all.join(" ");
        let install = match pm {
            PackageManager::Apk => format!("apk add --no-cache {pkgs} >/dev/null"),
            PackageManager::Apt => format!(
                "apt-get update -qq >/dev/null && apt-get install -y --no-install-recommends {pkgs} >/dev/null"
            ),
        };
        script.push_str(&install);
        script.push('\n');
    }
    for cmd in extra_bootstrap {
        script.push_str(cmd);
        script.push('\n');
    }
    // Copy the read-only MCP config into the writable container layer so claude
    // can atomically replace `/root/.claude.json` (temp+`rename`) at startup.
    // `rename` onto a bind-mount point fails, so the config is mounted at a side
    // path and copied here. `set -e` aborts the spawn if the source is missing.
    if has_mcp_config {
        script.push_str("cp /run/agentry/claude.json /root/.claude.json\n");
    }
    // $AGENTRY_SCRIPT is passed as an env var by the spawner. `bash -c` runs
    // it as a script; the script's own `cat` still reads the startup JSON
    // bundle from stdin (not affected by the outer bootstrap).
    if has_exitpoint {
        script.push_str("bash -c \"$AGENTRY_SCRIPT\"; _rc=$?\n");
        script.push_str("if [ \"$_rc\" -eq 0 ] && [ -n \"${AGENTRY_EXITPOINT:-}\" ]; then\n");
        script.push_str("    exec bash -c \"$AGENTRY_EXITPOINT\"\n");
        script.push_str("fi\n");
        script.push_str("exit \"$_rc\"");
    } else {
        script.push_str("exec bash -c \"$AGENTRY_SCRIPT\"");
    }
    script
}
