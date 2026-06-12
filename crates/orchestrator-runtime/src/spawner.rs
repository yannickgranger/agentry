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

use crate::lifecycle_ports::TraceWriter;
use crate::lifecycle_redis::RedisTraceWriter;
use crate::permit as permit_mod;
use crate::workspace::BriefWorkspace;
use async_trait::async_trait;
use ed25519_dalek::VerifyingKey;
pub use orchestrator_infra::runtime_registry::{kill, workspace_path};
use orchestrator_infra::runtime_registry::{register_running_with_guard, ContainerHandle};
use orchestrator_infra::{redis_io, Error, Result};
use orchestrator_types::{
    lifecycle::{BriefState, Reason},
    merge_role_with_packs, AgentRole, Brief, BriefId, BuildProvenance, Event, EventKind, McpServer,
    PackageManager, Profile, RoutedMessage, TeamContext, Verdict, VerdictKind, WorkPermit,
    MARKER_KEY,
};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use serde::Serialize;
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};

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

/// Borrowed bundle of inputs to `Spawner::run_agent`, so the trait method
/// keeps a two-arg shape (context + connection). Construct at the daemon,
/// destructure at the spawner.
pub struct RunAgentCtx<'a> {
    pub brief: &'a Brief,
    pub role: &'a AgentRole,
    pub permit: &'a WorkPermit,
    pub verifying_key: &'a VerifyingKey,
    pub team_context: &'a TeamContext,
    /// Per-brief workspace. Bind-mounted into the container when
    /// `role.workspace_mount.is_some()`. `None` is valid for briefs whose
    /// team has no workspace-using roles.
    pub workspace: Option<&'a BriefWorkspace>,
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
    /// Per-brief state projector. Threaded by the composition root
    /// (`localpodman::Executor::spawn`) so `preflight`'s SHA-mismatch
    /// failure path uses a pre-constructed projector instead of opening
    /// a sibling `RedisStateProjector::new(conn.clone(), brief.id.clone())`
    /// inline — the layer violation #1040 closes. Owned (not borrowed)
    /// so the spawner takes a fresh `Clone` per call without entangling
    /// the caller's lifetime with the spawner's mutable use; mirrors the
    /// CP-8 `RedisTraceWriter` clone-discipline pattern.
    pub projector: Box<dyn crate::lifecycle_ports::StateProjector + Send>,
    /// When `true` this is the NON-CANONICAL recon pass of the coder
    /// two-pass recon lifecycle: its spawn + terminal trace events MUST
    /// NOT reach the FSM/projector, so the brief records exactly one
    /// `CoderStarted` + one `RoleDone` for the canonical write pass.
    /// Adapter-local — set by `LocalPodmanExecutor::dispatch` per pass;
    /// MUST NOT cross into `orchestrator-types`.
    pub suppress_fsm_events: bool,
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
            workspace,
            profile,
            default_forge_host,
            forge_tls_insecure,
            default_cluster_window_seconds,
            mut projector,
            suppress_fsm_events,
        } = ctx;
        // Phase 1 preflight (godobj W13C of #968 §3): permit verify +
        // container SHA freshness + profile augment + tool-pack resolve.
        // Phase 2 (bundle prep) remains inline pending a future slice.
        let resolved_role = preflight(
            brief,
            role,
            permit,
            verifying_key,
            profile,
            conn,
            projector.as_mut(),
        )
        .await?;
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

        announce_spawn(brief, role, agent_id, conn, suppress_fsm_events).await?;

        // `_mcp_config_guard` holds the per-spawn MCP config temp file alive
        // for the full container lifetime. Dropped at end of this fn, after
        // `finalize` returns — by which point the container has exited.
        let env_defaults = SpawnEnvDefaults {
            forge_tls_insecure,
            cluster_window_seconds: default_cluster_window_seconds,
        };
        let (cmd, _mcp_config_guard) = build_run_command(
            role,
            brief,
            &name,
            agent_id,
            workspace,
            &env_defaults,
            suppress_fsm_events,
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
        let outcome = pump_events(stdout, permit, brief, role, agent_id, &name, conn).await?;

        let finalize_ctx = FinalizeCtx {
            brief,
            agent_id,
            suppress_fsm_events,
        };
        finalize(child, name, finalize_ctx, conn, outcome).await
    }
}

/// Bundle prep for `PodmanSpawner::run_agent` — apply the forge_host
/// cascade against the bundle's `/brief/payload/forge_host` (substrate gap
/// #588 fence: brief-payload value wins when present and non-empty;
/// otherwise fall back to `cfg.forge.default_host` via `default_forge_host`;
/// neither source ⇒ structured error before anything spawns — the
/// role-runner code no longer carries a placeholder fallback so a missing
/// host MUST surface here), then inject the resolved host and the brief's
/// allocated `host_workspace` (#761: so a chain-triggering role-runner
/// emits a host-resolvable `next_brief_ref` instead of a hardcoded prefix;
/// roles without a workspace never chain-trigger, so the key is absent).
/// Returns the serialized startup JSON fed to the container.
fn prepare_startup_json(
    startup: &AgentStartup<'_>,
    workspace: Option<&BriefWorkspace>,
    default_forge_host: Option<&str>,
) -> Result<String> {
    let brief = startup.brief;
    let role = startup.role;
    let resolved_forge_host = {
        let from_payload = brief
            .payload
            .get("forge_host")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty());
        match from_payload {
            Some(h) => h.to_string(),
            None => default_forge_host
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    Error::Config(format!(
                        "forge_host required for role {role_name} on brief {brief_id}: \
                         brief.payload.forge_host absent and cfg.forge.default_host unset",
                        role_name = role.name,
                        brief_id = brief.id,
                    ))
                })?
                .to_string(),
        }
    };
    let mut startup_value = serde_json::to_value(startup)?;
    if let Some(payload) = startup_value
        .pointer_mut("/brief/payload")
        .and_then(serde_json::Value::as_object_mut)
    {
        payload.insert(
            "forge_host".to_string(),
            serde_json::Value::String(resolved_forge_host),
        );
        if let Some(ws) = workspace {
            payload.insert(
                "host_workspace".to_string(),
                serde_json::Value::String(ws.host_path.display().to_string()),
            );
        }
    } else {
        return Err(Error::Config(format!(
            "brief.payload must be a JSON object to carry forge_host (brief {brief_id}, role {role_name})",
            brief_id = brief.id,
            role_name = role.name,
        )));
    }
    Ok(serde_json::to_string(&startup_value)?)
}

/// Phase 1 preflight for `PodmanSpawner::run_agent` — defence-in-depth
/// permit verification, container-binary SHA freshness check, profile
/// tool-pack augmentation, and tool-pack resolution.
///
/// Extracted from `PodmanSpawner::run_agent` (godobj sweep W13C of #968
/// §3 Phase 1) so the verify + freshness + role-resolution chain is
/// independently readable. Phase 2 (bundle prep — startup JSON, forge
/// host cascade, container name) remains inline pending a future slice.
/// Behaviourally identical to the inlined block it replaced; the SHA
/// mismatch terminal-state write, the `Err(Error::Spawn(...))` shape,
/// and the `Cow::Owned` tracing emit all preserve their original semantics.
async fn preflight(
    brief: &Brief,
    role: &AgentRole,
    permit: &WorkPermit,
    verifying_key: &VerifyingKey,
    profile: Option<&Profile>,
    conn: &mut ConnectionManager,
    projector: &mut (dyn crate::lifecycle_ports::StateProjector + Send),
) -> Result<AgentRole> {
    // Defence in depth: verify the permit we're about to hand out.
    permit_mod::verify(permit, verifying_key)?;

    // Slice C of EPIC #635 — container binary freshness pre-check.
    //
    // Read the daemon's BuildProvenance marker from Redis. Exec the role-
    // runner binary with `--version` (Slice B). Compare the two SHAs. On
    // mismatch, refuse to spawn with Reason::ContainerSHAStaleness so the
    // operator runs `just <role>-runner-binary` to refresh the host install.
    //
    // Graceful degradation: if marker is missing, runner binary not found,
    // --version exec fails, or output unparseable, PROCEED with spawn and
    // log WARN. The fence enforces freshness when it CAN; it must not block
    // the fleet on infra absence.
    if let Some(reason) = check_container_sha_freshness(role, conn).await {
        let Reason::ContainerSHAStaleness {
            daemon_sha,
            runner_sha,
        } = &reason
        else {
            unreachable!("check_container_sha_freshness only returns ContainerSHAStaleness");
        };
        tracing::warn!(
            brief = %brief.id,
            role = %role.name.0,
            daemon_sha = %daemon_sha,
            runner_sha = %runner_sha,
            "spawn refused: SHA mismatch"
        );
        // Record the terminal verdict on the brief's `:state` BEFORE
        // aborting so the structured Reason (with both SHAs) reaches the
        // audit trail — mirrors `daemon_resume::mark_failed`'s pre-spawn
        // refusal recording for `Reason::DaemonRestartedDuringExecution`.
        // Uses the threaded RunAgentCtx.projector per #1040 — the
        // pre-#1040 shape constructed a sibling RedisStateProjector
        // here, an adapter-in-spawner layer violation per RFC v4
        // §Layer violations.
        crate::brief_execution_driver::write_team_terminal_state(
            projector,
            &brief.id,
            BriefState::Failed {
                reason: reason.clone(),
            },
            "spawn-refused-sha-mismatch",
        )
        .await;
        return Err(Error::Spawn(format!("{reason:?}")));
    }

    // Slice I/2c — augment the role's tool_packs with the resolved
    // profile's matching section (coder ↔ profile.coder, reviewer ↔
    // profile.reviewer). Roles outside those two families and the
    // no-profile path borrow the role unchanged.
    let augmented_role = augment_role_with_profile(role, profile);
    if let Cow::Owned(_) = &augmented_role {
        tracing::info!(
            brief = %brief.id,
            role = %augmented_role.name,
            profile_packs = ?if augmented_role.name.0.starts_with("coder-") {
                profile.map(|p| &p.coder.tool_packs)
            } else {
                profile.map(|p| &p.reviewer.tool_packs)
            },
            "augmented role with profile tool_packs"
        );
    }

    // Resolve tool packs once, up front. The rest of the spawn logic
    // operates on the merged role (binaries, allowed_tools,
    // system_prompt, entrypoint_script all reflect pack contributions).
    // For roles without `tool_packs`, this is a cheap clone.
    resolve_role_with_packs(augmented_role.as_ref(), conn).await
}

/// Emit the "spawning container" tracing info, append the
/// `agent_event=spawned` trace event, and register the brief's stream
/// with the projector.
///
/// Announce the spawn on the trace stream so the projector can
/// materialize a row in the agent-state store. The projector discovers
/// brief streams by polling `agentry:projector:streams`; sadd on every
/// spawn is idempotent and cheap.
///
/// Extracted from `PodmanSpawner::run_agent` (godobj sweep W14C of #968)
/// so the spawn-announcement block is independently readable.
/// Behaviourally identical to the inlined block it replaced.
async fn announce_spawn(
    brief: &Brief,
    role: &AgentRole,
    agent_id: &str,
    conn: &mut ConnectionManager,
    suppress_fsm_events: bool,
) -> Result<()> {
    tracing::info!(
        brief = %brief.id,
        role = %role.name,
        agent = %agent_id,
        image = %role.image,
        "spawning container"
    );

    // Recon pass of the coder two-pass lifecycle: the FSM/projector MUST NOT
    // see this spawn, so skip the `spawned` trace append and the projector
    // `sadd` entirely. The container still boots (the caller built the
    // `:ro` run command above); only the FSM-visible bookkeeping is elided.
    if suppress_fsm_events {
        return Ok(());
    }

    let spawn_ev = Event::new(EventKind::Event {
        payload: serde_json::json!({
            "agent_event": "spawned",
            "brief_id": brief.id.0,
            "role_name": role.name.0,
            "project": brief.project,
            "cohort_labels": brief.cohort_labels,
            "started_at": chrono::Utc::now().to_rfc3339(),
        }),
    });
    let mut writer = RedisTraceWriter::new(conn.clone());
    writer
        .append(&brief.id, agent_id, &spawn_ev)
        .await
        .map_err(|e| Error::Spawn(format!("trace write for spawn event failed: {e}")))?;
    let _: () = conn
        .sadd(
            orchestrator_observe::projector::STREAMS_SET_KEY,
            brief.id.0.as_str(),
        )
        .await?;

    // INV-brief_state_stream-repo-inflight-index: sadd the brief into the
    // per-repo in-flight set when the brief carries a target_repo.
    // Best-effort — a miss here must never fail the spawn.
    if let Some(repo) = brief.target_repo() {
        let key = orchestrator_observe::projector::repo_inflight_key(&repo.slug());
        if let Err(e) = conn.sadd::<_, _, i64>(&key, brief.id.0.as_str()).await {
            tracing::warn!(brief = %brief.id, error = %e, "repo inflight sadd failed (best-effort; spawn unaffected)");
        }
    }

    Ok(())
}

/// True when `finalize` can compute the verdict from the terminal event alone
/// and detach the container's stderr-drain + `child.wait()` + `terminated`
/// trace-event append into a background task — releasing the spawner
/// future so the daemon's batch-`join_all` resolves and the next batch
/// dispatches without waiting on podman's exit bookkeeping.
///
/// The detach is safe ONLY when the verdict is fully determined by the
/// `terminal` event:
///
/// * `terminal.is_some()` — the role emitted a `done` event before exiting.
///   When `None`, [`compute_verdict`] attributes the exit via
///   [`AgentExitAttribution`] (which needs the real `exit_code`), so the
///   verdict cannot be constructed without waiting for `child.wait()`.
/// * `!timed_out` — wall-clock budget exceeded means the read loop was
///   dropped, the spawner called `podman stop -t 1`, and finalize must
///   wait synchronously for the kill to resolve. A spurious terminal
///   event captured in the same race (rare) does not unlock the fast
///   path: keeping the kill synchronous preserves the existing
///   timeout-cleanup ordering.
/// * `permit_violation.is_none()` — a permit violation likewise killed
///   the container mid-stream; the verdict is constructed from the
///   violation string and the cleanup is synchronous for the same
///   reason as the timeout path.
///
/// * `!suppress_fsm_events` — the recon pass of the #1499 two-pass coder
///   lifecycle runs suppressed, and `LocalPodmanExecutor::dispatch` spawns
///   the write pass IMMEDIATELY after `run_agent` returns, reusing the SAME
///   `agentry-<agent_id>` container name (one permit/agent_id per brief).
///   Detaching the recon pass's teardown into a background task lets
///   `run_agent` return before the recon container has exited and its
///   `podman run --rm` removal has completed, so the write pass's
///   `podman run --name agentry-<agent_id>` collides with the still-present
///   recon container and exits 125. The recon pass MUST finalize
///   synchronously (await `child.wait()`, by which point `--rm` has removed
///   the container) so the name is free before the write pass spawns.
///
/// **pub** so the peer test in `tests/spawner_detach_teardown_test.rs`
/// can pin the predicate; promoting visibility matches the migration
/// recipe documented at the top of `tests/spawner_test.rs` (the arch
/// ban on inline `#[cfg(test)]` items in `src/` forces helpers we want
/// to pin from outside the module to be `pub`). Issue #999.
#[must_use]
pub fn should_detach_finalize(
    terminal: Option<&Event>,
    timed_out: bool,
    permit_violation: Option<&str>,
    suppress_fsm_events: bool,
) -> bool {
    terminal.is_some() && !timed_out && permit_violation.is_none() && !suppress_fsm_events
}

/// Aggregated result of [`pump_events`]: everything `finalize` needs to
/// build the final [`AgentOutcome`].
///
/// `timed_out` is `true` when the read loop was killed by the wall-clock
/// guard (`permit.max_wall_seconds`); on that path the other fields are
/// the empty defaults because the inner future was dropped mid-iteration
/// (no chance to return partial state — preserved behaviour).
///
/// File-private. Field visibility is also private — `pump_events` and
/// `finalize` are siblings in the same module and access via struct-pattern
/// destructure.
struct EventLoopOutcome {
    timed_out: bool,
    terminal: Option<Event>,
    permit_violation: Option<String>,
    outbox: Vec<RoutedMessage>,
    findings: Vec<orchestrator_types::ReviewFinding>,
}

/// Disposition of a single parsed NDJSON line, returned by
/// [`process_event_line`] so the `pump_events` read loop is a thin dispatch.
///
/// File-private: an implementation detail of `pump_events` (itself an
/// implementation detail of `PodmanSpawner::run_agent`, covered by
/// `specs/concepts/spawner.md ## PodmanSpawner`). A `pub` item here would
/// mandate a spec H2.
enum LinePump {
    /// Non-terminal, non-violating event already appended to the trace —
    /// continue reading.
    Continue,
    /// Terminal event already appended to the trace — short-circuit the loop.
    Terminal(Event),
    /// Permit violation: the violating event was appended to the trace and
    /// the container was `podman stop`ped. Carries the rejection reason for
    /// `EventLoopOutcome.permit_violation`. Short-circuits the loop.
    Violated(String),
}

/// Borrowed context for [`process_event_line`]: the permit, identity, and
/// container reference that each event line in the agent stdout stream needs.
struct EventLineCtx<'a> {
    permit: &'a WorkPermit,
    brief: &'a Brief,
    role: &'a AgentRole,
    agent_id: &'a str,
    container_name: &'a str,
}

/// Process one parsed `Event` from the agent stdout stream: enforce the
/// permit on `ToolCall` events, accumulate `Message`/`Finding` payloads into
/// `outbox`/`findings`, append the event to the trace, and report whether the
/// caller should continue, stop on a terminal event, or stop on a permit
/// violation.
///
/// Loop semantics preserved verbatim from the pre-extraction inline body:
/// - `ToolCall`: `append_audit` failure is warn-and-skip (audit entry
///   dropped, processing continues); `check_tool_call` failure records the
///   reason, appends the violating event to the trace (`?`-propagating
///   `redis_io` write errors), `podman stop -t 1 <container>`s the container,
///   and returns `Violated` (the caller breaks). On the violation path the
///   event is NOT collected into outbox/findings and the normal trace append
///   below is skipped — matching the original `break`-before-fallthrough.
/// - `Message`/`Finding`: collected into `outbox`/`findings`.
/// - Every non-violating event is appended to the trace (`?`-propagating
///   `redis_io` write errors), then terminal events return `Terminal`.
///
/// File-private. `?` here propagates only `redis_io` trace-append errors,
/// exactly as the inline loop body did.
async fn process_event_line(
    ev: Event,
    ctx: &EventLineCtx<'_>,
    conn: &mut ConnectionManager,
    outbox: &mut Vec<RoutedMessage>,
    findings: &mut Vec<orchestrator_types::ReviewFinding>,
) -> Result<LinePump> {
    // Enforce permit on tool calls: any call outside the allowlist OR outside
    // the narrowed fs scope kills the container.
    if let EventKind::ToolCall { call } = &ev.kind {
        if let Err(e) =
            append_audit(conn, &ctx.brief.id, ctx.agent_id, &call.tool, &call.args).await
        {
            tracing::warn!(brief = %ctx.brief.id, agent = %ctx.agent_id, tool = %call.tool, error = %e, "spawner: append_audit failed; audit-stream entry dropped for this tool call");
        }
        if let Err(reason) = orchestrator_types::check_tool_call(ctx.permit, &call.tool, &call.args)
        {
            tracing::warn!(
                brief = %ctx.brief.id,
                agent = %ctx.agent_id,
                tool = %call.tool,
                reason = %reason,
                "permit violation — killing container"
            );
            let mut writer = RedisTraceWriter::new(conn.clone());
            writer
                .append(&ctx.brief.id, ctx.agent_id, &ev)
                .await
                .map_err(|e| {
                    Error::Spawn(format!(
                        "trace write for permit-violation event failed: {e}"
                    ))
                })?;
            let _ = tokio::process::Command::new("podman")
                .args(["stop", "-t", "1", ctx.container_name])
                .output()
                .await;
            return Ok(LinePump::Violated(reason));
        }
    }
    // Collect outbox messages for downstream routing.
    if let EventKind::Message { to, payload } = &ev.kind {
        outbox.push(RoutedMessage {
            from: ctx.role.name.0.clone(),
            to: to.clone(),
            payload: payload.clone(),
            at: ev.at,
        });
    }
    // Accumulate findings for attachment to ReworkNeeded verdict.
    if let EventKind::Finding { finding } = &ev.kind {
        findings.push(finding.clone());
    }
    let mut writer = RedisTraceWriter::new(conn.clone());
    writer
        .append(&ctx.brief.id, ctx.agent_id, &ev)
        .await
        .map_err(|e| Error::Spawn(format!("trace write for agent event failed: {e}")))?;
    if ev.is_terminal() {
        return Ok(LinePump::Terminal(ev));
    }
    Ok(LinePump::Continue)
}

/// Drive the agent's stdout NDJSON stream until a terminal event lands,
/// a permit violation fires, the wall-clock budget elapses, or the stream
/// closes. The single security-load-bearing site for `check_tool_call` —
/// any `ToolCall` whose `(tool, args)` fail the permit predicate is
/// audited to Redis, the container is killed (`podman stop -t 1
/// <container>`), the violation reason is recorded into the returned
/// `EventLoopOutcome.permit_violation`, and the loop breaks.
///
/// Loop semantics:
/// - **Outer wall-clock wrap** — short-circuit on `permit.max_wall_seconds`.
///   On elapsed, the inner future is dropped (releasing the reader + the
///   `&mut ConnectionManager` borrow), the container is `podman stop`ped
///   to unblock `child.wait()` in [`finalize`], and the outcome carries
///   `timed_out = true` with all other fields empty (preserved behaviour
///   of the pre-extraction inline-tuple shape).
/// - **Inner per-line loop** — continue-on-malformed (warn + skip);
///   short-circuit on permit violation OR terminal event. `?` inside the
///   loop only propagates `redis_io::append_trace` errors, mirroring the
///   pre-extraction behaviour exactly.
///
/// Behaviour-preserving extraction from `PodmanSpawner::run_agent`
/// (godobj sweep W20 of #968 §3 Phase 6). File-private — `pub` would
/// mandate a `## PumpEvents` H2 in `specs/concepts/spawner.md`; the
/// helper is an implementation detail of `PodmanSpawner::run_agent`
/// (already covered by `## PodmanSpawner`).
async fn pump_events(
    stdout: tokio::process::ChildStdout,
    permit: &WorkPermit,
    brief: &Brief,
    role: &AgentRole,
    agent_id: &str,
    container_name: &str,
    conn: &mut ConnectionManager,
) -> Result<EventLoopOutcome> {
    let mut reader = BufReader::new(stdout).lines();

    // The read loop is wrapped in `tokio::time::timeout(permit.max_wall_seconds)`
    // so a hung agent (network stall, runaway script) cannot stall the daemon.
    // The inner future owns `reader` and mutably borrows `conn`; on elapsed
    // the future is dropped, releasing both, and we `podman stop` the
    // container by name to unblock `child.wait()` in `finalize`.
    let read_fut = async {
        let ctx = EventLineCtx {
            permit,
            brief,
            role,
            agent_id,
            container_name,
        };
        let mut terminal: Option<Event> = None;
        let mut permit_violation: Option<String> = None;
        let mut outbox: Vec<RoutedMessage> = Vec::new();
        let mut findings: Vec<orchestrator_types::ReviewFinding> = Vec::new();
        while let Some(line) = reader.next_line().await? {
            if line.is_empty() {
                continue;
            }
            let ev = match serde_json::from_str::<Event>(&line) {
                Ok(ev) => ev,
                Err(err) => {
                    tracing::warn!(line=%line, error=%err, "skipped malformed event");
                    continue;
                }
            };
            match process_event_line(ev, &ctx, conn, &mut outbox, &mut findings).await? {
                LinePump::Continue => {}
                LinePump::Terminal(ev) => {
                    terminal = Some(ev);
                    break;
                }
                LinePump::Violated(reason) => {
                    permit_violation = Some(reason);
                    break;
                }
            }
        }
        Ok::<
            (
                Option<Event>,
                Option<String>,
                Vec<RoutedMessage>,
                Vec<orchestrator_types::ReviewFinding>,
            ),
            Error,
        >((terminal, permit_violation, outbox, findings))
    };

    let (timed_out, terminal, permit_violation, outbox, findings) = match permit.max_wall_seconds {
        Some(secs) => match tokio::time::timeout(Duration::from_secs(secs), read_fut).await {
            Ok(Ok((t, pv, ob, fi))) => (false, t, pv, ob, fi),
            Ok(Err(e)) => return Err(e),
            Err(_elapsed) => {
                tracing::warn!(
                    brief = %brief.id,
                    agent = %agent_id,
                    seconds = secs,
                    "wall-clock budget exceeded — stopping container"
                );
                let _ = tokio::process::Command::new("podman")
                    .args(["stop", "-t", "1", container_name])
                    .output()
                    .await;
                (true, None, None, Vec::new(), Vec::new())
            }
        },
        None => {
            let (t, pv, ob, fi) = read_fut.await?;
            (false, t, pv, ob, fi)
        }
    };

    Ok(EventLoopOutcome {
        timed_out,
        terminal,
        permit_violation,
        outbox,
        findings,
    })
}

/// Borrowed identity and behavior flags threaded from `run_agent` into
/// [`finalize`] and its downstream helpers.
struct FinalizeCtx<'a> {
    brief: &'a Brief,
    agent_id: &'a str,
    suppress_fsm_events: bool,
}

/// Post-event-loop teardown for a spawned agent container.
///
/// Computes the final [`Verdict`] via [`compute_verdict`], builds the
/// [`AgentOutcome`], and either runs the cleanup synchronously
/// (stderr drain + `child.wait()` + `terminated` trace-event append) or
/// detaches it into a `tokio::spawn` background task — the branch is
/// gated by [`should_detach_finalize`].
///
/// On the detach path the daemon's batch-`join_all` resolves as soon as
/// the verdict is known (no podman teardown blocking on next-batch
/// dispatch — issue #999). The background task continues to drain stderr
/// (debug log only), await `child.wait()`, and append the `terminated`
/// trace event with the real `exit_code`. The `terminated` event may
/// therefore arrive on the trace stream AFTER the daemon has already
/// observed the verdict and advanced the FSM — this is documented in
/// `specs/concepts/spawner.md ## PodmanSpawner`'s operational invariants.
///
/// Extracted from `PodmanSpawner::run_agent` (godobj sweep W11C of #968);
/// issue #999 added the detach branch.
async fn finalize(
    mut child: Child,
    name: String,
    ctx: FinalizeCtx<'_>,
    conn: &mut ConnectionManager,
    outcome: EventLoopOutcome,
) -> Result<AgentOutcome> {
    let FinalizeCtx {
        brief,
        agent_id,
        suppress_fsm_events,
    } = ctx;
    let EventLoopOutcome {
        timed_out,
        terminal,
        permit_violation,
        outbox,
        findings,
    } = outcome;
    if should_detach_finalize(
        terminal.as_ref(),
        timed_out,
        permit_violation.as_deref(),
        suppress_fsm_events,
    ) {
        let verdict = compute_verdict(
            &brief.id,
            timed_out,
            permit_violation.as_deref(),
            terminal.as_ref(),
            // exit_code not load-bearing on this path — terminal event
            // carries the verdict. The background task records the real
            // exit_code into the `terminated` trace event for audit.
            None,
            findings,
        );
        let handle = AgentHandle {
            agent_id: agent_id.to_string(),
            container_name: name.clone(),
        };
        let bg_brief_id = brief.id.clone();
        let bg_agent_id = agent_id.to_string();
        let bg_verdict_label = verdict_kind_label(&verdict);
        // Outcome-seam transit (detach path): a terminal event carried the
        // verdict, so the agent crossed the seam cleanly; exit_code is not
        // load-bearing here and is recorded later on the `terminated` trace
        // event by the background task. Debug-level so the happy path is
        // visible in debug mode without flooding default logs.
        tracing::debug!(
            target: "outcome_seam",
            brief = %brief.id.0,
            agent = %agent_id,
            terminal_event = true,
            verdict = %bg_verdict_label,
            "outcome seam (detach path): terminal event -> verdict"
        );
        let mut bg_conn = conn.clone();
        tokio::spawn(async move {
            background_teardown(
                child,
                bg_brief_id,
                bg_agent_id,
                name,
                bg_verdict_label,
                &mut bg_conn,
                suppress_fsm_events,
            )
            .await;
        });
        return Ok(AgentOutcome {
            handle,
            verdict,
            outbox,
        });
    }

    // Sync path: no terminal event, or timed_out, or permit_violation.
    // exit_code (or the container's kill confirmation) is load-bearing
    // for the verdict / cleanup ordering, so we must wait inline.
    drain_child_stderr(&mut child).await;

    let status = child.wait().await?;

    let verdict = compute_verdict(
        &brief.id,
        timed_out,
        permit_violation.as_deref(),
        terminal.as_ref(),
        status.code(),
        findings,
    );
    let verdict_label = verdict_kind_label(&verdict);

    let attribution = sync_exit_attribution(
        terminal.as_ref(),
        timed_out,
        permit_violation.as_deref(),
        status.code(),
    );
    tracing::info!(
        target: "outcome_seam",
        brief = %brief.id.0,
        agent = %agent_id,
        terminal_event = terminal.is_some(),
        timed_out,
        exit_code = ?status.code(),
        attribution = ?attribution,
        verdict = %verdict_label,
        "outcome seam (sync path): observed container exit -> verdict"
    );

    append_terminated_event(
        conn,
        &brief.id,
        agent_id,
        &verdict_label,
        status.code(),
        suppress_fsm_events,
    )
    .await?;

    Ok(AgentOutcome {
        handle: AgentHandle {
            agent_id: agent_id.to_string(),
            container_name: name,
        },
        verdict,
        outbox,
    })
}

/// Lowercased debug label of a verdict kind, shared by the detach and
/// sync outcome-seam emits and the `terminated` trace event.
fn verdict_kind_label(verdict: &Verdict) -> String {
    format!("{:?}", verdict.kind).to_lowercase()
}

/// Drain the child's stderr to a debug log before the inline
/// `child.wait()` on `finalize`'s sync path.
async fn drain_child_stderr(child: &mut Child) {
    if let Some(mut stderr) = child.stderr.take() {
        let mut buf = Vec::new();
        use tokio::io::AsyncReadExt;
        if let Err(e) = stderr.read_to_end(&mut buf).await {
            tracing::debug!(error = %e, "stderr drain failed (process likely exited)");
        }
        if !buf.is_empty() {
            tracing::debug!(stderr = %String::from_utf8_lossy(&buf), "agent stderr");
        }
    }
}

/// Outcome-seam attribution (sync path): the agent crossed the seam WITHOUT
/// a clean detach (no terminal `done` event, OR timed out, OR a permit
/// fence). ONLY the genuine no-`done` branch gets an attributed kill cause.
/// On the timed-out / permit paths the spawner ITSELF initiated the stop,
/// so attributing an external kill there would be a lie; attribution
/// stays `None`.
fn sync_exit_attribution(
    terminal: Option<&Event>,
    timed_out: bool,
    permit_violation: Option<&str>,
    exit_code: Option<i32>,
) -> Option<AgentExitAttribution> {
    if terminal.is_none() && !timed_out && permit_violation.is_none() {
        Some(AgentExitAttribution::classify(exit_code))
    } else {
        None
    }
}

/// Append the FSM-visible `terminated` trace event on `finalize`'s sync
/// path. On a recon pass (`suppress_fsm_events`) the append is skipped:
/// the container has already been torn down (stderr drained +
/// `child.wait()`); only the FSM-visible terminal bookkeeping is elided.
async fn append_terminated_event(
    conn: &mut ConnectionManager,
    brief_id: &BriefId,
    agent_id: &str,
    verdict_label: &str,
    exit_code: Option<i32>,
    suppress_fsm_events: bool,
) -> Result<()> {
    if suppress_fsm_events {
        return Ok(());
    }
    let term_ev = Event::new(EventKind::Event {
        payload: serde_json::json!({
            "agent_event": "terminated",
            "verdict": verdict_label,
            "exit_code": exit_code,
        }),
    });
    let mut writer = RedisTraceWriter::new(conn.clone());
    writer
        .append(brief_id, agent_id, &term_ev)
        .await
        .map_err(|e| Error::Spawn(format!("trace write for terminated event failed: {e}")))
}

/// The detach-path cleanup: drain stderr (debug log only), await
/// `child.wait()`, and append the `terminated` trace event with the
/// real exit_code. Continues silently on Redis errors — the daemon has
/// already observed the verdict via `AgentOutcome`, so the `terminated`
/// event is observability-only and must not panic or unwind into the
/// background runtime. See [`finalize`] for the detach-vs-sync split.
async fn background_teardown(
    mut child: Child,
    brief_id: BriefId,
    agent_id: String,
    container_name: String,
    verdict_label: String,
    conn: &mut ConnectionManager,
    suppress_fsm_events: bool,
) {
    if let Some(mut stderr) = child.stderr.take() {
        let mut buf = Vec::new();
        use tokio::io::AsyncReadExt;
        if let Err(e) = stderr.read_to_end(&mut buf).await {
            tracing::debug!(brief = %brief_id, agent = %agent_id, error = %e, "stderr drain failed during background_teardown (process likely exited)");
        }
        if !buf.is_empty() {
            tracing::debug!(
                stderr = %String::from_utf8_lossy(&buf),
                brief = %brief_id,
                agent = %agent_id,
                container = %container_name,
                "agent stderr (post-detach)"
            );
        }
    }
    let exit_code = match child.wait().await {
        Ok(s) => s.code(),
        Err(e) => {
            tracing::warn!(
                error = %e,
                brief = %brief_id,
                agent = %agent_id,
                container = %container_name,
                "background_teardown: child.wait failed"
            );
            None
        }
    };
    // Recon pass: the container is now fully torn down (stderr drained +
    // `child.wait()` above), but the FSM/projector MUST NOT see this
    // pass's terminal event. Skip the `terminated` trace append on the
    // detach path too — mirrors the sync-path elide in `finalize`.
    if suppress_fsm_events {
        return;
    }
    let term_ev = Event::new(EventKind::Event {
        payload: serde_json::json!({
            "agent_event": "terminated",
            "verdict": verdict_label,
            "exit_code": exit_code,
        }),
    });
    // RFC v4 step 5 council CP-8: the prior warn-and-continue policy at
    // this site was a load-bearing-inconsistency bug. Trace writes are
    // load-bearing for the FSM; the post-RFC-v4 invariant is that all
    // trace-write callers short-circuit on failure. The owned-Clone
    // shape (writer is moved in from a per-call conn.clone()) per CP-8
    // makes this trivial; no Arc<Mutex<>> is introduced.
    let mut writer = RedisTraceWriter::new(conn.clone());
    if let Err(e) = writer.append(&brief_id, &agent_id, &term_ev).await {
        tracing::warn!(
            error = %e,
            brief = %brief_id,
            agent = %agent_id,
            "background_teardown: trace write for terminated event failed (load-bearing per RFC v4 CP-8 but surrounding teardown is best-effort so logged not propagated)"
        );
    }
}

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
/// Config-sourced spawn-env defaults injected into every container, bundled to
/// keep [`build_run_command`] under the argument-count ceiling. Both are
/// resolved from `Config` (`forge.tls_insecure`, `dreaming.cluster_window_seconds`)
/// at the `RunAgentCtx` boundary; the spawn script merely applies them.
struct SpawnEnvDefaults {
    /// `cfg.forge.tls_insecure` — inject the git/cargo TLS bypass when true.
    forge_tls_insecure: bool,
    /// `cfg.dreaming.cluster_window_seconds`.
    cluster_window_seconds: u64,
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
async fn build_run_command(
    role: &AgentRole,
    brief: &Brief,
    name: &str,
    agent_id: &str,
    workspace: Option<&crate::workspace::BriefWorkspace>,
    env_defaults: &SpawnEnvDefaults,
    suppress_fsm_events: bool,
) -> Result<(Command, Option<tempfile::NamedTempFile>)> {
    let mut cmd = Command::new("podman");
    apply_base_args(&mut cmd, name, brief, role, agent_id);
    apply_sccache_env(&mut cmd, role);
    apply_dreaming_env(&mut cmd, env_defaults.cluster_window_seconds);
    apply_tls_bypass_env(&mut cmd, env_defaults.forge_tls_insecure, role);
    apply_passthrough_env(&mut cmd, role);
    apply_redis_endpoint_override(&mut cmd, role);
    apply_brief_env(&mut cmd, brief);
    let mcp_guard = apply_role_mounts(&mut cmd, brief, role)?;
    apply_workspace_mount(&mut cmd, role, brief, workspace).await?;
    apply_entrypoint(&mut cmd, role, suppress_fsm_events);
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

/// sccache wiring (#590): when `role.sccache`, route all Rust compilations
/// through the `agentry-sccache-redis` container addressed by name. The
/// `sccache` binary is auto-added to the install list (not the role's
/// responsibility).
fn apply_sccache_env(cmd: &mut Command, role: &AgentRole) {
    if role.sccache {
        cmd.arg("--env").arg("RUSTC_WRAPPER=sccache");
        let endpoint = container_redis_endpoint();
        cmd.arg("--env")
            .arg(format!("SCCACHE_REDIS_ENDPOINT={endpoint}"));
        cmd.arg("--env").arg("SCCACHE_REDIS_KEY_PREFIX=agentry");
    }
}

/// Route `cfg.dreaming.cluster_window_seconds` to runner containers.
/// Always-inject: runners that don't read the env ignore it; the
/// post-mortem-clusterer-agentry runner reads it at its env boundary.
fn apply_dreaming_env(cmd: &mut Command, default_cluster_window_seconds: u64) {
    cmd.arg("--env").arg(format!(
        "AGENTRY_DREAMING__CLUSTER_WINDOW_SECONDS={default_cluster_window_seconds}"
    ));
}

/// When the configured forge serves a self-signed TLS cert
/// (`forge_tls_insecure`, from `cfg.forge.tls_insecure`), inject
/// `GIT_SSL_NO_VERIFY=1` + `CARGO_NET_GIT_FETCH_WITH_CLI=true` so git/cargo
/// inside the container bypass cert verification — else fetching git deps fails.
/// The spawner is a script: it applies the resolved bool and knows NO forge
/// identity (the "which forge is self-signed" fact is owned by `ForgeConfig`,
/// not a hostname match here — #506/#588 leaked the forge name; this is the fix).
/// Caller MUST invoke before [`apply_passthrough_env`] so a role-declared
/// override of these vars can still win — load-bearing ordering, do not reorder.
fn apply_tls_bypass_env(cmd: &mut Command, forge_tls_insecure: bool, role: &AgentRole) {
    let bypass = tls_bypass_env_args(forge_tls_insecure);
    if !bypass.is_empty() {
        tracing::info!(
            role = %role.name,
            "injected GIT_SSL_NO_VERIFY+CARGO_NET_GIT_FETCH_WITH_CLI (forge.tls_insecure)"
        );
        for kv in &bypass {
            cmd.arg("--env").arg(kv);
        }
    }
}

/// Pass through declared env vars from orchestratord's own env. Missing
/// vars are logged and skipped — role doesn't get what it wanted. The
/// `AGENTRY_REDIS__URL` var is rewritten via [`rewrite_loopback_redis_url`]
/// and `AGENTRY_MEILI__URL` via [`rewrite_loopback_meili_url`] so
/// `127.0.0.1`-style URLs become container-routable on `agentry-net`.
/// Caller MUST invoke AFTER [`apply_tls_bypass_env`] so role overrides win
/// (per #506 Option B).
///
/// Collision guard: when `role.container_redis_url` is set, the
/// `AGENTRY_REDIS__URL` passthru entry is silently skipped. The override
/// (injected by `apply_redis_endpoint_override`) is the sole source of
/// `AGENTRY_REDIS__URL` for that role so the container receives exactly one
/// value. Callers MUST invoke `apply_redis_endpoint_override` after this
/// function to complete the wiring.
fn apply_passthrough_env(cmd: &mut Command, role: &AgentRole) {
    for var_name in &role.passthru_env {
        // Collision guard: per-role redis endpoint override takes precedence
        // over the passthru rewrite path. Skip the passthru entry so the
        // container does not receive two conflicting AGENTRY_REDIS__URL values.
        if var_name == "AGENTRY_REDIS__URL" && role.container_redis_url.is_some() {
            tracing::debug!(
                role = %role.name,
                "passthru AGENTRY_REDIS__URL skipped: container_redis_url override active"
            );
            continue;
        }
        match std::env::var(var_name) {
            Ok(val) => {
                if var_name == "AGENTRY_REDIS__URL" {
                    match rewrite_loopback_redis_url(&val) {
                        Some(rewritten) => {
                            cmd.arg("--env").arg(format!("{var_name}={rewritten}"));
                        }
                        None => {
                            tracing::warn!(
                                role = %role.name,
                                env = %var_name,
                                "passthru AGENTRY_REDIS__URL parse failed; skipped"
                            );
                        }
                    }
                } else if var_name == "AGENTRY_MEILI__URL" {
                    match rewrite_loopback_meili_url(&val) {
                        Some(rewritten) => {
                            cmd.arg("--env").arg(format!("{var_name}={rewritten}"));
                        }
                        None => {
                            tracing::warn!(
                                role = %role.name,
                                env = %var_name,
                                "passthru AGENTRY_MEILI__URL parse failed; skipped"
                            );
                        }
                    }
                } else {
                    cmd.arg("--env").arg(format!("{var_name}={val}"));
                }
            }
            Err(_) => {
                tracing::warn!(
                    role = %role.name,
                    env = %var_name,
                    "passthru env not set in orchestratord; skipped"
                );
            }
        }
    }
}

/// Pure helper: produce the `AGENTRY_REDIS__URL=<url>` env string for
/// `role.container_redis_url` when set, or `None` when the role uses the
/// default passthru-rewrite path to the state redis.
///
/// The URL is injected verbatim — it MUST already be container-routable
/// (e.g. `redis://agentry-test-redis:6379` on `agentry-net`). No loopback
/// rewrite is applied; the field is for roles that target a distinct redis
/// instance (e.g. the isolated test redis for `reviewer-mechanical-agentry`).
///
/// `pub` so the peer test in `tests/spawner_test.rs` can drive it directly
/// — the arch ban on inline `#[cfg(test)]` items in `src/` forbids
/// embedding the test there. The call-site in `apply_redis_endpoint_override`
/// is a one-liner over this helper's return value (same recipe as
/// [`recon_pass_env_arg`]).
#[must_use]
pub fn role_redis_env_arg(role: &AgentRole) -> Option<String> {
    role.container_redis_url
        .as_ref()
        .map(|url| format!("AGENTRY_REDIS__URL={url}"))
}

/// Inject `AGENTRY_REDIS__URL=<url>` from `role.container_redis_url` when set,
/// bypassing the loopback-rewrite-to-state path used by `apply_passthrough_env`.
///
/// Callers MUST invoke AFTER [`apply_passthrough_env`] (whose collision guard
/// skips the `AGENTRY_REDIS__URL` passthru entry when this override is active)
/// so the container receives exactly one `AGENTRY_REDIS__URL` value.
pub fn apply_redis_endpoint_override(cmd: &mut Command, role: &AgentRole) {
    if let Some(kv) = role_redis_env_arg(role) {
        tracing::info!(
            role = %role.name,
            url = %role.container_redis_url.as_deref().unwrap_or(""),
            "injecting per-role redis endpoint override as AGENTRY_REDIS__URL"
        );
        cmd.arg("--env").arg(kv);
    }
}

/// Universal brief context: every role spawn carries the brief id, kind
/// (snake_case), and base branch on its env via [`brief_env_args`]. The
/// coder's `/usr/local/bin/ship` reads these to drive the validator pipeline;
/// other roles may consume them for diagnostics.
fn apply_brief_env(cmd: &mut Command, brief: &Brief) {
    for kv in brief_env_args(brief) {
        cmd.arg("--env").arg(kv);
    }
}

/// Bind mounts: `-v source:target[:ro]`. When mounts are declared, the role
/// declares a `workspace_mount`, OR the role has `mcp_servers`, disable
/// SELinux label translation — otherwise rootless podman on Fedora/Silverblue
/// can't read host-owned files (EACCES). `:z`/`:Z` mount flags would relabel
/// the SOURCE on the host, which is worse.
///
/// Coder-tooling host binaries (ra-query, dead-pub-check) are
/// operator-installed via `just <tool>-binary`. A missing host binary must
/// NOT block the reviewer-claude or coder-claude spawn — both entrypoints
/// fall back to `command -v <tool>` and skip the corresponding gate.
///
/// `/transcripts` is a critical mount: `stream_claude` tee-writes to it on
/// every `claude -p` call; the [`preflight_transcripts_mount`] `?`
/// propagates a structured `Error::Config` when the host source isn't
/// writable.
///
/// Returns the MCP config temp file guard (`Some` when `role.mcp_servers` is
/// non-empty). The caller MUST hold it alive for the container's lifetime.
fn apply_role_mounts(
    cmd: &mut Command,
    brief: &Brief,
    role: &AgentRole,
) -> Result<Option<tempfile::NamedTempFile>> {
    let role_wants_workspace = role.workspace_mount.is_some();
    if !role.mounts.is_empty() || role_wants_workspace || !role.mcp_servers.is_empty() {
        cmd.arg("--security-opt").arg("label=disable");
    }
    apply_regular_mounts(cmd, brief, role)?;
    // MCP config mount: when the role declares mcp_servers, materialize the
    // claude MCP JSON and bind-mount it read-only at /run/agentry/claude.json
    // (the entrypoint copies it to a writable /root/.claude.json — see
    // apply_mcp_config_mount). The returned guard must stay alive for the
    // container's lifetime.
    apply_mcp_config_mount(cmd, role)
}

/// Iterate `role.mounts` and append each `-v` arg, applying the coder-tool
/// warn-skip and transcripts preflight along the way. Extracted from
/// [`apply_role_mounts`] so the loop body lives at its own complexity level.
fn apply_regular_mounts(cmd: &mut Command, brief: &Brief, role: &AgentRole) -> Result<()> {
    for m in &role.mounts {
        if coder_tool_mount_role_can_warn_skip(role.name.0.as_str())
            && is_coder_tool_mount_target(&m.target)
            && !std::path::Path::new(&m.source).exists()
        {
            let tool = std::path::Path::new(&m.target)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(m.target.as_str());
            tracing::warn!(
                role = %role.name,
                path = %m.source,
                "{} host binary missing at {}; coder gate will be skipped — run 'just {}-binary' on the host",
                tool,
                m.source,
                tool,
            );
            continue;
        }
        if m.target == "/transcripts" {
            preflight_transcripts_mount(&brief.id, role.name.0.as_str(), &m.source)?;
        }
        let spec = if m.readonly {
            format!("{}:{}:ro", m.source, m.target)
        } else {
            format!("{}:{}", m.source, m.target)
        };
        cmd.arg("-v").arg(spec);
    }
    Ok(())
}

/// Workspace mount: when the role declares a `workspace_mount`, bind the
/// brief's host workspace at the declared container path. If the role wants
/// one but the daemon didn't allocate (configuration bug), fail fast rather
/// than silently running without the workspace.
///
/// Recon scratch mount (#1501): whenever a `workspace` was allocated, also
/// bind its `scratch_path` at `/recon:rw`. Same host dir across the recon and
/// write passes, so the recon pass's `ReconDecision` survives into the write
/// pass on the same dispatch.
///
/// If the workspace is a git worktree, its `.git` is a FILE containing a
/// `gitdir:` pointer to `<root>/.clones/.../worktrees/<name>/`. That
/// host-absolute path must resolve INSIDE the container too, or every git
/// operation fails with `fatal: not a git repository` and `set -euo
/// pipefail` kills the script at the first git call. Bind-mount the
/// `.clones/` root at its own host path so the pointer resolves. Read-write
/// because git writes worktree admin files (HEAD, logs/HEAD) on every
/// commit. Contents are public forge objects — no secrets live in the bare
/// clone's config.
///
/// Async because of the `tokio::fs::metadata` `.git` probe — the only
/// reason `build_run_command` is itself async.
async fn apply_workspace_mount(
    cmd: &mut Command,
    role: &AgentRole,
    brief: &Brief,
    workspace: Option<&crate::workspace::BriefWorkspace>,
) -> Result<()> {
    // Per-brief recon scratch (#1501): bind the brief's writable scratch dir
    // at `/recon:rw` whenever a workspace was allocated. `build_run_command`
    // runs once per `run_agent` call, so BOTH the recon and write passes
    // (same host `scratch_path`) get `/recon:rw` automatically — the scratch
    // survives between passes (same host dir) and the recon pass's
    // ReconDecision is readable by the write pass. Single conditional arg
    // append: never `:ro`, no loop. The role's existing `/transcripts:rw`
    // mount (from `role.mounts`, applied in `apply_role_mounts`) is unchanged
    // and already reaches BOTH passes — `LocalPodmanExecutor::dispatch` clones
    // the role per pass and only flips `workspace_mount.readonly`, leaving
    // `role.mounts` (incl. `/transcripts`) intact.
    if let Some(ws) = workspace {
        let recon_spec = format!("{}:/recon", ws.scratch_path.display());
        cmd.arg("-v").arg(recon_spec);
    }

    if let Some(wm) = &role.workspace_mount {
        let ws = workspace.ok_or_else(|| {
            Error::Config(format!(
                "role '{}' declares workspace_mount but no workspace was allocated for brief {}",
                role.name, brief.id
            ))
        })?;
        let spec = if wm.readonly {
            format!("{}:{}:ro", ws.host_path.display(), wm.container_path)
        } else {
            format!("{}:{}", ws.host_path.display(), wm.container_path)
        };
        cmd.arg("-v").arg(spec);
        apply_worktree_clones_mount(cmd, brief, role, &ws.host_path).await;
    }
    Ok(())
}

/// When the workspace's `.git` entry is a FILE (git worktree), bind-mount
/// the bare-clone root so the `gitdir:` pointer inside resolves inside the
/// container. Extracted from [`apply_workspace_mount`] to stay below the
/// complexity wall.
async fn apply_worktree_clones_mount(
    cmd: &mut Command,
    brief: &Brief,
    role: &AgentRole,
    host_path: &std::path::Path,
) {
    let dotgit = host_path.join(".git");
    if tokio::fs::metadata(&dotgit)
        .await
        .map(|m| m.is_file())
        .unwrap_or(false)
    {
        let clones_root = crate::workspace::BriefWorkspace::root().join(".clones");
        if clones_root.exists() {
            let spec = format!("{}:{}", clones_root.display(), clones_root.display());
            cmd.arg("-v").arg(spec);
            tracing::debug!(
                brief = %brief.id,
                role = %role.name,
                clones = %clones_root.display(),
                "bind-mounted bare-clone root for worktree"
            );
        }
    }
}

/// Whether the recon-pass env flag (`AGENTRY_RECON_PASS=1`) is injected for a
/// spawn. `suppress_fsm_events == true` is the recon pass of the coder two-pass
/// recon lifecycle (set by `LocalPodmanExecutor::dispatch`'s `plan_passes` for
/// pass 1); the in-container coder runner branches into recon mode when it
/// observes the env var. `false` (the write pass and every non-recon role) ⇒
/// `None`, so no new env reaches the container and the spawn is byte-identical
/// to the pre-recon path.
///
/// RETURN TYPE: `Option<&'static str>` — the only outcomes are inject-this-one-
/// fixed-pair (`Some("AGENTRY_RECON_PASS=1")`) and inject-nothing (`None`); no
/// richer type is load-bearing. The decision path (`/recon/decision.json`) is a
/// fixed const in the runner (slice 1502/1503), so it is not injected here.
///
/// **pub** so the peer test in `tests/spawner_test.rs` can pin the inject-only-
/// on-the-suppressed-pass contract — `tokio::process::Command` exposes no
/// arg-introspection API, so the testable seam is this pure helper and the
/// `apply_entrypoint` call-site is a one-liner over its return value (same
/// recipe as [`tls_bypass_env_args`]).
#[must_use]
pub fn recon_pass_env_arg(suppress_fsm_events: bool) -> Option<&'static str> {
    if suppress_fsm_events {
        Some("AGENTRY_RECON_PASS=1")
    } else {
        None
    }
}

/// Deliver the inline entrypoint script via the `AGENTRY_SCRIPT` env var
/// and override the image command with a bootstrap that installs `binaries`
/// via the declared package manager and execs the script. Optional
/// `AGENTRY_EXITPOINT` env var carries the role's exitpoint script; the
/// bootstrap traps EXIT to run it after the main script returns.
///
/// On the recon pass of the coder two-pass lifecycle (`suppress_fsm_events`),
/// also inject `AGENTRY_RECON_PASS=1` (see [`recon_pass_env_arg`]) so the
/// in-container coder runner branches into recon mode; on the write pass and
/// every non-recon role no new env is injected and the spawn is byte-identical
/// to the pre-recon path.
fn apply_entrypoint(cmd: &mut Command, role: &AgentRole, suppress_fsm_events: bool) {
    cmd.arg("--env")
        .arg(format!("AGENTRY_SCRIPT={}", role.entrypoint_script));
    if let Some(ep) = &role.exitpoint_script {
        cmd.arg("--env").arg(format!("AGENTRY_EXITPOINT={ep}"));
    }
    if let Some(recon_env) = recon_pass_env_arg(suppress_fsm_events) {
        cmd.arg("--env").arg(recon_env);
    }
    cmd.arg(&role.image);
    let effective_binaries = effective_binaries(role);
    cmd.arg("sh").arg("-c").arg(bootstrap_command(
        role.package_manager,
        &effective_binaries,
        &role.extra_bootstrap,
        !role.mcp_servers.is_empty(),
        role.exitpoint_script.is_some(),
    ));
}

/// Pipe stdio on `cmd`, spawn the container, register it under `brief_id` with
/// an RAII guard, and feed `startup_json` (plus a trailing newline) into the
/// child's stdin before closing it. Returns the live `Child` and the
/// registration guard; the caller MUST keep the guard alive for the duration
/// of the read loop — its `Drop` unregisters the container from the runtime
/// registry, so dropping it early would unregister the still-running agent.
///
/// Extracted from `PodmanSpawner::run_agent` (godobj sweep W12C of #968) so
/// the spawn + register + feed-stdin block is independently readable.
/// Behaviourally identical to the inlined block it replaced.
async fn spawn_and_feed(
    mut cmd: Command,
    startup_json: &str,
    brief_id: BriefId,
    container_name: String,
    workspace_host_path: Option<PathBuf>,
) -> Result<(Child, impl Drop)> {
    cmd.stdin(Stdio::piped());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());

    let mut child: Child = cmd.spawn().map_err(|e| Error::Spawn(e.to_string()))?;

    // Register the running container so the dashboard can address it
    // (kill, workspace-path lookup). The guard's Drop unregisters on
    // every exit path of the caller's scope — including any `?`-bubbled
    // error before `child.wait()` returns.
    let registration = register_running_with_guard(
        brief_id,
        ContainerHandle {
            container_name,
            workspace_path: workspace_host_path,
        },
    );

    // Feed startup bundle to stdin, then close.
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(startup_json.as_bytes()).await?;
        stdin.write_all(b"\n").await?;
        if let Err(e) = stdin.shutdown().await {
            tracing::debug!(error = %e, "stdin shutdown failed (process likely exited)");
        }
    }

    Ok((child, registration))
}

/// Kill-cause attribution for a container that exited carrying no terminal
/// `done` event. Decodes the podman/OS exit code so a signalled death
/// (`128 + N`, e.g. `137 = SIGKILL`) is named and explicitly distinguished
/// from a self-exit. In [`compute_verdict`] this branch is only reached when
/// the spawner did NOT initiate the stop (no wall-clock `timed_out`, no
/// permit violation), so a signalled death here is by definition external —
/// the reaper, a `dev-down`/redeploy sweep, the OOM-killer, or a manual
/// `podman stop/kill`. Recording that, instead of the prior opaque
/// `code=137`, is the instrumentation that makes an external kill legible
/// rather than reading as a mysterious agent crash (2026-05-27..29 incident).
///
/// `pub` for peer-test visibility (`agent_exit_attribution_test`); the arch
/// ban on inline `#[cfg(test)]` in `src/` forces the classifier out here.
/// (per spawner.md ## AgentExitAttribution)
#[derive(Debug, PartialEq, Eq)]
pub enum AgentExitAttribution {
    /// Process terminated by signal `N` (podman exit code `128 + N`). Not a
    /// spawner-initiated stop — an external kill.
    Signalled { signal: i32 },
    /// Process exited on its own with a non-signal code.
    SelfExit { code: i32 },
    /// No exit code was captured for the process.
    Unknown,
}

impl AgentExitAttribution {
    /// Classify a podman/OS exit code. `128 < c < 193` is the Unix
    /// signalled-exit range (`128 + signal`); everything else is a self-exit.
    pub fn classify(exit_code: Option<i32>) -> Self {
        match exit_code {
            Some(c) if c > 128 && c < 128 + 65 => Self::Signalled { signal: c - 128 },
            Some(c) => Self::SelfExit { code: c },
            None => Self::Unknown,
        }
    }

    /// Operator-facing verdict reason for a no-`done`-event exit.
    pub fn reason(&self) -> String {
        match self {
            Self::Signalled { signal } => format!(
                "agent killed by signal {signal} (exit {}) without done event — \
                 not a spawner-initiated stop (no wall-clock timeout, no permit \
                 violation); external kill: reaper, dev-down/redeploy sweep, \
                 OOM-killer, or manual podman stop/kill",
                128 + signal
            ),
            Self::SelfExit { code } => {
                format!("agent exited {code} without done event (self-exit, not signalled)")
            }
            Self::Unknown => "agent exited without done event (no exit code captured)".to_string(),
        }
    }
}

/// Build the team-level `Verdict` from the spawner's observed outcomes.
/// Pure function so the verdict-selection logic is unit-testable without
/// spawning a container.
///
/// `accumulated_findings` are `EventKind::Finding` payloads emitted by the
/// agent during its run. They are only attached to the output when
/// `terminal_event == Some(ReworkNeeded)`; otherwise they're dropped (the
/// agent declared a different terminal outcome and the findings are
/// informational trace data only).
fn compute_verdict(
    brief_id: &BriefId,
    timed_out: bool,
    permit_violation: Option<&str>,
    terminal_event: Option<&orchestrator_types::Event>,
    exit_code: Option<i32>,
    accumulated_findings: Vec<orchestrator_types::ReviewFinding>,
) -> Verdict {
    let (event_verdict, refusal_count, event_cause) = match terminal_event.map(|e| &e.kind) {
        Some(EventKind::Done {
            verdict,
            refusal_count,
            reason,
            ..
        }) => (
            Some(*verdict),
            *refusal_count,
            reason.as_ref().map(|r| r.cause.clone()),
        ),
        _ => (None, 0, None),
    };
    let (kind, reason) = if timed_out {
        (
            VerdictKind::Failed,
            Some("wall-clock budget exceeded".to_string()),
        )
    } else if let Some(r) = permit_violation {
        (VerdictKind::PermitViolation, Some(r.to_string()))
    } else {
        match event_verdict {
            // The `cause:` propagation below applies to ReworkNeeded too
            // (brf_work_1762_v4 RCA): outcome_processing routes a
            // ci-watcher rework by its cause (`infra_ci` /
            // `ci_runner_pending` / `ci_runner_unreachable` vs code-red);
            // dropping the cause here collapsed all of them into one
            // indistinguishable rework class.
            Some(orchestrator_types::EventVerdict::ReworkNeeded) => (
                VerdictKind::ReworkNeeded {
                    findings: accumulated_findings,
                },
                event_cause
                    .filter(|c| !c.is_empty())
                    .map(|c| format!("cause:{c}")),
            ),
            // Propagate the Done event's reason.cause (when present) onto
            // the Verdict.reason free-text field, prefixed with `cause:`
            // for unambiguous parsing by downstream consumers. This is
            // how the daemon detects the coder's `self_review_disagreed`
            // outcome — without the propagation, the cause string is
            // dropped here and the daemon classifies the verdict as a
            // generic team failure (pre-empting the FSM's
            // CoderDisagreed → Walking{OperatorDecision} transition).
            Some(v) => (
                VerdictKind::from(v),
                event_cause
                    .filter(|c| !c.is_empty())
                    .map(|c| format!("cause:{c}")),
            ),
            // Prefix `cause:no_done_event` so downstream routing
            // (INV-JudgeNoDoneEventRespawnOnce) can distinguish 'agent
            // died without delivering judgment' from an agent-declared
            // failure. The attribution prose follows for operator
            // legibility. (per spawner.md ## AgentExitAttribution)
            None => (
                VerdictKind::Failed,
                Some(format!(
                    "cause:no_done_event {}",
                    AgentExitAttribution::classify(exit_code).reason()
                )),
            ),
        }
    };
    let mut v = Verdict::new(brief_id.clone(), kind);
    v.refusal_count = refusal_count;
    if let Some(r) = reason {
        v.with_reason(r)
    } else {
        v
    }
}

/// Append a tool-call entry to the brief's audit stream (independent from the trace).
/// Audit is tamper-evident (append-only) and contains what was asked for, regardless
/// of whether the broker allowed it. Used by dashboards + post-hoc review.
async fn append_audit(
    conn: &mut ConnectionManager,
    brief: &BriefId,
    agent_id: &str,
    tool: &str,
    args: &serde_json::Value,
) -> Result<()> {
    let stream = brief.key_audit();
    let args_str = serde_json::to_string(args)?;
    let _: String = conn
        .xadd(
            &stream,
            "*",
            &[
                ("agent", agent_id),
                ("tool", tool),
                ("args", args_str.as_str()),
            ],
        )
        .await?;
    Ok(())
}

/// Build the `KEY=VALUE` strings injected as universal brief context env
/// vars on every role spawn. Kept as a free function so the kebab-case
/// kind serialization round-trip with `TaskShape`'s serde tag is unit-testable
/// without spawning podman.
///
/// Order: `AGENTRY_BRIEF_ID`, `AGENTRY_BRIEF_KIND`, `AGENTRY_BASE_BRANCH`.
/// `kind` falls back to `feature` (the safe default — `TaskShape::Feature`,
/// which maps to the fullest validator pipeline) when the brief omits it.
/// `base_branch` is read from the JSON payload (`brief.payload.base_branch`)
/// and falls back to `develop`.
fn brief_env_args(brief: &Brief) -> Vec<String> {
    let kind_str = brief
        .kind
        .as_ref()
        .and_then(|k| serde_json::to_value(k).ok())
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_else(|| "feature".to_string());
    let base = brief
        .payload
        .get("base_branch")
        .and_then(|v| v.as_str())
        .unwrap_or("develop");
    vec![
        format!("AGENTRY_BRIEF_ID={}", brief.id.0),
        format!("AGENTRY_BRIEF_KIND={kind_str}"),
        format!("AGENTRY_BASE_BRANCH={base}"),
    ]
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

/// The redis endpoint sccache routes compile artifacts to from inside a
/// podman container on the `agentry-net` bridge (issue #590).
///
/// sccache ALWAYS uses the dedicated agentry-net sccache backend, addressed
/// by container name — `agentry-sccache-redis` (allkeys-lru, 2gb). This is
/// decoupled from the state redis (`agentry-dev-redis`, noeviction, 4gb) so
/// sccache blobs can never OOM the state store.
///
/// `pub` so the peer tests in `tests/spawner_test.rs` can drive it
/// directly — the arch ban on inline `#[cfg(test)]` items in `src/`
/// forbids the embedded-tests alternative.
#[must_use]
pub fn container_redis_endpoint() -> String {
    "redis://agentry-sccache-redis:6379".to_string()
}

/// The `KEY=VALUE` env strings the spawner injects (ahead of
/// `role.passthru_env`) when the configured forge serves a self-signed TLS
/// cert. Driven purely by the resolved `forge_tls_insecure` bool
/// (`cfg.forge.tls_insecure`) — the spawner is a script and holds NO forge
/// identity; whether a forge is self-signed is owned by `ForgeConfig`.
///
/// `pub` so the peer tests in `tests/spawner_test.rs` can drive it directly —
/// the arch ban on inline `#[cfg(test)]` items in `src/` forbids the
/// embedded-tests alternative.
#[must_use]
pub fn tls_bypass_env_args(forge_tls_insecure: bool) -> Vec<String> {
    if forge_tls_insecure {
        vec![
            "GIT_SSL_NO_VERIFY=1".into(),
            "CARGO_NET_GIT_FETCH_WITH_CLI=true".into(),
        ]
    } else {
        Vec::new()
    }
}

/// Container image for the per-brief ra-query MCP sidecar (#1530 EPIC).
/// Mirrors the fleet toolchain (`rust:1.96`) so the host-built `ra-query`
/// binary's glibc matches the image — the binary is bind-mounted, not
/// compiled in.
const RA_QUERY_SIDECAR_IMAGE: &str = "docker.io/library/rust:1.96";

/// Port `ra-query mcp --transport http` binds inside the sidecar. The coder
/// container reaches it by container name on `agentry-net`; the daemon
/// (host-resident, cannot resolve agentry-net names) probes readiness via a
/// host-published ephemeral port (`-p 127.0.0.1::9000`).
const RA_QUERY_SIDECAR_PORT: u16 = 9000;

/// Deterministic per-brief sidecar container name. The coder resolves the
/// sidecar by this name (it is the host of the injected MCP url); the guard's
/// Drop kills it by the same name. The `agentry-raq-` prefix is distinct from
/// the agent container (`agentry-<agent_id>`) so the two name spaces never
/// collide.
fn ra_query_sidecar_name(brief_id: &BriefId) -> String {
    format!("agentry-raq-{}", brief_id.0)
}

/// The container-name url the coder uses to reach its per-brief ra-query
/// sidecar over `agentry-net`. Distinct from the host probe addr (which the
/// daemon uses for readiness) — the coder is *inside* the network.
fn ra_query_sidecar_url(brief_id: &BriefId) -> String {
    format!(
        "http://{}:{RA_QUERY_SIDECAR_PORT}",
        ra_query_sidecar_name(brief_id)
    )
}

/// Resolve the host path of the `ra-query` binary bind-mounted into the
/// sidecar: `${HOME}/.local/bin/ra-query` (built for the rust:1.96 image's
/// glibc by `just ra-query-binary`). Errors if `$HOME` is unset so a
/// misconfigured environment surfaces loudly rather than mounting a bogus path.
fn ra_query_host_binary_path() -> Result<String> {
    let home = std::env::var("HOME")
        .map_err(|_| Error::Spawn("HOME unset — cannot locate ra-query host binary".into()))?;
    Ok(format!("{home}/.local/bin/ra-query"))
}

/// True when `role` declares at least one remote (url-form) MCP server — the
/// trigger for spawning a per-brief ra-query sidecar. A role with only stdio
/// (command-form) servers needs no sidecar and spawns none, so the feature is
/// DORMANT until a seed wires the url-form ra-query entry (#1530 Slice F).
///
/// `pub` so the peer tests in `tests/spawner_test.rs` can drive it directly —
/// the arch ban on inline `#[cfg(test)]` items in `src/` forbids the
/// embedded-tests alternative.
#[must_use]
pub fn role_has_remote_mcp(role: &AgentRole) -> bool {
    role.mcp_servers.iter().any(|s| s.url.is_some())
}

/// Rewrite every remote (url-form) MCP entry's `url` to point at this brief's
/// sidecar, leaving stdio (command-form) entries untouched. Consumes and
/// returns `role` so the caller threads the rewritten value forward — the seed
/// url is a placeholder; the real per-brief sidecar url is only known once the
/// sidecar is spawned.
///
/// `pub` so the peer tests in `tests/spawner_test.rs` can drive it directly —
/// the arch ban on inline `#[cfg(test)]` items in `src/` forbids the
/// embedded-tests alternative.
#[must_use]
pub fn inject_sidecar_url(mut role: AgentRole, url: &str) -> AgentRole {
    for server in &mut role.mcp_servers {
        if server.url.is_some() {
            server.url = Some(url.to_string());
        }
    }
    role
}

/// RAII guard that kills the per-brief ra-query sidecar on drop. The container
/// runs `--rm`, so `podman kill` both stops and removes it. Drop is
/// best-effort and synchronous (blocking `podman kill`): a leaked sidecar is
/// bounded by the brief's own wall-clock reaper, but the guard makes the
/// common path deterministic.
pub struct RaQuerySidecarGuard {
    name: String,
}

impl RaQuerySidecarGuard {
    /// The sidecar container name this guard owns (test-visible).
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl Drop for RaQuerySidecarGuard {
    fn drop(&mut self) {
        // Best-effort, blocking — Drop is sync; `--rm` removes on kill.
        let _ = std::process::Command::new("podman")
            .arg("kill")
            .arg(&self.name)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

/// The `podman` argv (everything after the leading `podman`) for the ra-query
/// sidecar. Pure + `pub` so the peer test in `tests/spawner_test.rs` pins the
/// two rootless-podman-on-Fedora load-bearing flags — a `tokio::process::Command`
/// exposes no argv introspection, so these can only be asserted on a returned
/// `Vec`. Both were runtime-only bugs the reviewer's compile-gate could not catch
/// (the sidecar shipped dormant); a smoke run surfaced them:
///
/// * **Ephemeral host port uses podman's EMPTY-host-port form** —
///   `127.0.0.1::PORT`. A literal `0` (`127.0.0.1:0:PORT`) is REJECTED by podman
///   (`port numbers must be between 1 and 65535 (inclusive), got 0`) and the
///   container never starts.
/// * **`--security-opt label=disable`** — rootless podman on Fedora/Silverblue
///   cannot read the host-owned `:ro` `/workspace` without it (SELinux denies
///   `chdir` with EACCES and ra-query exits). This mirrors `apply_role_mounts`,
///   which disables label translation for every mounted agentry container; the
///   sidecar carries mounts and must do the same. `:z`/`:Z` is wrong here — it
///   would relabel the shared host workspace.
#[must_use]
pub fn ra_query_sidecar_run_args(
    name: &str,
    workspace_spec: &str,
    binary_spec: &str,
) -> Vec<String> {
    vec![
        "run".into(),
        "-d".into(),
        "--rm".into(),
        "--network=agentry-net".into(),
        "--security-opt".into(),
        "label=disable".into(),
        "--name".into(),
        name.into(),
        "-p".into(),
        format!("127.0.0.1::{RA_QUERY_SIDECAR_PORT}"),
        "-v".into(),
        workspace_spec.into(),
        "-v".into(),
        binary_spec.into(),
        RA_QUERY_SIDECAR_IMAGE.into(),
        "ra-query".into(),
        "mcp".into(),
        "--transport".into(),
        "http".into(),
        "--workspace".into(),
        "/workspace".into(),
        "--bind".into(),
        format!("0.0.0.0:{RA_QUERY_SIDECAR_PORT}"),
    ]
}

/// Spawn the per-brief ra-query MCP sidecar on `agentry-net` and block until it
/// accepts connections. Returns the [`RaQuerySidecarGuard`] (kills it on drop)
/// and the **container-name url** the coder uses to reach it.
///
/// Topology: the sidecar serves `ra-query mcp --transport http` on
/// `0.0.0.0:9000` inside the container. The coder reaches it by container name
/// (`http://agentry-raq-<id>:9000`). The daemon is host-resident and cannot
/// resolve agentry-net container names, so readiness is probed via a
/// host-published ephemeral port (`-p 127.0.0.1::9000` → `podman port`).
///
/// The workspace is mounted `:ro` at `/workspace` (ra-query only reads); the
/// host `~/.local/bin/ra-query` binary is mounted `:ro` at
/// `/usr/local/bin/ra-query`.
///
/// `pub` so the peer tests in `tests/spawner_test.rs` can drive it directly —
/// the arch ban on inline `#[cfg(test)]` items in `src/` forbids the
/// embedded-tests alternative.
pub async fn spawn_ra_query_sidecar(
    brief_id: &BriefId,
    workspace_host_path: &Path,
) -> Result<(RaQuerySidecarGuard, String)> {
    let name = ra_query_sidecar_name(brief_id);
    let workspace_spec = format!("{}:/workspace:ro", workspace_host_path.display());
    let binary_spec = format!(
        "{}:/usr/local/bin/ra-query:ro",
        ra_query_host_binary_path()?
    );
    let args = ra_query_sidecar_run_args(&name, &workspace_spec, &binary_spec);
    let status = Command::new("podman")
        .args(&args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .map_err(|e| Error::Spawn(format!("ra-query sidecar `podman run` failed: {e}")))?;
    if !status.success() {
        return Err(Error::Spawn(format!(
            "ra-query sidecar `podman run` exited {status} for {name}"
        )));
    }

    // Guard now owns teardown — if the readiness probe errors below, dropping
    // it kills the just-started container instead of leaking it.
    let guard = RaQuerySidecarGuard { name: name.clone() };
    let probe_addr = sidecar_host_probe_addr(&name).await?;
    await_sidecar_ready(&probe_addr).await?;
    Ok((guard, ra_query_sidecar_url(brief_id)))
}

/// Resolve the host-published address (`127.0.0.1:<ephemeral>`) podman mapped
/// the sidecar's port to, via `podman port <name> 9000`. The daemon connects
/// here to probe readiness; it cannot reach the in-network `0.0.0.0:9000`.
async fn sidecar_host_probe_addr(name: &str) -> Result<String> {
    let out = Command::new("podman")
        .arg("port")
        .arg(name)
        .arg(RA_QUERY_SIDECAR_PORT.to_string())
        .output()
        .await
        .map_err(|e| Error::Spawn(format!("ra-query sidecar `podman port` failed: {e}")))?;
    if !out.status.success() {
        return Err(Error::Spawn(format!(
            "ra-query sidecar `podman port {name}` exited {}",
            out.status
        )));
    }
    // `podman port` prints `<host>:<ephemeral>`, one mapping per line. Take the
    // first non-empty line and normalise a `0.0.0.0` host to loopback for the
    // daemon's connect (the publish spec bound 127.0.0.1).
    let mapping = String::from_utf8_lossy(&out.stdout);
    let first = mapping
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .ok_or_else(|| Error::Spawn(format!("ra-query sidecar `podman port {name}` empty")))?;
    Ok(first.replace("0.0.0.0", "127.0.0.1"))
}

/// Block until the sidecar accepts a TCP connection on `addr`, or error after
/// a bounded wait. A successful connect is a sufficient liveness signal for the
/// coder's first MCP call (the MCP client retries the handshake). Bounded at
/// 60 × 500ms = 30s — a cold `rust:1.96` start plus ra-query boot.
async fn await_sidecar_ready(addr: &str) -> Result<()> {
    const ATTEMPTS: u32 = 60;
    const INTERVAL: Duration = Duration::from_millis(500);
    for _ in 0..ATTEMPTS {
        if tokio::net::TcpStream::connect(addr).await.is_ok() {
            return Ok(());
        }
        tokio::time::sleep(INTERVAL).await;
    }
    let waited_secs = u64::from(ATTEMPTS) * (INTERVAL.as_millis() as u64) / 1000;
    Err(Error::Spawn(format!(
        "ra-query sidecar not ready at {addr} after {waited_secs}s"
    )))
}

/// Roles whose coder-tooling bind-mounts (ra-query, dead-pub-check, ship) may
/// be silently skipped when the host binary is missing. The reviewer pre-pass,
/// the coder's pre-commit dead-pub gate, and (since brief 1 of #134) the
/// dead-pub-check binary itself all degrade gracefully via `command -v`;
/// for other roles a missing source must surface as a spawn error.
fn coder_tool_mount_role_can_warn_skip(role_name: &str) -> bool {
    matches!(
        role_name,
        "reviewer-claude-agentry"
            | "coder-claude-agentry"
            | "auditor-claude-agentry"
            | "archaeologist-claude-agentry"
            | "planner-claude-agentry"
            | "verifier-claude-agentry"
            | "ac-verifier-claude-agentry"
            | "ac-verifier-gemini-agentry"
            | "ac-verifier-grok-agentry"
    )
}

/// Coder-tooling mount targets that may be warn-skipped when the host
/// binary is missing. Adding a new tool mount means listing it here AND
/// adding the matching `command -v` guard in the role's bash script.
fn is_coder_tool_mount_target(target: &str) -> bool {
    matches!(
        target,
        "/usr/local/bin/ra-query"
            | "/usr/local/bin/dead-pub-check"
            | "/usr/local/bin/ship"
            | "/usr/local/bin/rtk"
    )
}

/// Host-side preflight for the `/transcripts` bind mount.
///
/// Test-touches a uniquely-named sentinel inside `source` and unlinks it
/// (via `tempfile`'s `Drop`). Any IO error (EACCES, EROFS, ENOENT-on-create,
/// ENOTDIR, …) is reported as `Error::Config` with explicit operator
/// instructions — mirroring the structured-error shape of the
/// `workspace_mount` fail-fast (rather than the warn-only `ra-query` pattern,
/// which would mask the failure). `stream_claude` tees every `claude -p`
/// invocation through this directory; if it isn't writable by the
/// rootless-podman container UID, every brief silently exits 2.
///
/// The sentinel name is per-probe-unique (random suffix from `tempfile_in`),
/// so concurrent same-source mounts never collide on a fixed path (#703):
/// two roles probing the same `/transcripts` source get distinct temp files,
/// eliminating the cross-role ENOENT race a shared `.spawner-preflight` name
/// caused. `pub` so the peer test crate can drive it directly.
pub fn preflight_transcripts_mount(
    brief_id: &BriefId,
    role_name: &str,
    source: &str,
) -> Result<()> {
    let probe = tempfile::Builder::new()
        .prefix(".spawner-preflight-")
        .tempfile_in(source)
        .map(|_tmp| ());
    match probe {
        Ok(()) => Ok(()),
        Err(e) => Err(Error::Config(format!(
            "brief {brief_id} role '{role_name}': /transcripts mount source '{source}' is not writable (errno {errno}: {e}). \
             Fix on host: mkdir -p {source} && sudo chown $USER {source}",
            errno = e.raw_os_error().unwrap_or(0),
        ))),
    }
}

/// Render `role.mcp_servers` into the JSON content that `claude` expects at
/// `/root/.claude.json` inside the container.
///
/// The claude CLI reads MCP server configuration from `~/.claude.json`
/// (container-side: `/root/.claude.json`) as:
///
/// ```json
/// {"mcpServers": {"<name>": {"command": "...", "args": [...], "env": {...}}}}
/// ```
///
/// For a **stdio** entry (`command` set, `url` absent) the rendered object is
/// `{"command","args","env"}`. For a **remote** entry (`url` set, `command`
/// absent) the rendered object is `{"type":"http","url"[,"alwaysLoad"]}`.
///
/// Returns `Ok(None)` when `servers` is empty — the caller emits no mount.
/// Returns `Ok(Some(json))` when at least one server is declared. The
/// `BTreeMap` on [`McpServer::env`] ensures deterministic field ordering so
/// identical role definitions produce byte-identical on-disk config files
/// across spawns (registry.md § McpServer).
///
/// `pub` so the peer test in `tests/spawner_mcp_config_test.rs` can drive it
/// directly; the arch ban on inline `#[cfg(test)]` items in `src/` forbids
/// the embedded-tests alternative.
pub fn materialize_mcp_config(servers: &[McpServer]) -> serde_json::Result<Option<String>> {
    if servers.is_empty() {
        return Ok(None);
    }
    // Outer map: name → entry. BTreeMap preserves insertion order from the
    // slice (servers are Vec-ordered by the role author). Inner env is already
    // BTreeMap so per-entry ordering is deterministic.
    let mut mcp_servers = serde_json::Map::new();
    for s in servers {
        let entry = if let Some(url) = &s.url {
            // Remote HTTP form: {"type":"http","url"[,"alwaysLoad"]}
            if s.always_load == Some(true) {
                serde_json::json!({ "type": "http", "url": url, "alwaysLoad": true })
            } else {
                serde_json::json!({ "type": "http", "url": url })
            }
        } else {
            // Stdio form: {"command","args","env"}
            serde_json::json!({
                "command": s.command.as_deref().unwrap_or(""),
                "args": s.args,
                "env": s.env,
            })
        };
        mcp_servers.insert(s.name.clone(), entry);
    }
    let doc = serde_json::json!({ "mcpServers": mcp_servers });
    serde_json::to_string(&doc).map(Some)
}

/// Write the materialized MCP config to a per-spawn host temp file and add a
/// read-only bind-mount of it at `/run/agentry/claude.json` in the container.
/// The generated entrypoint ([`bootstrap_command`]) copies it to a WRITABLE
/// `/root/.claude.json` before claude runs. claude rewrites `~/.claude.json`
/// at startup via temp-file-plus-`rename(2)`; `rename` onto a bind-mount
/// point fails (`EBUSY`/`EXDEV`), so a read-only mount placed AT
/// `/root/.claude.json` hangs headless claude with a 0-byte transcript. The
/// side-path-plus-copy keeps the source immutable while giving claude a real
/// writable file to replace.
///
/// Returns the [`tempfile::NamedTempFile`] guard; the CALLER must hold it
/// alive for the full container lifetime — dropping it unlinks the file
/// before the container has read it. Loop error-shape: short-circuit on
/// serialization failure (the only error mode) via `?`.
///
/// File-private — consumed only by `apply_role_mounts`. The temp file
/// lifetime contract is the load-bearing detail; callers outside the
/// spawn path should call [`materialize_mcp_config`] directly.
fn apply_mcp_config_mount(
    cmd: &mut Command,
    role: &AgentRole,
) -> Result<Option<tempfile::NamedTempFile>> {
    if role.mcp_servers.is_empty() {
        return Ok(None);
    }
    let Some(json) = materialize_mcp_config(&role.mcp_servers).map_err(|e| {
        Error::Config(format!(
            "MCP config serialization for role '{}': {e}",
            role.name
        ))
    })?
    else {
        // materialize_mcp_config returns None only when servers is empty,
        // and that case is guarded above — this branch is unreachable.
        return Ok(None);
    };
    let tmp = tempfile::Builder::new()
        .prefix("agentry-mcp-")
        .suffix(".json")
        .tempfile()
        .map_err(|e| Error::Config(format!("MCP config tempfile for role '{}': {e}", role.name)))?;
    std::fs::write(tmp.path(), json.as_bytes())
        .map_err(|e| Error::Config(format!("MCP config write for role '{}': {e}", role.name)))?;
    let spec = format!("{}:/run/agentry/claude.json:ro", tmp.path().display());
    cmd.arg("-v").arg(spec);
    tracing::debug!(
        role = %role.name,
        servers = role.mcp_servers.len(),
        path = %tmp.path().display(),
        "bind-mounted MCP config at /run/agentry/claude.json (entrypoint copies to writable /root/.claude.json)"
    );
    Ok(Some(tmp))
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

/// Slice I/2c — append the matching section's `tool_packs` from `profile`
/// onto `role.tool_packs`, deduplicating against entries already declared
/// by the role. Augmentation applies to roles whose name begins with
/// `coder-` (selects `profile.coder`) or `reviewer-` (selects
/// `profile.reviewer`); all other roles (and the no-profile path, and the
/// empty-section path) return `Cow::Borrowed(role)` so no clone is
/// performed.
///
/// This helper is kept pure so the peer test suite can exercise it
/// directly without standing up a `RunAgentCtx`.
#[must_use]
pub fn augment_role_with_profile<'a>(
    role: &'a AgentRole,
    profile: Option<&Profile>,
) -> Cow<'a, AgentRole> {
    let Some(profile) = profile else {
        return Cow::Borrowed(role);
    };
    let extra_packs: &[String] = if role.name.0.starts_with("coder-") {
        &profile.coder.tool_packs
    } else if role.name.0.starts_with("reviewer-") {
        &profile.reviewer.tool_packs
    } else {
        return Cow::Borrowed(role);
    };
    if extra_packs.is_empty() {
        return Cow::Borrowed(role);
    }
    let mut role_clone = role.clone();
    for pack in extra_packs {
        if !role_clone.tool_packs.contains(pack) {
            role_clone.tool_packs.push(pack.clone());
        }
    }
    if role_clone.tool_packs == role.tool_packs {
        return Cow::Borrowed(role);
    }
    Cow::Owned(role_clone)
}

/// Resolve and merge tool packs for a role. Fetches each pack named in
/// `role.tool_packs` from Redis (latest seeded version) and applies
/// [`merge_role_with_packs`]. If `role.tool_packs` is empty, returns the role
/// cloned unchanged (cheap fast path).
///
/// Errors propagate from the fetch — a missing pack reference is a daemon
/// misconfiguration and fails the brief at spawn time rather than silently
/// dropping the role's tool requirements.
///
/// # Latest-version transient
///
/// "Latest seeded version" is computed by scanning [`redis_io::list_packs`]
/// and picking the highest `version` for each requested name. This is a
/// known transient: slice I/2's profile-driven roles will pin
/// `(name, version)` pairs in `profile.toml` so a pack update doesn't
/// silently change role behavior.
pub async fn resolve_role_with_packs(
    role: &AgentRole,
    conn: &mut ConnectionManager,
) -> Result<AgentRole> {
    if role.tool_packs.is_empty() {
        return Ok(role.clone());
    }

    let registry = redis_io::list_packs(conn).await?;
    let mut packs: Vec<orchestrator_types::ToolPack> = Vec::with_capacity(role.tool_packs.len());
    for name in &role.tool_packs {
        let latest = registry
            .iter()
            .filter(|(n, _)| n == name)
            .map(|(_, v)| *v)
            .max()
            .ok_or_else(|| Error::NotFound {
                kind: "tool_pack",
                key: name.clone(),
            })?;
        let pack = redis_io::fetch_pack(conn, name, latest).await?;
        packs.push(pack);
    }

    Ok(merge_role_with_packs(role, &packs))
}

/// Build the container entrypoint script: package install, role
/// `extra_bootstrap` lines, optional MCP-config copy, then the `exec` of the
/// role's `$AGENTRY_SCRIPT` (and optional `$AGENTRY_EXITPOINT`).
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
) -> String {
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
    let mut script = String::from("set -e\n");
    script.push_str(&install);
    script.push('\n');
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
