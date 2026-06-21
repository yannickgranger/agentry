//! LocalPodman adapter for the Executor port (RFC #722).
//!
//! Implements [`crate::executor::Executor`] for the rootless-Podman substrate.
//! It currently WRAPS [`crate::spawner::PodmanSpawner::run_agent`] for
//! spawn/run and realises the abort signal by resolving the brief's container
//! name from [`orchestrator_infra::runtime_registry::registered_container_name`]
//! and delivering a SIGTERM through the podman adapter
//! ([`execution_podman::terminate_container`]) — so the adapter holds no
//! podman literal of its own. `run_agent` is implemented inline at lines 95 and 119.

use crate::spawner::Spawner;
use ed25519_dalek::VerifyingKey;
use futures::FutureExt;
use redis::aio::ConnectionManager;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex;

/// The rootless-Podman adapter implementing the [`crate::executor::Executor`]
/// port. Owns its own Redis connection (so the port carries no
/// `&mut ConnectionManager`), the daemon's verifying key for the spawner's
/// permit check, and an in-process registry of terminal outcomes keyed by
/// agent id.
#[derive(Clone)]
pub struct LocalPodmanExecutor {
    conn: ConnectionManager,
    verifying_key: VerifyingKey,
    outcomes: Arc<Mutex<HashMap<String, orchestrator_types::RunOutcome>>>,
    /// The container-lifecycle spawner each pass delegates to. Defaults to
    /// the production `PodmanSpawner`; `with_spawner` injects an alternative
    /// (the two-pass recon behavior test injects a recording double).
    spawner: Arc<dyn Spawner>,
    /// Host workspace root, threaded in from the daemon composition root
    /// (`cfg.workspace.workspace_root`). The adapter derives each brief's
    /// `BriefWorkspace` and the bare-clone `.clones` mount path from this
    /// value instead of reading `orchestrator-runtime`'s process-global
    /// `workspace::root()` (RFC-provisioning §11 back-dep inversion).
    workspace_root: PathBuf,
    /// Injected per-use trace-writer constructor (see
    /// [`crate::spawner::TraceWriterFactory`]). The adapter holds only this
    /// `Fn`, never the concrete `RedisTraceWriter`, so it can move to
    /// `execution-podman` without a back-dep on `orchestrator-runtime`.
    trace_writer_factory: crate::spawner::TraceWriterFactory,
}

impl LocalPodmanExecutor {
    #[must_use]
    pub fn new(
        conn: ConnectionManager,
        verifying_key: VerifyingKey,
        workspace_root: PathBuf,
        trace_writer_factory: crate::spawner::TraceWriterFactory,
    ) -> Self {
        Self {
            conn,
            verifying_key,
            outcomes: Arc::new(Mutex::new(HashMap::new())),
            spawner: Arc::new(crate::spawner::PodmanSpawner::new()),
            workspace_root,
            trace_writer_factory,
        }
    }

    /// Test/composition constructor that injects an alternative `Spawner` —
    /// the two-pass recon behavior test injects a recording spawner to pin
    /// the per-pass `:ro`/`:rw` + `recon_pass` wiring.
    #[must_use]
    pub fn with_spawner(
        conn: ConnectionManager,
        verifying_key: VerifyingKey,
        spawner: Arc<dyn Spawner>,
        workspace_root: PathBuf,
        trace_writer_factory: crate::spawner::TraceWriterFactory,
    ) -> Self {
        Self {
            conn,
            verifying_key,
            outcomes: Arc::new(Mutex::new(HashMap::new())),
            spawner,
            workspace_root,
            trace_writer_factory,
        }
    }

    /// One pass of the two-pass recon lifecycle — the per-pass body extracted
    /// from `dispatch` so the latter stays under the cognitive-complexity
    /// ceiling. Clones the role for the per-pass `:ro`/`:rw` flag, builds the
    /// per-brief projector + `RunAgentCtx`, runs the agent, and — for the recon
    /// pass — applies the recon decision gate. `Block` stops the pass loop (the
    /// gate surfaced a terminal ReworkNeeded); `Proceed` carries the outcome.
    async fn run_pass(
        &self,
        spec: &orchestrator_types::RoleSpec,
        role: &orchestrator_types::AgentRole,
        pass: &PassPlan,
        ws: Option<&crate::workspace::BriefWorkspace>,
        conn: &mut ConnectionManager,
    ) -> orchestrator_infra::Result<PassControl> {
        // Per-pass role: only the workspace mount's `:ro` flag differs between
        // recon and write passes. Clone so the fetched role is untouched.
        let mut pass_role = role.clone();
        if let Some(wm) = pass_role.workspace_mount.as_mut() {
            wm.readonly = pass.workspace_readonly;
        }
        let ctx = crate::spawner::RunAgentCtx {
            brief: &spec.brief,
            role: &pass_role,
            permit: &spec.permit,
            verifying_key: &self.verifying_key,
            team_context: &spec.team_context,
            trace_writer_factory: &self.trace_writer_factory,
            workspace: ws,
            workspace_source: spec.workspace_source.as_ref(),
            workspace_root: &self.workspace_root,
            profile: spec.profile.as_ref(),
            default_forge_host: spec.default_forge_host.as_deref(),
            forge_tls_insecure: spec.forge_tls_insecure,
            default_cluster_window_seconds: spec.default_cluster_window_seconds,
            recon_pass: pass.recon_pass,
        };
        let pass_outcome = self.spawner.run_agent(ctx, conn).await?;
        // The recon pass (the unique suppressed pass) gates the write pass.
        if pass.recon_pass {
            let blocker_count = count_blocker_findings_in_messages(&spec.team_context.messages);
            if let Some(blocked) = recon_gate_outcome(
                &spec.brief.id,
                &role.name.0,
                &spec.permit.agent_id,
                &pass_outcome.handle.container_name,
                ws,
                blocker_count,
                conn,
                &self.trace_writer_factory,
            )
            .await
            {
                return Ok(PassControl::Block(blocked));
            }
        }
        Ok(PassControl::Proceed(pass_outcome))
    }

    /// Reconcile the role's declared members (RFC-declarative-workloads §6/§8):
    /// render the per-brief `Batch`, spawn each declared member member as a
    /// container (`container_run_args`) on `agentry-net`, await its declared
    /// readiness probe, and point the coder's remote-MCP entries at the (single)
    /// member's deterministic address. Returns the RAII guards — held by
    /// `dispatch` for the brief's lifetime, dropping them tears the members down —
    /// and the role with its remote-MCP url(s) resolved.
    ///
    /// Supersedes the imperative ra-query path: existence is declared
    /// (`role.members`), shape is declared (the member `ContainerSpec`), the image
    /// is baked (`agentry-ra-query`), and the coder reaches the member at a
    /// deterministic name — no `role_has_remote_mcp` inference, no
    /// `spawn_ra_query_member` hardcoded argv, no `inject_member_url` placeholder
    /// rewrite. A role with no declared member early-returns `(vec![], role)` and
    /// spawns nothing. Spawn/readiness failure surfaces as the `Err` the caller maps
    /// to a budget-neutral InfraBlocker terminal.
    async fn reconcile_members(
        &self,
        role: orchestrator_types::AgentRole,
        brief: &orchestrator_types::Brief,
        ws: Option<&crate::workspace::BriefWorkspace>,
        workspace_source: Option<&provisioning_model::VolumeSource>,
    ) -> orchestrator_infra::Result<(
        Vec<crate::spawner::MemberGuard>,
        orchestrator_types::AgentRole,
    )> {
        if role.members.is_empty() {
            return Ok((Vec::new(), role));
        }
        // The workspace volume is the DECLARED source the composition root
        // resolved (`RoleSpec.workspace_source` — a portable `GitClone` for a
        // repo-backed brief). `render` places it; the podman backend realises it
        // below by binding the per-brief host worktree (`ws.host_path`).
        let provisioning_model::Workload::Batch(batch) =
            provisioning::render(&role, brief, workspace_source.cloned())
        else {
            return Err(orchestrator_infra::Error::Spawn(
                "render did not produce a Batch workload for a per-brief role".into(),
            ));
        };
        // The non-primary members — every member except the one the daemon talks to.
        // (The realization dissolve to one uniform member loop is a later slice; here the
        // declared-member spawn path reads the renamed shape.)
        let mut guards = Vec::new();
        let mut coder_url: Option<String> = None;
        let non_primary = batch
            .members()
            .iter()
            .filter(|m| m.name() != batch.primary());
        for (idx, member) in non_primary.enumerate() {
            let name = crate::spawner::member_container_name(&brief.id, idx);
            let mounts =
                resolve_member_mounts(member, batch.volumes(), ws.map(|w| w.host_path.as_path()))?;
            let label = crate::spawner::brief_label(&brief.id.0);
            let args = execution_podman::container_run_args(member, &name, &label, &mounts);
            let port = member.ports().first().copied().ok_or_else(|| {
                orchestrator_infra::Error::Spawn(format!(
                    "declared member {name} exposes no port to reach it by"
                ))
            })?;
            let probe = member.container_probes().first();
            let guard = crate::spawner::spawn_member(&name, &args, port, probe).await?;
            guards.push(guard);
            // The single url-form MCP entry maps to the unit's member (the coder
            // declares one of each); the first member supplies the coder's url.
            if coder_url.is_none() {
                let path = match probe {
                    Some(provisioning_model::ContainerProbe::Http { path, .. }) => path.as_str(),
                    _ => "",
                };
                coder_url = Some(crate::spawner::member_mcp_url(&name, port, path));
            }
        }
        let role = match coder_url {
            Some(url) => crate::spawner::point_remote_mcp_at(role, &url),
            None => role,
        };
        Ok((guards, role))
    }
}

/// Resolve a declared member's `VolumeMount`s into `-v host:container[:ro]` podman
/// specs by looking each mounted volume up in the unit's declared `volumes` and
/// realising its source. The podman backend realises the workspace volume by
/// binding the per-brief host worktree (`workspace_host_path`): a declared
/// `GitClone` (the portable form a cluster backend clones natively) and a
/// `HostBind` (the legacy podman-local form) both realise to that same host
/// clone here. Other sources are not realisable on the single-host podman backend
/// and surface loudly. File-private — the realisation detail of
/// [`LocalPodmanExecutor::reconcile_members`].
fn resolve_member_mounts(
    member: &provisioning_model::ContainerSpec,
    volumes: &[provisioning_model::Volume],
    workspace_host_path: Option<&std::path::Path>,
) -> orchestrator_infra::Result<Vec<String>> {
    let mut specs = Vec::with_capacity(member.volume_mounts().len());
    for vm in member.volume_mounts() {
        let volume = volumes
            .iter()
            .find(|v| v.name == vm.volume)
            .ok_or_else(|| {
                orchestrator_infra::Error::Spawn(format!(
                    "declared member mounts volume {:?} not declared in the unit",
                    vm.volume
                ))
            })?;
        let host_path = match &volume.source {
            // The declared workspace clone — realised by binding the host
            // worktree the daemon allocated for this brief. `GitClone` is the
            // portable declaration; on the single-host podman backend it resolves
            // to the same host bind a `HostBind` would.
            provisioning_model::VolumeSource::GitClone { .. } => workspace_host_path
                .ok_or_else(|| {
                    orchestrator_infra::Error::Spawn(format!(
                        "volume {:?} declares a GitClone source but no host worktree was \
                         allocated to realise it",
                        vm.volume
                    ))
                })?
                .display()
                .to_string(),
            provisioning_model::VolumeSource::HostBind { host_path } => host_path.clone(),
            other => {
                return Err(orchestrator_infra::Error::Spawn(format!(
                    "volume {:?} source {other:?} is not realisable on the podman backend",
                    vm.volume
                )))
            }
        };
        let mode = if vm.readonly { ":ro" } else { "" };
        specs.push(format!("{host_path}:{}{mode}", vm.path));
    }
    Ok(specs)
}

/// Control flow from one [`LocalPodmanExecutor::run_pass`]: `Block` stops the
/// pass loop carrying the recon gate's terminal ReworkNeeded; `Proceed` carries
/// the pass's normal outcome (the last one is canonical for `await_outcome`).
enum PassControl {
    Proceed(crate::spawner::AgentOutcome),
    Block(crate::spawner::AgentOutcome),
}

/// One pass of the coder two-pass recon lifecycle. File-private — an
/// implementation detail of `dispatch`; no `pub`, no spec H2.
struct PassPlan {
    /// Whether the workspace mount for this pass is `:ro`.
    workspace_readonly: bool,
    /// Whether this pass's spawn + terminal trace events are suppressed
    /// from the FSM/projector.
    recon_pass: bool,
}

/// Pure pass planner: `recon_phase == true` yields a `:ro` FSM-suppressed
/// recon pass followed by the canonical `:rw` write pass; otherwise a single
/// `:rw` write pass identical to the pre-recon behavior. File-private — no
/// `pub`, no spec H2.
fn plan_passes(recon_phase: bool) -> Vec<PassPlan> {
    if recon_phase {
        vec![
            PassPlan {
                workspace_readonly: true,
                recon_pass: true,
            },
            PassPlan {
                workspace_readonly: false,
                recon_pass: false,
            },
        ]
    } else {
        vec![PassPlan {
            workspace_readonly: false,
            recon_pass: false,
        }]
    }
}

/// Pub projection of the two-pass plan shape: maps each planned pass to its
/// two load-bearing flags `(workspace_readonly, recon_pass)`.
///
/// RETURN TYPE: `Vec<(bool, bool)>` — only the two load-bearing flags per
/// pass. `PassPlan` stays file-private (its doc-comment mandates no `pub`,
/// no spec H2); a bare tuple carries the meaning without imposing a
/// `specs/concepts/` H2 obligation (the graph-specs Rust reader parses only
/// `pub struct`/`pub enum`/`pub trait`/`pub type`, per
/// `specs/dialect.md ## What the Rust reader parses`).
///
/// LOOP SEMANTICS: `.iter().map(...).collect()` is a total, infallible
/// projection — no `?`, no early return.
///
/// **pub** solely so the peer test `tests/dispatch/plan_passes_shape.rs` can
/// pin the two-pass (`:ro` recon / `:rw` write) + `recon_pass`
/// planning WITHOUT injecting a `Spawner` double — the precursor that lets
/// the `Spawner`-trait indirection be retired next slice without losing this
/// coverage. Mirrors the sanctioned sibling [`recon_decision_gate`] in this
/// file (also `pub` solely for its peer test in `recon_gate.rs`).
pub fn plan_passes_shape(recon_phase: bool) -> Vec<(bool, bool)> {
    plan_passes(recon_phase)
        .iter()
        .map(|p| (p.workspace_readonly, p.recon_pass))
        .collect()
}

/// Write-pass gate: the recon decision artifact at
/// `<scratch_path>/decision.json` must EXIST, PARSE as a
/// [`orchestrator_types::ReconDecision`], and carry at least one citation.
/// On REWORK attempts (`blocker_finding_count > 0`) the gate ADDITIONALLY
/// requires `<scratch_path>/rework_decision.json` to exist, parse as a
/// [`orchestrator_types::ReworkDecision`], and carry one entry per prior
/// blocker finding with valid and non-duplicate `finding_ordinal` values.
///
/// `Ok(())` unlocks the write pass; `Err(reason)` blocks it, and `reason`
/// becomes the Blocker message the dispatch path surfaces as a terminal
/// `ReworkNeeded`. RETURN TYPE: `Result<(), String>` — the only outcomes are
/// unlock (no payload) and block-with-reason (a single human-readable string);
/// no richer type is load-bearing here.
///
/// First-attempt behavior (`blocker_finding_count == 0`): identical to the
/// pre-rework gate — only `decision.json` is checked.
///
/// **pub** so the peer test in `tests/dispatch.rs` can pin the gate's
/// presence / parse / non-empty contract from outside the module — the arch
/// ban on inline `#[cfg(test)]` items under `src/` forces helpers we want to
/// test directly to be `pub` (same migration recipe as
/// [`crate::spawner::should_detach_finalize`], issue #999). A `pub fn` imposes
/// no `specs/concepts/` H2 obligation (the graph-specs Rust reader parses only
/// `pub struct` / `pub enum` / `pub trait` / `pub type`, per
/// `specs/dialect.md ## What the Rust reader parses`).
pub fn recon_decision_gate(
    scratch_path: &Path,
    blocker_finding_count: usize,
) -> Result<(), String> {
    // Gate 1: ReconDecision (always required — unchanged from slice 1502).
    let decision_path = scratch_path.join(orchestrator_types::RECON_DECISION_FILENAME);
    let raw = match std::fs::read_to_string(&decision_path) {
        Ok(raw) => raw,
        Err(_) => return Err("recon pass emitted no decision".to_string()),
    };
    let decision: orchestrator_types::ReconDecision =
        serde_json::from_str(&raw).map_err(|e| format!("recon decision malformed: {e}"))?;
    if decision.citations.is_empty() {
        return Err("recon decision has no citations — recon incomplete".to_string());
    }
    // Gate 2: ReworkDecision (rework attempts only).
    if blocker_finding_count > 0 {
        check_rework_decision(scratch_path, blocker_finding_count)?;
    }
    Ok(())
}

/// Check the `ReworkDecision` artifact on a rework attempt.
///
/// Verifies existence, parseability, and complete coverage: one entry per
/// prior blocker finding (count match) with each `finding_ordinal` in range
/// `0..blocker_finding_count` and no duplicates. File-private — the public
/// surface is [`recon_decision_gate`].
fn check_rework_decision(scratch_path: &Path, blocker_finding_count: usize) -> Result<(), String> {
    let rework_path = scratch_path.join(orchestrator_types::REWORK_DECISION_FILENAME);
    let raw = match std::fs::read_to_string(&rework_path) {
        Ok(raw) => raw,
        Err(_) => return Err("rework recon pass emitted no ReworkDecision".to_string()),
    };
    let decision: orchestrator_types::ReworkDecision =
        serde_json::from_str(&raw).map_err(|e| format!("ReworkDecision malformed: {e}"))?;
    if decision.entries.len() != blocker_finding_count {
        return Err(format!(
            "ReworkDecision addresses {} findings but {} prior blockers require coverage",
            decision.entries.len(),
            blocker_finding_count
        ));
    }
    let mut covered = vec![false; blocker_finding_count];
    for entry in &decision.entries {
        let ord = entry.finding_ordinal();
        if ord >= blocker_finding_count {
            return Err(format!(
                "ReworkDecision entry has finding_ordinal {ord} out of range \
                 (count: {blocker_finding_count})"
            ));
        }
        if covered[ord] {
            return Err(format!(
                "ReworkDecision has duplicate entry for finding_ordinal {ord}"
            ));
        }
        covered[ord] = true;
    }
    Ok(())
}

/// Count `severity == "blocker"` findings in the team-context messages.
///
/// Structural derivation over the raw JSON the executor already holds — not a
/// typed `PriorFinding` parser (option b of the grounded constraint in the
/// rework-papertrail slice): the daemon crate must not depend on
/// `agentry-role-runtime`, so the count is derived here without importing the
/// role-runtime type. This is the ONE structural derivation; there is no second
/// typed parser. File-private — used only to thread the count into
/// `recon_gate_outcome`.
fn count_blocker_findings_in_messages(messages: &[orchestrator_types::RoutedMessage]) -> usize {
    messages
        .iter()
        .filter_map(|m| m.payload.pointer("/findings").and_then(|v| v.as_array()))
        .flatten()
        .filter(|f| f.get("severity").and_then(|s| s.as_str()) == Some("blocker"))
        .count()
}

/// Builds the two projector-translatable trace events the gate-block path emits.
///
/// Returns `[spawned_event, terminated_event]` in emission order:
/// - The spawned event's payload carries `role_name` (required by `translate_spawn`
///   to decode `CoderStarted`; its absence silently drops the event).
/// - The terminated event carries `EventKind::Done { ReworkNeeded }` (required by
///   `translate_done` to decode `RoleDone`).
///
/// RETURN TYPE: `Vec<orchestrator_types::Event>` — exactly the two load-bearing
/// trace events in emission order. No richer struct is load-bearing.
///
/// LOOP SEMANTICS: none — a two-element constructor, no iteration.
///
/// REGEX: none.
///
/// **pub** solely so `tests/groups/dispatch/recon_block_events.rs` can pin the
/// projector-translatability invariant without a `Spawner` double. Mirrors the
/// sanctioned siblings [`plan_passes_shape`] and [`recon_decision_gate`] in this
/// file (each `pub` solely for its peer test).
pub fn recon_block_trace_events(
    brief_id: &orchestrator_types::BriefId,
    role_name: &str,
) -> Vec<orchestrator_types::Event> {
    let spawned = orchestrator_types::Event::new(orchestrator_types::EventKind::Event {
        payload: serde_json::json!({
            "agent_event": "spawned",
            "brief_id": brief_id.0,
            "role_name": role_name,
            "started_at": chrono::Utc::now().to_rfc3339(),
        }),
    });
    let terminated = orchestrator_types::Event::new(orchestrator_types::EventKind::Done {
        verdict: orchestrator_types::EventVerdict::ReworkNeeded,
        reason: None,
        refusal_count: 0,
    });
    vec![spawned, terminated]
}

/// Surface a blocked write pass (slice 1502).
///
/// Two distinct consumers see the block, by two distinct mechanisms — this is
/// the load-bearing distinction, so the block is never silent and never hangs:
///
/// 1. **Brief `:state` (the authoritative terminal).** The returned
///    [`crate::spawner::AgentOutcome`] carries a `ReworkNeeded` verdict with
///    `reason` as a single Blocker. The driver reads it back via
///    `await_outcome` → `process_outcomes`, which routes the `ReworkNeeded`
///    into the rework path; for the first (upstream-less) coder node that
///    resolves to a terminal team `Failed` written to `:state` with the
///    Blocker detail. This is what prevents a silent ship — independent of any
///    trace event.
/// 2. **Projector agent-state store (monitoring).** The recon pass ran
///    suppressed (no spawn / terminal trace), so the projector has seen
///    nothing for this coder node. This helper emits the two trace events the
///    projector's `translate_*` decode into `CoderStarted` (a `spawned`
///    `Event` carrying `role_name`, the field `translate_spawn` requires) and
///    `RoleDone` (an `EventKind::Done` carrying the `ReworkNeeded`
///    `EventVerdict`, the kind `translate_done` requires). Net one
///    `CoderStarted` + one `RoleDone` for the node — the slice-1500 single-pair
///    invariant holds because the recon pass emitted neither.
///
/// Trace-write failures are best-effort (WARN, not propagated): monitoring is
/// observability; the authoritative terminal is the returned verdict.
pub async fn surface_recon_block(
    brief_id: &orchestrator_types::BriefId,
    role_name: &str,
    agent_id: &str,
    container_name: &str,
    reason: &str,
    conn: &mut ConnectionManager,
    trace_writer_factory: &crate::spawner::TraceWriterFactory,
) -> crate::spawner::AgentOutcome {
    let mut writer = (trace_writer_factory)(conn.clone());

    for event in recon_block_trace_events(brief_id, role_name) {
        if let Err(e) = writer.append(brief_id, agent_id, &event).await {
            tracing::warn!(
                brief = %brief_id.0,
                agent = %agent_id,
                error = %e,
                "recon-block surfacing: trace append failed (best-effort)"
            );
        }
    }

    let blocker = orchestrator_types::ReviewFinding {
        file: None,
        line: None,
        severity: orchestrator_types::Severity::Blocker,
        origin: orchestrator_types::FindingOrigin::Mechanical {
            tool: "recon-gate".to_string(),
            rule: Some("recon-decision-presence".to_string()),
        },
        category: "recon-gate".to_string(),
        message: reason.to_string(),
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    };
    let verdict = orchestrator_types::Verdict::new(
        brief_id.clone(),
        orchestrator_types::VerdictKind::ReworkNeeded {
            findings: vec![blocker],
        },
    )
    .with_reason(reason);

    crate::spawner::AgentOutcome {
        handle: crate::spawner::AgentHandle {
            agent_id: agent_id.to_string(),
            container_name: container_name.to_string(),
        },
        verdict,
        outbox: Vec::new(),
    }
}

/// Build the trace event the member-unavailable infra-blocker path emits.
/// Returns `[InfraBlocker { detail }]` — a single advisory event with no
/// spawned event and no Done(ReworkNeeded). The InfraBlocker is non-terminal;
/// the budget-neutral termination is driven by the `VerdictKind::Failed`
/// returned by `surface_member_infra_blocker`, not by a Done event.
///
/// No spawned event so the FSM translator cannot register a
/// `CoderStarted + RoleDone(Failed)` pair and trigger `increment_or_fail`
/// on the retry budget — budget-neutral per INV-InfraBlockerNoBump.
///
/// **pub** solely so `tests/groups/dispatch/member_infra_blocker.rs` can
/// pin the event shape without Redis — same arch-ban recipe as
/// `recon_block_trace_events`.
#[must_use]
pub fn member_infra_blocker_trace_events(detail: &str) -> Vec<orchestrator_types::Event> {
    vec![orchestrator_types::Event::new(
        orchestrator_types::EventKind::InfraBlocker {
            detail: detail.to_string(),
        },
    )]
}

/// Surface a ra-query member spawn/readiness failure as a budget-neutral
/// InfraBlocker terminal (INV-spawner-member-unavailable /
/// INV-InfraBlockerNoBump).
///
/// Writes one `InfraBlocker` trace event (advisory; non-terminal on the wire)
/// then returns an `AgentOutcome` with `VerdictKind::Failed`. The caller
/// stores this outcome and returns the `RunHandle` to the driver; the driver
/// routes the `Failed` verdict via `process_outcomes` → `failures` →
/// `BreakFailed` → `finalize`, which writes `BriefState::Failed` directly
/// WITHOUT going through the FSM's `increment_or_fail` path — no retry-budget
/// consumption (distinct from `ReworkNeeded` which calls `rewind_to_entry` and
/// bumps the counter).
///
/// No spawned event is emitted — the coder pass never runs.
///
/// **pub** solely so `tests/groups/dispatch/member_infra_blocker.rs` can
/// drive it end-to-end with Redis — same arch-ban recipe as
/// `surface_recon_block`.
pub async fn surface_member_infra_blocker(
    brief_id: &orchestrator_types::BriefId,
    agent_id: &str,
    detail: &str,
    conn: &mut ConnectionManager,
    trace_writer_factory: &crate::spawner::TraceWriterFactory,
) -> crate::spawner::AgentOutcome {
    let mut writer = (trace_writer_factory)(conn.clone());
    for event in member_infra_blocker_trace_events(detail) {
        if let Err(e) = writer.append(brief_id, agent_id, &event).await {
            tracing::warn!(
                brief = %brief_id.0,
                agent = %agent_id,
                error = %e,
                "member-infra-blocker: trace append failed (best-effort)"
            );
        }
    }

    let verdict =
        orchestrator_types::Verdict::new(brief_id.clone(), orchestrator_types::VerdictKind::Failed)
            .with_reason(format!("ra-query member unavailable: {detail}"));

    crate::spawner::AgentOutcome {
        handle: crate::spawner::AgentHandle {
            agent_id: agent_id.to_string(),
            container_name: crate::spawner::container_name(agent_id),
        },
        verdict,
        outbox: Vec::new(),
    }
}

/// Apply the recon decision gate after the recon pass. `Some` is the terminal
/// ReworkNeeded the pass loop must stop on; `None` lets the write pass proceed.
/// `ws` is `Some` whenever the role declares a workspace mount (which the
/// two-pass lifecycle requires); its absence is a misconfigured recon role and
/// blocks rather than silently shipping a write pass with no decision artifact.
/// `blocker_finding_count` is the number of prior blocker findings derived from
/// the team context (zero on first attempts); gates the `ReworkDecision` check.
// Threads the injected `trace_writer_factory` alongside `conn` through to
// `surface_recon_block`; that pushes the existing signature one arg over the
// lint's 7.
#[allow(clippy::too_many_arguments)]
async fn recon_gate_outcome(
    brief_id: &orchestrator_types::BriefId,
    role_name: &str,
    agent_id: &str,
    container_name: &str,
    ws: Option<&crate::workspace::BriefWorkspace>,
    blocker_finding_count: usize,
    conn: &mut ConnectionManager,
    trace_writer_factory: &crate::spawner::TraceWriterFactory,
) -> Option<crate::spawner::AgentOutcome> {
    let gate = match ws.map(|w| w.scratch_path.clone()) {
        Some(path) => recon_decision_gate(&path, blocker_finding_count),
        None => Err("recon pass ran with no workspace scratch dir to gate".to_string()),
    };
    match gate {
        Err(reason) => Some(
            surface_recon_block(
                brief_id,
                role_name,
                agent_id,
                container_name,
                &reason,
                conn,
                trace_writer_factory,
            )
            .await,
        ),
        Ok(()) => None,
    }
}

#[async_trait::async_trait]
impl crate::executor::Executor for LocalPodmanExecutor {
    /// Run the role to completion SYNCHRONOUSLY (the LocalPodman shape):
    /// consume the pre-resolved role record, wrap `PodmanSpawner::run_agent` to
    /// spawn + stream + enforce the permit + collect the verdict, store the
    /// terminal outcome in the registry, then return the reattach handle.
    /// `await_outcome` returns that stored outcome. A future async dispatch
    /// (returning the handle before the run finishes) is out of scope here.
    ///
    /// `role` is the record the composition root already fetched in
    /// `prepare_runs` (RFC-declarative-workloads §6/§16) — the adapter no longer
    /// re-reads it from Redis, eliminating the dispatch-path double-fetch. Owned
    /// locally (`role.clone()`) because `reconcile_members` consumes
    /// it by value to resolve the coder's remote-MCP url to the member address.
    async fn dispatch(
        &self,
        spec: orchestrator_types::RoleSpec,
        role: &orchestrator_types::AgentRole,
    ) -> Result<orchestrator_types::RunHandle, orchestrator_types::ExecutorError> {
        let mut conn = self.conn.clone();
        let role = role.clone();

        // The REALISED workspace mount: re-derived deterministically from the
        // brief id (path-only — `git` is `None`). The DECLARED source (the
        // portable `GitClone` the composition root resolved) travels separately
        // on `spec.workspace_source`; the backend never re-resolves the repo
        // here (the dispatch-path double-fetch §16 forbids).
        let ws = if role.workspace_mount.is_some() {
            Some(crate::workspace::BriefWorkspace::for_brief_in(
                &self.workspace_root,
                &spec.brief.id,
            ))
        } else {
            None
        };

        // Per-brief declared members (RFC-declarative-workloads §6/§8): render the
        // Batch and spawn each declared member member on `agentry-net`, pointing the
        // coder's remote-MCP url at the deterministic member address. The guards are
        // held for the whole dispatch (both passes) and tear the members down on
        // drop. A role with no declared member gets `(vec![], role)` — a no-op.
        //
        // Spawn/readiness failure → budget-neutral InfraBlocker terminal
        // (INV-spawner-member-unavailable / INV-InfraBlockerNoBump): writes
        // one infra_blocker trace event, stores VerdictKind::Failed (routes to
        // process_outcomes → failures → BreakFailed → finalize, NOT to rework),
        // and skips the coder pass entirely.
        let (_member_guards, role) = match self
            .reconcile_members(
                role,
                &spec.brief,
                ws.as_ref(),
                spec.workspace_source.as_ref(),
            )
            .await
        {
            Ok(pair) => pair,
            Err(e) => {
                let agent_id = spec.permit.agent_id.clone();
                let outcome = surface_member_infra_blocker(
                    &spec.brief.id,
                    &agent_id,
                    &e.to_string(),
                    &mut conn,
                    &self.trace_writer_factory,
                )
                .await;
                let container_name = outcome.handle.container_name.clone();
                let handle = orchestrator_types::RunHandle {
                    brief_id: spec.brief.id,
                    agent_id: agent_id.clone(),
                    container_name,
                };
                self.outcomes.lock().await.insert(
                    agent_id,
                    orchestrator_types::RunOutcome {
                        handle: handle.clone(),
                        verdict: outcome.verdict,
                    },
                );
                return Ok(handle);
            }
        };

        // Coder two-pass recon lifecycle: `recon_phase == true` runs a
        // `:ro` FSM-suppressed recon pass before the canonical `:rw` write
        // pass; otherwise a single `:rw` pass identical to the pre-recon
        // behavior. The LAST pass's outcome is the canonical one stored for
        // `await_outcome`; earlier (recon) pass outcomes are discarded.
        // Short-circuit on the first pass's `?` error — a failed recon boot
        // MUST NOT fall through to the write pass (this `?` is intentional).
        //
        // Write-pass gate (slice 1502): when `recon_phase`, AFTER the
        // suppressed recon pass returns and BEFORE the write pass runs, the
        // gate inspects the recon decision artifact on the per-brief scratch
        // dir (`ws.scratch_path`, bound at `/recon` by slice 1501). On
        // `Err(reason)` the write pass does NOT run; instead a terminal
        // `ReworkNeeded` outcome is surfaced (one non-suppressed
        // `CoderStarted` + one `RoleDone(ReworkNeeded)` carrying `reason` as a
        // Blocker), so the brief neither hangs nor silent-ships. With no live
        // role setting `recon_phase = true`, `plan_passes(false)` yields a
        // single non-suppressed write pass and the gate is DORMANT — the
        // `recon_phase == false` path is byte-identical to the pre-1502
        // behavior. The gate is a single check between the two planned passes,
        // not a loop.
        // Two-pass recon lifecycle, decomposed: the per-pass body lives in
        // `run_pass` so `dispatch` stays well under the cognitive-complexity
        // ceiling (RCA `docs/rca/brf_work_raqsidecar_c_sidecar_spawn.md` — the
        // member slice failed twice inlining onto a 14/15 `dispatch`). The
        // recon pass's gate `Block`s the loop with a terminal ReworkNeeded;
        // `Proceed` carries the pass outcome (the LAST one is canonical).
        let mut outcome: Option<crate::spawner::AgentOutcome> = None;
        for pass in plan_passes(role.recon_phase) {
            match self
                .run_pass(&spec, &role, &pass, ws.as_ref(), &mut conn)
                .await
                .map_err(|e| orchestrator_types::ExecutorError::Dispatch {
                    detail: e.to_string(),
                })? {
                PassControl::Block(o) => {
                    outcome = Some(o);
                    break;
                }
                PassControl::Proceed(o) => outcome = Some(o),
            }
        }
        // `plan_passes` always yields at least one pass, so `outcome` is
        // `Some` here. Propagate a structured error rather than panic on the
        // unreachable empty-plan path — no production `.expect()`.
        let outcome = outcome.ok_or_else(|| orchestrator_types::ExecutorError::Dispatch {
            detail: format!(
                "plan_passes yielded no pass for brief {} role {}",
                spec.brief.id, spec.role_kind.name
            ),
        })?;

        // Drop AgentOutcome.outbox — downstream routing reads the trace
        // (per daemon.rs), not this record.
        let crate::spawner::AgentHandle {
            agent_id,
            container_name,
        } = outcome.handle;
        let handle = orchestrator_types::RunHandle {
            brief_id: spec.brief.id,
            agent_id: agent_id.clone(),
            container_name,
        };
        self.outcomes.lock().await.insert(
            agent_id,
            orchestrator_types::RunOutcome {
                handle: handle.clone(),
                verdict: outcome.verdict,
            },
        );
        Ok(handle)
    }

    fn events(&self, handle: &orchestrator_types::RunHandle) -> crate::executor::EventStream {
        let mut conn = self.conn.clone();
        let stream_key = handle.brief_id.key_trace();
        let want_agent = handle.agent_id.clone();
        let fut = async move {
            let entries = orchestrator_infra::redis_io::xrange(&mut conn, &stream_key, "-", "+")
                .await
                .unwrap_or_default();
            let mut out = Vec::with_capacity(entries.len());
            for entry in entries {
                let entry_agent = entry
                    .fields
                    .get("agent")
                    .and_then(orchestrator_infra::redis_io::redis_value_as_str)
                    .unwrap_or_default();
                if entry_agent != want_agent {
                    continue;
                }
                let Some(body) = entry
                    .fields
                    .get("event")
                    .and_then(orchestrator_infra::redis_io::redis_value_as_str)
                else {
                    continue;
                };
                if let Ok(ev) = serde_json::from_str::<orchestrator_types::Event>(&body) {
                    out.push(ev);
                }
            }
            futures::stream::iter(out)
        };
        Box::pin(fut.flatten_stream())
    }

    async fn signal(
        &self,
        handle: &orchestrator_types::RunHandle,
        sig: orchestrator_types::RunSignal,
    ) -> Result<(), orchestrator_types::ExecutorError> {
        match sig {
            orchestrator_types::RunSignal::Abort => {
                // The registry names the container; the SIGTERM is the podman
                // adapter's. No registered container → already exited → no-op.
                let Some(name) = orchestrator_infra::runtime_registry::registered_container_name(
                    &handle.brief_id,
                ) else {
                    return Ok(());
                };
                match execution_podman::terminate_container(&name, "SIGTERM").await {
                    Ok(out) if out.status.success() => Ok(()),
                    Ok(out) => Err(orchestrator_types::ExecutorError::Signal {
                        detail: format!(
                            "podman kill {name}: {}",
                            String::from_utf8_lossy(&out.stderr)
                        ),
                    }),
                    Err(e) => Err(orchestrator_types::ExecutorError::Signal {
                        detail: format!("kill {name}: {e}"),
                    }),
                }
            }
        }
    }

    async fn await_outcome(
        &self,
        handle: &orchestrator_types::RunHandle,
    ) -> Result<orchestrator_types::RunOutcome, orchestrator_types::ExecutorError> {
        self.outcomes
            .lock()
            .await
            .get(&handle.agent_id)
            .cloned()
            .ok_or_else(|| orchestrator_types::ExecutorError::AwaitOutcome {
                detail: format!("run outcome not found: {}", handle.agent_id),
            })
    }

    async fn observe(
        &self,
        handle: &orchestrator_types::RunHandle,
    ) -> orchestrator_types::RunningCheck {
        // The raw running-set probe is the adapter's (`podman ps`); the daemon
        // keeps the fail-safe classification policy (#1559). Infallible — a
        // probe-spawn failure is encoded as `spawned: false`.
        execution_podman::check_container_running(&handle.container_name).await
    }

    async fn list_runs(
        &self,
        scope: Option<&orchestrator_types::BriefId>,
    ) -> Vec<orchestrator_types::RunHandle> {
        // The daemon names only the brief scope; the `agentry.brief=<id>` label
        // shape is the spawner's single write-site, and the adapter owns the
        // `podman ps` enumeration + label reads. The port reconstructs each
        // handle from the labels the adapter reports.
        let label = scope.map(|b| crate::spawner::brief_label(&b.0));
        execution_podman::list_runs(label.as_deref())
            .await
            .into_iter()
            .map(
                |(brief, agent, container_name)| orchestrator_types::RunHandle {
                    brief_id: orchestrator_types::BriefId(brief),
                    agent_id: agent,
                    container_name,
                },
            )
            .collect()
    }
}
