//! Spawn provisioning for [`super::PodmanSpawner::run_agent`] — phase 1
//! preflight (permit verify, SHA freshness, profile augment, tool-pack
//! resolution), bundle prep (startup JSON), spawn announcement, and the
//! spawn + register + feed-stdin block.
//!
//! Mechanically relocated from the spawner module root (#1949 S1-S3);
//! behaviourally identical to the bytes it replaced.

use super::{check_container_sha_freshness, AgentStartup};
use crate::lifecycle_ports::TraceWriter;
use crate::lifecycle_redis::RedisTraceWriter;
use crate::permit as permit_mod;
use crate::workspace::BriefWorkspace;
use ed25519_dalek::VerifyingKey;
use orchestrator_infra::runtime_registry::{register_running_with_guard, ContainerHandle};
use orchestrator_infra::{redis_io, Error, Result};
use orchestrator_types::{
    lifecycle::{BriefState, Reason},
    merge_role_with_packs, AgentRole, Brief, BriefId, Event, EventKind, Profile, WorkPermit,
};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use std::borrow::Cow;
use std::path::PathBuf;
use std::process::Stdio;
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, Command};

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
pub(super) fn prepare_startup_json(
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
pub(super) async fn preflight(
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
pub(super) async fn announce_spawn(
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
pub(super) async fn spawn_and_feed(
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
