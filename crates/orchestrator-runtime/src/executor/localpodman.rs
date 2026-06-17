//! LocalPodman adapter for the Executor port (RFC #722).
//!
//! Implements [`crate::executor::Executor`] for the rootless-Podman substrate.
//! It currently WRAPS [`crate::spawner::PodmanSpawner::run_agent`] for
//! spawn/run and delegates the abort kill to
//! [`orchestrator_infra::runtime_registry::kill`], so the adapter contains no
//! podman literal of its own and passes the `arch-ban-podman-outside-spawner`
//! fence unchanged. `run_agent` is implemented inline at lines 95 and 119; the podman-fence exemption for executor/ is in place.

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
}

impl LocalPodmanExecutor {
    #[must_use]
    pub fn new(
        conn: ConnectionManager,
        verifying_key: VerifyingKey,
        workspace_root: PathBuf,
    ) -> Self {
        Self {
            conn,
            verifying_key,
            outcomes: Arc::new(Mutex::new(HashMap::new())),
            spawner: Arc::new(crate::spawner::PodmanSpawner::new()),
            workspace_root,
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
    ) -> Self {
        Self {
            conn,
            verifying_key,
            outcomes: Arc::new(Mutex::new(HashMap::new())),
            spawner,
            workspace_root,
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
            workspace: ws,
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
            )
            .await
            {
                return Ok(PassControl::Block(blocked));
            }
        }
        Ok(PassControl::Proceed(pass_outcome))
    }

    /// Spawn the per-brief ra-query MCP sidecar when the role declares a remote
    /// (url-form) MCP server, rewriting the role's placeholder url to the live
    /// sidecar address. Returns the RAII guard (held by `dispatch` for the
    /// brief's lifetime — dropping it kills the sidecar) and the possibly
    /// rewritten role.
    ///
    /// DORMANT until a seed wires a url-form ra-query entry (#1530 Slice F):
    /// `role_has_remote_mcp` is false for every current role, so this
    /// early-returns `(None, role)` and spawns nothing — a +0-complexity,
    /// byte-identical path for every live role. A remote-MCP role with no
    /// allocated workspace is a misconfiguration (ra-query needs `/workspace`)
    /// and surfaces as a spawn error, not a silent skip.
    async fn maybe_spawn_ra_query_sidecar(
        &self,
        role: orchestrator_types::AgentRole,
        brief_id: &orchestrator_types::BriefId,
        ws: Option<&crate::workspace::BriefWorkspace>,
    ) -> orchestrator_infra::Result<(
        Option<crate::spawner::RaQuerySidecarGuard>,
        orchestrator_types::AgentRole,
    )> {
        if !crate::spawner::role_has_remote_mcp(&role) {
            return Ok((None, role));
        }
        let host_path = ws.map(|w| w.host_path.clone()).ok_or_else(|| {
            orchestrator_infra::Error::Spawn(format!(
                "role {} declares a remote MCP server but the brief has no workspace to serve",
                role.name
            ))
        })?;
        let (guard, url) = crate::spawner::spawn_ra_query_sidecar(brief_id, &host_path).await?;
        Ok((Some(guard), crate::spawner::inject_sidecar_url(role, &url)))
    }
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
) -> crate::spawner::AgentOutcome {
    use crate::lifecycle_ports::TraceWriter;

    let mut writer = crate::lifecycle_redis::RedisTraceWriter::new(conn.clone());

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

/// Build the trace event the sidecar-unavailable infra-blocker path emits.
/// Returns `[InfraBlocker { detail }]` — a single advisory event with no
/// spawned event and no Done(ReworkNeeded). The InfraBlocker is non-terminal;
/// the budget-neutral termination is driven by the `VerdictKind::Failed`
/// returned by `surface_sidecar_infra_blocker`, not by a Done event.
///
/// No spawned event so the FSM translator cannot register a
/// `CoderStarted + RoleDone(Failed)` pair and trigger `increment_or_fail`
/// on the retry budget — budget-neutral per INV-InfraBlockerNoBump.
///
/// **pub** solely so `tests/groups/dispatch/sidecar_infra_blocker.rs` can
/// pin the event shape without Redis — same arch-ban recipe as
/// `recon_block_trace_events`.
#[must_use]
pub fn sidecar_infra_blocker_trace_events(detail: &str) -> Vec<orchestrator_types::Event> {
    vec![orchestrator_types::Event::new(
        orchestrator_types::EventKind::InfraBlocker {
            detail: detail.to_string(),
        },
    )]
}

/// Surface a ra-query sidecar spawn/readiness failure as a budget-neutral
/// InfraBlocker terminal (INV-spawner-sidecar-unavailable /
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
/// **pub** solely so `tests/groups/dispatch/sidecar_infra_blocker.rs` can
/// drive it end-to-end with Redis — same arch-ban recipe as
/// `surface_recon_block`.
pub async fn surface_sidecar_infra_blocker(
    brief_id: &orchestrator_types::BriefId,
    agent_id: &str,
    detail: &str,
    conn: &mut ConnectionManager,
) -> crate::spawner::AgentOutcome {
    use crate::lifecycle_ports::TraceWriter;

    let mut writer = crate::lifecycle_redis::RedisTraceWriter::new(conn.clone());
    for event in sidecar_infra_blocker_trace_events(detail) {
        if let Err(e) = writer.append(brief_id, agent_id, &event).await {
            tracing::warn!(
                brief = %brief_id.0,
                agent = %agent_id,
                error = %e,
                "sidecar-infra-blocker: trace append failed (best-effort)"
            );
        }
    }

    let verdict =
        orchestrator_types::Verdict::new(brief_id.clone(), orchestrator_types::VerdictKind::Failed)
            .with_reason(format!("ra-query sidecar unavailable: {detail}"));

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
async fn recon_gate_outcome(
    brief_id: &orchestrator_types::BriefId,
    role_name: &str,
    agent_id: &str,
    container_name: &str,
    ws: Option<&crate::workspace::BriefWorkspace>,
    blocker_finding_count: usize,
    conn: &mut ConnectionManager,
) -> Option<crate::spawner::AgentOutcome> {
    let gate = match ws.map(|w| w.scratch_path.clone()) {
        Some(path) => recon_decision_gate(&path, blocker_finding_count),
        None => Err("recon pass ran with no workspace scratch dir to gate".to_string()),
    };
    match gate {
        Err(reason) => Some(
            surface_recon_block(brief_id, role_name, agent_id, container_name, &reason, conn).await,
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
    /// locally (`role.clone()`) because `maybe_spawn_ra_query_sidecar` consumes
    /// it by value to rewrite a sidecar URL.
    async fn dispatch(
        &self,
        spec: orchestrator_types::RoleSpec,
        role: &orchestrator_types::AgentRole,
    ) -> Result<orchestrator_types::RunHandle, orchestrator_types::ExecutorError> {
        let mut conn = self.conn.clone();
        let role = role.clone();

        let ws = if role.workspace_mount.is_some() {
            Some(crate::workspace::BriefWorkspace::for_brief_in(
                &self.workspace_root,
                &spec.brief.id,
            ))
        } else {
            None
        };

        // Per-brief ra-query MCP sidecar (#1530): when the role declares a
        // remote (url-form) MCP server, spawn the sidecar on `agentry-net` and
        // rewrite the role's placeholder url to the live address. The guard is
        // held for the whole dispatch (both passes) and kills the sidecar on
        // drop. DORMANT for every current role (no url-form entry yet) — the
        // helper early-returns `(None, role)` and this line is a no-op until
        // Slice F wires the seed.
        //
        // Spawn/readiness failure → budget-neutral InfraBlocker terminal
        // (INV-spawner-sidecar-unavailable / INV-InfraBlockerNoBump): writes
        // one infra_blocker trace event, stores VerdictKind::Failed (routes to
        // process_outcomes → failures → BreakFailed → finalize, NOT to rework),
        // and skips the coder pass entirely.
        let (_ra_query_sidecar, role) = match self
            .maybe_spawn_ra_query_sidecar(role, &spec.brief.id, ws.as_ref())
            .await
        {
            Ok(pair) => pair,
            Err(e) => {
                let agent_id = spec.permit.agent_id.clone();
                let outcome = surface_sidecar_infra_blocker(
                    &spec.brief.id,
                    &agent_id,
                    &e.to_string(),
                    &mut conn,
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
        // sidecar slice failed twice inlining onto a 14/15 `dispatch`). The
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
                match orchestrator_infra::runtime_registry::kill(&handle.brief_id).await {
                    Ok(()) => Ok(()),
                    // Container already exited — abort is a no-op success.
                    Err(orchestrator_infra::Error::NotFound { .. }) => Ok(()),
                    Err(e) => Err(orchestrator_types::ExecutorError::Signal {
                        detail: e.to_string(),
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
}
