//! Spawner — abstract container lifecycle; Podman adapter.
//!
//! The Spawner:
//!   1. Accepts a Brief + AgentRole + WorkPermit.
//!   2. Spawns a container on the appropriate substrate.
//!   3. Injects the startup JSON (brief + permit + role) on the container's stdin.
//!   4. Tails stdout as NDJSON `Event`s, mirroring each to the brief's trace stream.
//!   5. On `Done`, appends a Verdict and tears down the container.
//!
//! Only Podman is implemented today; other substrates (Docker, LXC, SSH, VM)
//! will land as sibling adapters implementing the same `Spawner` trait.

use crate::workspace::BriefWorkspace;
use async_trait::async_trait;
use ed25519_dalek::VerifyingKey;
pub use orchestrator_infra::runtime_registry::workspace_path;
use orchestrator_infra::{Error, Result};
use orchestrator_types::{
    lifecycle::Reason, AgentRole, Brief, BuildProvenance, Profile, RoutedMessage, TeamContext,
    Verdict, WorkPermit, MARKER_KEY,
};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use serde::Serialize;
use std::path::Path;
use tokio::process::Command;

mod command;
mod env;
mod event_loop;
mod member;
mod mounts;
mod provisioning;

pub use self::provisioning::{augment_role_with_profile, resolve_role_with_packs};
pub use command::bootstrap_command;
pub use env::{
    apply_redis_endpoint_override, container_redis_endpoint, recon_pass_env_arg,
    role_redis_env_arg, tls_bypass_env_args,
};
pub use event_loop::{should_detach_finalize, AgentExitAttribution};
pub use member::{
    brief_label, http_mcp_ready, member_container_name, member_mcp_url, point_remote_mcp_at,
    spawn_member, MemberGuard,
};
pub use mounts::{materialize_mcp_config, preflight_transcripts_mount};

use self::provisioning::{announce_spawn, preflight, prepare_startup_json, spawn_and_feed};
use command::{build_run_command, SpawnDefaults};
use event_loop::{finalize, pump_events, FinalizeCtx};

/// Startup bundle passed to the agent via stdin (one JSON document).
#[derive(Serialize)]
pub struct AgentStartup<'a> {
    pub brief: &'a Brief,
    pub role: &'a AgentRole,
    pub permit: &'a WorkPermit,
    /// Messages routed to this role from upstream roles in the same team.
    /// Populated from the team's message_graph + accumulated Message events.
    pub team_context: &'a TeamContext,
}

/// Handle returned by the spawner; used for teardown.
#[derive(Debug, Clone)]
pub struct AgentHandle {
    pub agent_id: String,
    pub container_name: String,
}

/// The spawner abstraction.
/// Outcome of running one role.
pub struct AgentOutcome {
    pub handle: AgentHandle,
    pub verdict: Verdict,
    /// Messages the agent emitted; the daemon routes these to downstream roles.
    pub outbox: Vec<RoutedMessage>,
}

/// Injected constructor for a per-use [`orchestrator_types::TraceWriter`]. The
/// composition root builds it over the production `RedisTraceWriter`; the
/// spawner and executor hold only this `Fn`, so they never name the concrete
/// redis trace adapter (the execution-context crate-cut,
/// RFC-orchestration-substrate §10 — `execution-podman` must not depend back on
/// `orchestrator-runtime`).
pub type TraceWriterFactory = std::sync::Arc<
    dyn Fn(ConnectionManager) -> Box<dyn orchestrator_types::TraceWriter + Send> + Send + Sync,
>;

/// Borrowed bundle of inputs to `Spawner::run_agent`, so the trait method
/// keeps a two-arg shape (context + connection). Construct at the daemon,
/// destructure at the spawner.
pub struct RunAgentCtx<'a> {
    pub brief: &'a Brief,
    pub role: &'a AgentRole,
    pub permit: &'a WorkPermit,
    pub verifying_key: &'a VerifyingKey,
    pub team_context: &'a TeamContext,
    /// Injected per-use trace-writer constructor (see [`TraceWriterFactory`]).
    /// Borrowed here so `RunAgentCtx` stays a pure borrowed bundle; the owning
    /// `Arc` lives on `LocalPodmanExecutor`.
    pub trace_writer_factory: &'a TraceWriterFactory,
    /// Per-brief workspace. Bind-mounted into the container when
    /// `role.workspace_mount.is_some()`. `None` is valid for briefs whose
    /// team has no workspace-using roles.
    pub workspace: Option<&'a BriefWorkspace>,
    /// The DECLARED workspace source the composition root resolved
    /// (`RoleSpec.workspace_source`) — the portable `GitClone`/`HostBind`
    /// `render` places into the unit's `workspace` volume. Distinct from
    /// [`workspace`](Self::workspace), which carries the realised host path the
    /// backend binds. `None` mirrors `workspace == None`.
    pub workspace_source: Option<&'a provisioning_model::VolumeSource>,
    /// Host workspace root, threaded from the daemon composition root
    /// (`cfg.workspace.workspace_root`) by the executor adapter. The spawn
    /// script derives the bare-clone `.clones` bind-mount path from this value
    /// instead of reading `orchestrator-runtime`'s process-global
    /// `workspace::root()` (RFC-provisioning §11 back-dep inversion). The
    /// spawner is a script: it applies the resolved root and holds no
    /// workspace-allocation logic.
    pub workspace_root: &'a Path,
    /// Resolved `.agentry/profile.toml` for the brief's target_repo (slice
    /// I/2c). When present and the role's kind is `coder` or `reviewer`,
    /// the profile's matching `tool_packs` are appended to the role's
    /// declared `tool_packs` before pack resolution.
    pub profile: Option<&'a Profile>,
    /// Cascade fallback for `brief.payload.forge_host`, sourced from
    /// `cfg.forge.default_host`. When the brief omits `forge_host`, the
    /// spawner writes this value into the bundle's `brief.payload.forge_host`
    /// so every role-runner observes a single resolved host (substrate
    /// gap #588 fence).
    pub default_forge_host: Option<&'a str>,
    /// Whether the configured forge serves a self-signed TLS cert, sourced
    /// from `cfg.forge.tls_insecure`. When true the spawner injects the
    /// git/cargo TLS-bypass env into every spawned container. The spawner is a
    /// script: it applies this resolved bool and holds NO forge identity — the
    /// "which forge is self-signed" decision lives in `ForgeConfig`, never in a
    /// hostname match here.
    pub forge_tls_insecure: bool,
    /// Rolling window for the post-mortem cluster failure-correlation, in
    /// seconds. Sourced from `cfg.dreaming.cluster_window_seconds`; injected
    /// unconditionally as `AGENTRY_DREAMING__CLUSTER_WINDOW_SECONDS` on every
    /// spawn so runners that read it get the Config-derived value.
    pub default_cluster_window_seconds: u64,
    /// When `true` this is the NON-CANONICAL recon pass of the coder
    /// two-pass recon lifecycle: its spawn + terminal trace events MUST
    /// NOT reach the FSM/projector, so the brief records exactly one
    /// `CoderStarted` + one `RoleDone` for the canonical write pass.
    /// Adapter-local — set by `LocalPodmanExecutor::dispatch` per pass;
    /// MUST NOT cross into `orchestrator-types`.
    pub recon_pass: bool,
}

#[async_trait]
pub trait Spawner: Send + Sync {
    /// Run the agent fully: spawn, pipe stdin, tail stdout to trace, enforce
    /// permit on tool-call events, route messages, write verdict, tear down.
    async fn run_agent(
        &self,
        ctx: RunAgentCtx<'_>,
        conn: &mut ConnectionManager,
    ) -> Result<AgentOutcome>;
}

/// Returns the canonical container name for the given agent id.
///
/// Every production container is named via this helper (INV-spawner-canonical-container-name).
/// It is the single source of truth for the `agentry-` prefix and shape.
pub fn container_name(agent_id: &str) -> String {
    format!("agentry-{agent_id}")
}

/// Subcommand + args for force-killing the container named `name`.
///
/// `podman kill` takes **no** `--ignore` flag — that belongs to `stop`/`rm`.
/// Passing it makes every invocation exit 125 `unknown flag: --ignore` and
/// kill nothing, so the watchdog force-kill path never worked (#1424). The
/// "already-exited" tolerance that `--ignore` was meant to provide is instead
/// applied after the fact by classifying stderr (`kill_stderr_is_already_gone`).
/// Returned as an owned argv so the `projector_watchdog` test cluster
/// (`tests/groups/projector_watchdog/watchdog.rs`) can assert the construction
/// carries no `--ignore` without spawning podman — the same pure-seam pattern
/// as `project_event_to_signal` (hence `#[doc(hidden)]`: a test hatch, not API).
#[doc(hidden)]
#[must_use]
pub fn kill_container_argv(name: &str) -> Vec<String> {
    vec!["kill".to_string(), name.to_string()]
}

/// Whether a non-zero `podman kill` stderr is the tolerable "container is
/// already gone / not running" case. Best-effort kill semantics: the
/// container may have exited on its own between the watchdog's last
/// observation and this kill, in which case there is nothing to reap and the
/// non-zero exit is not a failure. A genuine error (e.g. the podman socket is
/// down) returns `false` and is surfaced at warn. The match strings are the
/// literal podman 5.x messages for a missing container (`no such container` /
/// `no container with name or ID`) and a non-running one (`is not running` /
/// `container state improper`). pub for the `projector_watchdog` test cluster
/// to lock the tolerance set against AC #2 of #1424 (hence `#[doc(hidden)]`:
/// a test hatch, not API).
#[doc(hidden)]
#[must_use]
pub fn kill_stderr_is_already_gone(stderr: &str) -> bool {
    let s = stderr.to_ascii_lowercase();
    s.contains("no such container")
        || s.contains("no container with name or id")
        || s.contains("is not running")
        || s.contains("container state improper")
}

/// Urgency for `teardown_container`.
///
/// `Immediate` issues a direct `podman kill`; `Graceful` attempts
/// `podman stop -t 1` first and falls back to `podman kill` on failure.
pub(crate) enum ContainerTeardownUrgency {
    /// Direct kill — used by the watchdog for forced termination.
    Immediate,
    /// Graceful stop then kill fallback — used by the CLI abort path.
    Graceful,
}

/// Tear down the container running `agent_id`.
///
/// Container name is derived via `container_name`
/// (INV-spawner-canonical-container-name).
///
/// - `Immediate`: issues `podman kill` via `kill_container_argv`; propagates
///   any IO error from spawning podman. Non-zero podman exits are classified
///   via `kill_stderr_is_already_gone` and logged, never returned as errors.
/// - `Graceful`: tries `podman stop -t 1`; on failure falls back to
///   `podman kill` via `kill_container_argv`. All errors are handled
///   internally; always returns `Ok(())`.
pub(crate) async fn teardown_container(
    agent_id: &str,
    urgency: ContainerTeardownUrgency,
) -> anyhow::Result<()> {
    let name = container_name(agent_id);
    match urgency {
        ContainerTeardownUrgency::Immediate => {
            let out = Command::new("podman")
                .args(kill_container_argv(&name))
                .output()
                .await?;
            if !out.status.success() {
                let stderr = String::from_utf8_lossy(&out.stderr);
                let stdout = String::from_utf8_lossy(&out.stdout);
                let exit = out.status.code().unwrap_or(-1);
                if kill_stderr_is_already_gone(&stderr) {
                    tracing::debug!(
                        "watchdog: podman kill tolerated already-gone container={name} exit={exit} stderr={stderr}"
                    );
                } else {
                    tracing::warn!(
                        "watchdog: podman kill returned non-zero (continuing) container={name} exit={exit} stderr={stderr} stdout={stdout}"
                    );
                }
            }
        }
        ContainerTeardownUrgency::Graceful => {
            let stop = Command::new("podman")
                .args(["stop", "-t", "1", &name])
                .output()
                .await;
            match stop {
                Ok(o) if o.status.success() => {
                    tracing::info!(agent = %agent_id, container = %name, "abort: stopped container");
                    return Ok(());
                }
                Ok(o) => {
                    tracing::warn!(
                        agent = %agent_id,
                        container = %name,
                        status = ?o.status,
                        stderr = %String::from_utf8_lossy(&o.stderr),
                        "abort: podman stop failed; falling through to kill"
                    );
                }
                Err(e) => {
                    tracing::warn!(
                        agent = %agent_id,
                        container = %name,
                        error = %e,
                        "abort: podman stop spawn failed; falling through to kill"
                    );
                }
            }
            let kill = Command::new("podman")
                .args(kill_container_argv(&name))
                .output()
                .await;
            match kill {
                Ok(o) if o.status.success() => {
                    tracing::info!(agent = %agent_id, container = %name, "abort: killed container");
                }
                Ok(o) => {
                    tracing::warn!(
                        agent = %agent_id,
                        container = %name,
                        status = ?o.status,
                        stderr = %String::from_utf8_lossy(&o.stderr),
                        "abort: podman kill failed (container may already be gone)"
                    );
                }
                Err(e) => {
                    tracing::warn!(
                        agent = %agent_id,
                        container = %name,
                        error = %e,
                        "abort: podman kill spawn failed"
                    );
                }
            }
        }
    }
    Ok(())
}

/// Podman spawner.
#[derive(Clone, Default)]
pub struct PodmanSpawner;

impl PodmanSpawner {
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl Spawner for PodmanSpawner {
    async fn run_agent(
        &self,
        ctx: RunAgentCtx<'_>,
        conn: &mut ConnectionManager,
    ) -> Result<AgentOutcome> {
        let RunAgentCtx {
            brief,
            role,
            permit,
            verifying_key,
            team_context,
            trace_writer_factory,
            workspace,
            workspace_source,
            workspace_root,
            profile,
            default_forge_host,
            forge_tls_insecure,
            default_cluster_window_seconds,
            recon_pass,
        } = ctx;
        // Phase 1 preflight (godobj W13C of #968 §3): permit verify +
        // container SHA freshness + profile augment + tool-pack resolve.
        // Phase 2 (bundle prep) remains inline pending a future slice.
        let resolved_role = preflight(brief, role, permit, verifying_key, profile, conn).await?;
        let role = &resolved_role;

        let agent_id = &permit.agent_id;
        let name = container_name(agent_id);

        let startup = AgentStartup {
            brief,
            role,
            permit,
            team_context,
        };
        let startup_json = prepare_startup_json(&startup, workspace, default_forge_host)?;

        announce_spawn(
            brief,
            role,
            agent_id,
            conn,
            recon_pass,
            trace_writer_factory,
        )
        .await?;

        // `_mcp_config_guard` holds the per-spawn MCP config temp file alive
        // for the full container lifetime. Dropped at end of this fn, after
        // `finalize` returns — by which point the container has exited.
        let spawn_defaults = SpawnDefaults {
            forge_tls_insecure,
            cluster_window_seconds: default_cluster_window_seconds,
            workspace_root,
        };
        // Render the per-brief Batch from the resolved (post-preflight, per-pass)
        // role and realise its primary member. The declared `Workload` is the
        // single source for the primary's declared facts (image / passthru env /
        // workspace mount) — never re-read off the role, never discarded.
        // Rendering here keeps those facts consistent with the resolved per-pass
        // role (the workspace `:ro`/`:rw` toggle, profile augmentation). The
        // co-scheduled members are realised by the executor's member pass; this
        // render uses only `batch.container` (`::provisioning` = the crate, not
        // the local `spawner::provisioning` module). The workspace volume is the
        // DECLARED source the composition root resolved (`RoleSpec.workspace_source`
        // — a portable `GitClone`); the primary's realised bind is applied from
        // `workspace.host_path` by `apply_workspace_mount`, independent of the
        // declared source.
        let batch = match ::provisioning::render(role, brief, workspace_source.cloned()) {
            ::provisioning_model::Workload::Batch(b) => b,
            _ => {
                return Err(Error::Spawn(
                    "render did not produce a Batch workload for a per-brief role".into(),
                ))
            }
        };
        // The primary member — the run-to-completion container the daemon feeds the bundle
        // to. `render` always designates it; absence would be a render defect.
        let primary = batch.primary_member().ok_or_else(|| {
            Error::Spawn("rendered Batch has no primary member to realise".into())
        })?;
        let (cmd, _mcp_config_guard) = build_run_command(
            primary,
            role,
            brief,
            agent_id,
            workspace,
            &spawn_defaults,
            recon_pass,
        )
        .await?;

        let (mut child, _registration) = spawn_and_feed(
            cmd,
            &startup_json,
            brief.id.clone(),
            name.clone(),
            workspace.map(|w| w.host_path.clone()),
        )
        .await?;

        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| Error::Spawn("no stdout".into()))?;
        let outcome = pump_events(
            stdout,
            permit,
            brief,
            role,
            agent_id,
            &name,
            conn,
            trace_writer_factory,
        )
        .await?;

        let finalize_ctx = FinalizeCtx {
            brief,
            agent_id,
            recon_pass,
        };
        finalize(
            child,
            name,
            finalize_ctx,
            conn,
            outcome,
            trace_writer_factory,
        )
        .await
    }
}

/// Pure rewrite helper mapping a host-loopback state-redis URL to the
/// `agentry-dev-redis:6379` endpoint reachable by name from containers on
/// `agentry-net`.
///
/// Given a raw `AGENTRY_REDIS__URL` value, parse it and — if the host is
/// `127.0.0.1` or `localhost` — rewrite the host to `agentry-dev-redis` AND
/// the port to `6379` (the state redis's in-container port on `agentry-net`;
/// `6380` is only the host-side publish). Any other host (already routable)
/// is returned unchanged. On parse failure or a host the URL crate refuses
/// to rewrite, returns `None` so callers can choose their own fallback. Used
/// by the `AGENTRY_REDIS__URL` passthru loop when forwarding the state-redis
/// URL into roles like `post-mortem-clusterer-agentry`.
#[must_use]
pub fn rewrite_loopback_redis_url(raw: &str) -> Option<String> {
    let mut url = url::Url::parse(raw).ok()?;
    if matches!(url.host_str(), Some("127.0.0.1") | Some("localhost")) {
        url.set_host(Some("agentry-dev-redis")).ok()?;
        url.set_port(Some(6379)).ok()?;
    }
    Some(url.to_string())
}

/// Pure rewrite helper mapping a host-loopback Meilisearch URL to the
/// `agentry-meilisearch:7700` endpoint reachable by name from containers on
/// `agentry-net`. Sibling to [`rewrite_loopback_redis_url`].
///
/// Given a raw `AGENTRY_MEILI__URL` value, parse it and — if the host is
/// `127.0.0.1` or `localhost` — rewrite the host to `agentry-meilisearch`
/// (port stays unchanged because the `meilisearch-up` recipe binds the
/// container's `7700` to host `127.0.0.1:7700`, so the same port number is
/// correct on both sides). Any other host (already routable) is returned
/// unchanged. On parse failure, returns `None` so callers can choose their
/// own fallback. Used by the `AGENTRY_MEILI__URL` passthru loop when
/// forwarding the meili URL into roles like `intent-indexer-agentry`
/// (#474 memory substrate write-side).
#[must_use]
pub fn rewrite_loopback_meili_url(raw: &str) -> Option<String> {
    let mut url = url::Url::parse(raw).ok()?;
    if matches!(url.host_str(), Some("127.0.0.1") | Some("localhost")) {
        url.set_host(Some("agentry-meilisearch")).ok()?;
    }
    Some(url.to_string())
}

/// Slice C of EPIC #635 — dispatcher pre-spawn SHA freshness check.
///
/// Compares the daemon's `BuildProvenance` marker SHA (written to Redis at
/// `MARKER_KEY` by Slice A) against the role-runner binary's embedded SHA
/// (emitted by Slice B on `<runner-binary> --version` stdout as a single
/// line of `BuildProvenance` JSON).
///
/// Returns `Some(Reason::ContainerSHAStaleness { daemon_sha, runner_sha })`
/// when the two SHAs differ, signalling the caller to refuse the spawn so
/// the operator rebuilds the runner binary via `just <name>-runner-binary`.
/// Returns `None` on a clean match AND on every graceful-degradation path
/// (marker missing, no runner mount declared, host binary missing,
/// subprocess failure, unparseable JSON) — each accompanied by a WARN log
/// so an operator can investigate without the fleet stalling on infra
/// absence.
///
/// Runner binary discovery: scans `role.mounts` for the entry whose
/// `target` matches `/usr/local/bin/*-runner` (the operator-installed
/// runner binary convention shared across every `*-runner-binary` recipe
/// in `justfile`). The mount's `source` is the host path execed with
/// `--version`.
///
/// `pub` so the peer test in `tests/dispatcher_sha_match_test.rs` can
/// drive it directly without standing up a `RunAgentCtx` or podman —
/// matching the visibility-promotion pattern of `augment_role_with_profile`
/// and `resolve_role_with_packs`.
pub async fn check_container_sha_freshness(
    role: &AgentRole,
    conn: &mut ConnectionManager,
) -> Option<Reason> {
    let marker_json: Option<String> = match conn.get(MARKER_KEY).await {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(
                role = %role.name.0,
                error = %e,
                "SHA pre-check: marker GET failed; proceeding with spawn"
            );
            return None;
        }
    };
    let Some(marker_json) = marker_json else {
        tracing::warn!(
            role = %role.name.0,
            "SHA pre-check: marker missing; proceeding with spawn"
        );
        return None;
    };
    let marker: BuildProvenance = match serde_json::from_str(&marker_json) {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(
                role = %role.name.0,
                error = %e,
                "SHA pre-check: marker JSON unparseable; proceeding with spawn"
            );
            return None;
        }
    };

    let runner_mount = role.mounts.iter().find(|m| {
        m.target
            .strip_prefix("/usr/local/bin/")
            .is_some_and(|n| n.ends_with("-runner"))
    });
    let Some(runner_mount) = runner_mount else {
        tracing::warn!(
            role = %role.name.0,
            "SHA pre-check: no /usr/local/bin/*-runner mount on role; proceeding with spawn"
        );
        return None;
    };

    let output = match Command::new(&runner_mount.source)
        .arg("--version")
        .output()
        .await
    {
        Ok(o) => o,
        Err(e) => {
            tracing::warn!(
                role = %role.name.0,
                path = %runner_mount.source,
                error = %e,
                "SHA pre-check: --version exec failed; proceeding with spawn"
            );
            return None;
        }
    };
    if !output.status.success() || output.stdout.is_empty() {
        tracing::warn!(
            role = %role.name.0,
            path = %runner_mount.source,
            status = ?output.status.code(),
            "SHA pre-check: --version returned empty/non-zero output; proceeding with spawn"
        );
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let runner_prov: BuildProvenance = match serde_json::from_str(stdout.trim()) {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(
                role = %role.name.0,
                path = %runner_mount.source,
                error = %e,
                "SHA pre-check: --version output unparseable as BuildProvenance; proceeding with spawn"
            );
            return None;
        }
    };

    if marker.sha == runner_prov.sha {
        None
    } else {
        Some(Reason::ContainerSHAStaleness {
            daemon_sha: marker.sha,
            runner_sha: runner_prov.sha,
        })
    }
}
