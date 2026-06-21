use crate::lifecycle_driver;
use crate::lifecycle_ports::{StateProjector, TraceWriter};
use crate::lifecycle_redis::{
    read_brief_state, RedisStateProjector, RedisTraceReader, RedisTraceWriter,
};
use crate::orchestration_ports::ForgePort;
use crate::outcome_processing::OutcomeProcessing;
use crate::permit as permit_mod;
use crate::rework_dispatch::ReworkOutcome;
use crate::workspace::{self, BriefWorkspace};
use ed25519_dalek::SigningKey;
use futures::future::join_all;
use orchestrator_infra::{redis_io, Error, Result};
use orchestrator_observe::dispatch_latency;
use orchestrator_types::lifecycle::{BriefState, BriefStateRecord, Reason};
use orchestrator_types::Executor;
use orchestrator_types::{
    apply_overrides, now, Brief, BriefId, EventKind, EventVerdict, NodeId, PermitOverrides,
    RoleRef, RoutedMessage, TeamContext, TeamTopology, VerdictKind, WorkPermit,
};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use std::collections::{HashMap, HashSet};

/// The per-brief team-orchestration context, anchoring the
/// `orchestration.md ## BriefExecutionDriver` spec H2. Constructed once
/// per Accepted brief by [`handle_brief`] from the brief-scoped immutable
/// inputs, it walks the team's role graph from entry node to terminal
/// verdict via its private phase methods: [`run`](Self::run) drives the
/// outer loop, each pass is one [`run_iteration`](Self::run_iteration),
/// and [`finalize`](Self::finalize) writes the terminal disposition.
/// Holding the borrowed inputs lets the per-iteration methods take
/// `&self` instead of a long shared argument list. RFC v4 step 8 — this
/// is the impl-block refactor the marker form anticipated.
pub struct BriefExecutionDriver<'a> {
    executor: &'a (dyn Executor + Send + Sync),
    brief: &'a Brief,
    team: &'a TeamTopology,
    cfg: &'a orchestrator_infra::Config,
    signing_key: &'a SigningKey,
    resolved_profile: &'a Option<orchestrator_types::Profile>,
}

/// Loop-control outcome of one [`BriefExecutionDriver::run_iteration`].
/// The variant *is* the control signal (no bool/Option payload), so the
/// outer [`run`](BriefExecutionDriver::run) loop maps each onto the
/// matching `continue` / `break` / early-return.
enum IterationOutcome {
    /// Re-poll the ready set on the next outer iteration (`continue`).
    Continue,
    /// The FSM reached a terminal state or the ready set was empty; exit
    /// the loop with `team_shipped` still true (the success path).
    BreakShipped,
    /// A failure was detected; carries the operator-visible `:state`
    /// detail. Exit the loop with `team_shipped = false`.
    BreakFailed(String),
    /// The F6 captain-rejected arm: return `VerdictKind::Failed` directly.
    ReturnFailed,
}

/// Per-brief setup outputs threaded into `handle_brief`'s outer DAG loop.
///
/// Crate-private so the surface stays internal; in-crate tests can
/// construct the value directly. Fields are `pub(crate)` so the caller
/// in `handle_brief` can destructure.
pub(crate) struct BriefSetup {
    pub(crate) team: TeamTopology,
    pub(crate) resolved_profile: Option<orchestrator_types::Profile>,
}

/// Once-per-brief setup: fetch the team topology, resolve the optional
/// `.agentry/profile.toml`, list registered roles, and run the
/// dispatch-time team validation hook. Returns the team + resolved
/// profile so the caller threads them into the DAG-walk loop.
///
/// Behavior is byte-identical to the inlined block that lived inside
/// `handle_brief` before #968 W12B: same call order
/// (`fetch_team` → `repo_resolution::fetch_brief_profile` → `list_roles` → `validate`),
/// same `team_validation_failed` event payload shape, same best-effort
/// `append_trace` error handling (warn on Err, do not propagate), same
/// `Err(Error::Config(...))` rejection messages verbatim.
pub(crate) async fn setup_brief(
    conn: &mut ConnectionManager,
    brief: &Brief,
    cfg: &orchestrator_infra::Config,
    forge_port: &dyn ForgePort,
) -> Result<BriefSetup> {
    let team = redis_io::fetch_team(conn, &brief.topology).await?;

    // Slice I/2b — fetch `.agentry/profile.toml` from target_repo via the
    // forge contents API. Slice I/2c threads the resolved profile through
    // to the spawner so `profile.{coder,reviewer}.tool_packs` augment the
    // matching role's `tool_packs` at spawn time. Fetch errors are NOT
    // fatal — a missing or unreachable profile downgrades to "use
    // defaults" and the brief proceeds.
    let resolved_profile = forge_port.fetch_brief_profile(brief, cfg).await;

    // Dispatch-time validation hook: catch malformed topologies before
    // spawning anything. The validator catches `roles.is_empty()` via the
    // Type check, but the explicit guard below is kept as defense-in-depth.
    let registered_roles = redis_io::list_roles(conn).await?;
    let violations = crate::team_validator::validate(&team, &registered_roles);
    if !violations.is_empty() {
        let payload = serde_json::json!({
            "msg": "team_validation_failed",
            "team": team.name.0,
            "version": team.version,
            "violations": violations
                .iter()
                .map(|v| serde_json::json!({
                    "path": v.path,
                    "kind": format!("{:?}", v.kind),
                    "detail": v.detail,
                }))
                .collect::<Vec<_>>(),
        });
        let event =
            orchestrator_types::Event::new(orchestrator_types::EventKind::Event { payload });
        let mut writer = RedisTraceWriter::new(conn.clone());
        if let Err(e) = writer.append(&brief.id, "daemon", &event).await {
            tracing::warn!(brief = %brief.id, error = %e, "append_trace for team_validation_failed failed");
        }
        return Err(Error::Config(format!(
            "team {} v{} failed validation: {} violation(s)",
            team.name.0,
            team.version,
            violations.len()
        )));
    }

    if team.roles.is_empty() {
        return Err(Error::Config(format!("team {} has no roles", team.name.0)));
    }

    Ok(BriefSetup {
        team,
        resolved_profile,
    })
}

/// Setup-phase bundle: one entry per role about to fire in the current batch.
/// Constructed serially before the concurrent fan-out.
pub(crate) struct RoleRun {
    pub(crate) role_ref: RoleRef,
    /// The resolved role record `prepare_runs` already fetched. Carried so the
    /// concurrent fan-out can hand it to `Executor::dispatch`, eliminating the
    /// adapter's redundant re-fetch (RFC-declarative-workloads §6/§16): the
    /// composition root fetches once, the engine consumes the pre-fetched record.
    pub(crate) role: orchestrator_types::AgentRole,
    pub(crate) permit: WorkPermit,
    pub(crate) team_ctx: TeamContext,
    /// The declared workspace source resolved at the composition root for this
    /// role — `Some(GitClone{..})`/`Some(HostBind{..})` for a role that mounts a
    /// workspace, `None` otherwise. Carried onto `RoleSpec.workspace_source` so
    /// the backend places it into the rendered `Workload` without re-resolving
    /// the repo (the dispatch-path double-fetch §16 forbids).
    pub(crate) workspace_source: Option<provisioning_model::VolumeSource>,
}

/// Scan a brief's trace stream and group routed messages by their
/// destination role. The trace is the canonical source of routed
/// messages — `spawner::run_agent` appends every `EventKind::Message`
/// to `agentry:brief:{id}:trace` (spawner.rs:489). The in-process
/// `all_messages` accumulator in `handle_brief` is a redundant copy
/// that this helper can rebuild.
///
/// Role-name memoization mirrors `lifecycle_ports::translate_trace_entry`
/// (lifecycle_ports.rs:90+): every `spawned` event payload carries
/// `role_name`; subsequent events from the same `agent_id` inherit
/// that mapping. The returned `RoutedMessage.from` is the source
/// role's name, matching the in-process write at spawner.rs:478-484.
///
/// v2 finale (#539 phase 4) probe helper — at this commit, called
/// once per outer-loop iteration and used to log divergence vs the
/// in-process `all_messages` slice. Later phase switches the
/// authoritative source to this helper and deletes `all_messages`.
///
/// Trace read errors return an empty map with a WARN log — a
/// transient Redis hiccup must not crash a brief in flight; the
/// caller falls back to the in-process slice. The XRANGE count is
/// bounded at 4096 entries per scan, which exceeds any current
/// brief's trace length by an order of magnitude.
/// Pure trace→inbox reconstruction. Given trace entries as
/// `(agent_id, Event)` pairs in stream order, memoize
/// `agent_id → role_name` from `spawned` event payloads and group
/// `EventKind::Message` events by destination role.
///
/// This is the #539 phase-5 fence. It must reproduce **exactly** what
/// the in-process `all_messages` accumulator plus
/// `.filter(|m| m.to == role).cloned()` would have produced — the
/// deletion of `all_messages` in a later slice is only safe because
/// this reconstruction is proven equivalent by
/// `tests/messages_by_role.rs`.
///
/// `from` resolution has two paths:
///
/// 1. **Agent messages** — every agent emits a `spawned` event carrying
///    its `role_name` BEFORE any `Message` it sends (guaranteed by
///    `spawner::run_agent`, which appends the spawn trace entry at
///    container start and only later forwards agent stdout). The trace
///    `agent` field is the agent's UUID; the memo maps UUID → role
///    name, recovering the same value the in-process write at
///    spawner.rs:478-484 stamped (`RoutedMessage.from = role.name.0`).
/// 2. **Daemon-attributed messages** — `handle_brief` synthesizes the
///    rework findings message and appends it to the trace with the
///    `agent` field set to the *source role's name* (not a UUID),
///    because no agent process emitted it. Such an `agent_id` is never
///    in the spawned memo, so the fallback uses it directly as `from`.
///    This reproduces the pre-5c in-process write
///    `RoutedMessage { from: from_ref.name.0, .. }` exactly.
///
/// The two paths are unambiguous: agent UUIDs never collide with role
/// names (UUIDs are `agt_<hex>`; role names are `coder-claude-agentry`
/// etc.), and the spawned-first invariant guarantees a real agent
/// message always hits the memo. `tests/messages_by_role.rs` pins both.
///
/// Pure (no I/O) so it is unit-testable without a live Redis stream.
/// `pub` for the integration test; graph-specs gates only
/// `pub struct/enum/trait/type`, so a `pub fn` needs no spec entry
/// (same rationale as `default_work_root`).
pub fn group_messages_by_role(
    entries: &[(String, orchestrator_types::Event)],
) -> HashMap<String, Vec<RoutedMessage>> {
    let mut role_by_agent: HashMap<String, String> = HashMap::new();
    let mut out: HashMap<String, Vec<RoutedMessage>> = HashMap::new();
    for (agent_id, ev) in entries {
        match &ev.kind {
            EventKind::Event { payload } => {
                if payload.get("agent_event").and_then(|v| v.as_str()) == Some("spawned") {
                    if let Some(rn) = payload.get("role_name").and_then(|v| v.as_str()) {
                        role_by_agent.insert(agent_id.clone(), rn.to_string());
                    }
                }
            }
            EventKind::Message { to, payload } => {
                // Memo hit → agent message (from = role name).
                // Memo miss → daemon-attributed message; the daemon
                // wrote the source role's name as `agent_id`, so use
                // it directly as `from`.
                let from = role_by_agent
                    .get(agent_id)
                    .cloned()
                    .unwrap_or_else(|| agent_id.clone());
                out.entry(to.clone()).or_default().push(RoutedMessage {
                    from,
                    to: to.clone(),
                    payload: payload.clone(),
                    at: ev.at,
                });
            }
            _ => {}
        }
    }
    out
}

/// Resolve the permit-narrowing override for `target_role` from its
/// trace-reconstructed inbound messages — the #539 phase-6 replacement
/// for the in-process `overrides_for` HashMap.
///
/// Pre-5c the daemon walked each completed role's outbox and, for
/// every edge carrying `permit_overrides_from = Some(key)`, stored
/// `msg.payload[key]` deserialized as `PermitOverrides` keyed by the
/// edge's `to` role (`HashMap::insert`, last-write-wins). This
/// reconstructs the same fact from the trace: among the messages
/// addressed to `target_role` (in trace/arrival order, as
/// `group_messages_by_role` yields them), find each edge
/// `msg.from → target_role` whose `permit_overrides_from` names a key
/// present in `msg.payload`, deserialize it, and let the last one win
/// — identical to the old `HashMap::insert` order semantics. A payload
/// that fails to deserialize is logged WARN and skipped (same
/// tolerance as the deleted in-process loop).
///
/// Pure (no I/O); `pub` for the integration test. graph-specs gates
/// only `pub struct/enum/trait/type`, so a `pub fn` needs no spec
/// entry (same rationale as `default_work_root`).
pub fn overrides_from_messages(
    team: &TeamTopology,
    target_role: &str,
    inbound: &[RoutedMessage],
) -> Option<PermitOverrides> {
    let mut resolved: Option<PermitOverrides> = None;
    for msg in inbound {
        fold_override_from_message(team, target_role, msg, &mut resolved);
    }
    resolved
}

/// Scan one inbound message for edges carrying `permit_overrides_from` into
/// `target_role`, deserialize the override when found, and fold it into
/// `resolved` (last-write-wins). Extracted from [`overrides_from_messages`]
/// to stay below the complexity wall.
fn fold_override_from_message(
    team: &TeamTopology,
    target_role: &str,
    msg: &RoutedMessage,
    resolved: &mut Option<PermitOverrides>,
) {
    for edge in team.message_graph.iter().filter(|e| {
        e.from.name.0 == msg.from && e.to.name.0 == target_role && e.permit_overrides_from.is_some()
    }) {
        let Some(key) = edge.permit_overrides_from.as_ref() else {
            continue;
        };
        let Some(value) = msg.payload.get(key) else {
            continue;
        };
        match serde_json::from_value::<PermitOverrides>(value.clone()) {
            Ok(po) => *resolved = Some(po),
            Err(e) => {
                tracing::warn!(
                    from = %msg.from,
                    to = %target_role,
                    key = %key,
                    error = %e,
                    "trace override message had override key but payload didn't deserialize"
                );
            }
        }
    }
}

/// FSM-side view of a brief's progression at iteration top of the
/// team-orchestration loop in `handle_brief`. Returns
/// `Some((shipped_set, fsm_retry_attempt))` while the FSM is in a
/// non-terminal state (`Walking` or transient `Submitted` / read
/// error), or `None` when the FSM has reached `Shipped`/`Failed` and
/// the caller MUST exit the outer loop.
///
/// - `shipped_set` — roles `Shipped` in the FSM's `Walking.evidence`.
///   The FSM is now the sole authority (phase 7b): the in-process
///   `shipped_roles` accumulator + the union are gone. The
///   `await_fsm_settled` barrier at the end of each loop iteration
///   guarantees the driver has consumed the prior batch before this
///   read, so there is no lag window to cover.
///
/// - `fsm_retry_attempt` — `Walking.retry.attempt` when in `Walking`,
///   `None` otherwise (`Submitted` or transient error). The caller
///   uses it directly as the rework-budget counter.
///
/// Terminal discriminator (issue #562): the pre-fix `_ => (empty,
/// None)` arm collapsed `Submitted` (transient, entry-node should
/// fire) and terminal `Shipped`/`Failed` (FSM is done, the outer
/// loop should stop) into the same empty-set return. The caller
/// could not tell them apart, so on terminal `Shipped` it kept
/// computing a ready-set from an empty `shipped_set` and respawned
/// the entry role into a workspace where the brief's commit had
/// already been merged — the respawn returned `no_changes`, and the
/// terminal `:state` was atomically rewritten from `Shipped` to
/// `Failed`. The actual work landed on `develop` (the shipper had
/// already opened + merged the auto/ PR before the post-terminal
/// respawn fired) but the dashboard's terminal-verdict view was
/// corrupted. `None` is now an explicit "stop the loop" signal.
///
/// Read errors yield `Some((empty, None))` with a WARN — a transient
/// Redis hiccup must not crash a brief; the empty-shipped-set path
/// fires the entry node, which the FSM's own state will correct on
/// the following settled iteration.
///
/// v2 finale (#539) helper.
async fn read_walking_view(
    conn: &mut ConnectionManager,
    brief_id: &BriefId,
    team: &TeamTopology,
) -> Option<(HashSet<RoleRef>, Option<u32>)> {
    let fsm_state = match read_brief_state(conn, brief_id).await {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!(
                brief = %brief_id,
                error = %e,
                "FSM state read failed; treating shipped-set as empty for this iteration"
            );
            None
        }
    };
    match fsm_state.as_ref().map(|r| &r.state) {
        Some(BriefState::Walking {
            evidence, retry, ..
        }) => {
            // NodeId in `Walking.evidence` is constructed from
            // `role.name.0` by the translator (lifecycle_ports.rs:165
            // and the `Some(_)` arm at :185); the inverse lookup is
            // name-keyed via team.roles.
            let fsm: HashSet<RoleRef> = team
                .roles
                .iter()
                .filter(|r| {
                    evidence
                        .get(&NodeId(r.name.0.clone()))
                        .map(|v| matches!(v, EventVerdict::Shipped))
                        .unwrap_or(false)
                })
                .cloned()
                .collect();
            Some((fsm, Some(retry.attempt)))
        }
        Some(BriefState::Shipped) | Some(BriefState::Failed { .. }) => None,
        _ => Some((HashSet::new(), None)),
    }
}

/// Compute the ready-set for one outer-loop iteration of `handle_brief`.
///
/// Reads the FSM walking view via [`read_walking_view`] and filters
/// `team.roles` down to those that (a) have not yet shipped and
/// (b) have all upstream roles shipped (`inbound_satisfied`). The
/// outer `Option` IS the rich signaling: `None` ⇒ the FSM has reached
/// a terminal state (`Shipped` / `Failed`) and the caller MUST
/// `break 'outer`. `Some((ready, retry))` ⇒ the FSM is still walking
/// (`ready` may be empty — that case is the caller's responsibility,
/// it is a distinct semantic from FSM-terminal exit; see #968 §2
/// Slice #3 boundary).
///
/// Extracted from `handle_brief` per issue #968 §2 Phase 2 (W13B).
pub(crate) async fn compute_ready(
    conn: &mut ConnectionManager,
    brief_id: &BriefId,
    team: &TeamTopology,
) -> Option<(Vec<RoleRef>, Option<u32>)> {
    let (shipped_set, fsm_retry_attempt) = read_walking_view(conn, brief_id, team).await?;
    let ready: Vec<RoleRef> = team
        .roles
        .iter()
        .filter(|r| !shipped_set.contains(*r))
        .filter(|r| inbound_satisfied(r, team, &shipped_set))
        .cloned()
        .collect();
    Some((ready, fsm_retry_attempt))
}

/// True iff every upstream role of `role` is in `shipped`. Roles with no
/// inbound edges are trivially satisfied.
fn inbound_satisfied(role: &RoleRef, team: &TeamTopology, shipped: &HashSet<RoleRef>) -> bool {
    team.inbound_roles(role)
        .iter()
        .all(|up| shipped.contains(*up))
}

/// Poll interval and total budget for [`await_fsm_settled`]. The
/// pre-fix budget of 50×100ms = 5s was empirically too short for the
/// projector's observed settle latency on `agentry-self-host-v0`
/// briefs (orchestratord log on every trivial-doc brief 2026-05-15
/// showed `await_fsm_settled timed out after ~5s` between coder
/// `Shipped` and a respawn of the same role 6+ minutes later, which
/// the second-run coder correctly emitted `no_changes` on — discarding
/// the first run's commit). The budget is raised here to comfortably
/// exceed observed settle times; timeout is now a hard failure of the
/// brief (see [`await_fsm_settled`]).
const AWAIT_FSM_SETTLED_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(200);
const AWAIT_FSM_SETTLED_BUDGET_TICKS: u32 = 3000; // 200ms × 3000 = 600s (10min)

/// Bounded poll until the FSM driver has settled w.r.t. the
/// just-completed batch (see [`fsm_settled`] for the per-outcome
/// settle conditions). The team-orchestration loop calls this at the
/// end of each iteration so the next iteration's `read_walking_view`
/// reads FSM state that already reflects this batch — replacing the
/// deleted in-process `shipped_roles`/`reworks_used` union.
///
/// `state_projector_cursor` cannot gate this (synthetic `step-N`, not
/// a trace id — lifecycle_driver.rs:45-47), so the barrier is
/// content-based via `fsm_settled`. Bounded by
/// [`AWAIT_FSM_SETTLED_BUDGET_TICKS`] × [`AWAIT_FSM_SETTLED_POLL_INTERVAL`]
/// = ~10 minutes total. Returns `true` when the FSM has settled,
/// `false` on timeout.
///
/// On timeout the caller MUST fail the brief: proceeding to the next
/// `read_walking_view` with stale `Walking.evidence` causes the loop
/// to respawn an already-`Shipped` role (the FSM has not yet recorded
/// the verdict), and the second run correctly judges `no_changes` and
/// fails the team — discarding the first run's valid commit. That
/// pre-fix behavior was the root cause of every trivial-doc brief
/// failure on `agentry-self-host-v0` after #559 landed.
pub(crate) async fn await_fsm_settled(
    conn: &mut ConnectionManager,
    brief_id: &BriefId,
    started_attempt: u32,
    expect_shipped: &[RoleRef],
    had_rework: bool,
) -> bool {
    for _ in 0..AWAIT_FSM_SETTLED_BUDGET_TICKS {
        let state = match read_brief_state(conn, brief_id).await {
            Ok(Some(rec)) => rec.state,
            Ok(None) => BriefState::Submitted,
            Err(e) => {
                tracing::warn!(
                    brief = %brief_id,
                    error = %e,
                    "await_fsm_settled state read failed; retrying"
                );
                tokio::time::sleep(AWAIT_FSM_SETTLED_POLL_INTERVAL).await;
                continue;
            }
        };
        if fsm_settled(&state, started_attempt, expect_shipped, had_rework) {
            return true;
        }
        tokio::time::sleep(AWAIT_FSM_SETTLED_POLL_INTERVAL).await;
    }
    tracing::warn!(
        brief = %brief_id,
        had_rework,
        "await_fsm_settled timed out after ~10min; FSM driver did not settle — caller will fail brief"
    );
    false
}

/// Has the FSM driver "settled" with respect to a just-completed
/// batch? The team-orchestration loop and `lifecycle_driver::
/// projector_task` are independent async tasks: the loop dispatches a
/// batch and observes agent outcomes, while the driver independently
/// consumes the trace and drives the FSM. Before the loop recomputes
/// its ready-set from FSM `Walking.evidence` (phase 7b, FSM-only),
/// it must wait until the driver has consumed this batch's terminal
/// events — otherwise it reads stale evidence.
///
/// `state_projector_cursor` cannot serve as the barrier: it is a
/// synthetic `step-N` counter (lifecycle_driver.rs:45-47,76-77 — the
/// real trace-id cursor is L.3b-deferred), uncorrelatable with trace
/// entry ids. So the barrier is **content-based** and must branch on
/// the batch's outcome, which `handle_brief` knows:
///
/// - Terminal (`Shipped`/`Failed`) → the FSM has decided; settled.
/// - Rework batch (`had_rework`) → the FSM resets evidence to empty
///   and bumps `retry.attempt` on the `ReworkNeeded`/`Failed`
///   `RoleDone` (lifecycle.rs:516-519). Emptied evidence is
///   indistinguishable from "not yet consumed" by evidence alone, so
///   the settle signal is `retry.attempt > started_attempt`.
/// - Advance batch → settled when every role in `expect_shipped` is
///   `Shipped` in `evidence`.
/// - `Submitted` → never settled (the FSM has not started the walk).
///
/// Pure (no I/O) so the decision is unit-testable without a live
/// Redis stream; the async poll wrapper (phase 7b) calls this each
/// tick. `pub fn` → no graph-specs entry (only `pub struct/enum/
/// trait/type` are gated, per specs/dialect.md — same as
/// `default_work_root` / `group_messages_by_role`).
#[must_use]
pub fn fsm_settled(
    state: &BriefState,
    started_attempt: u32,
    expect_shipped: &[RoleRef],
    had_rework: bool,
) -> bool {
    match state {
        BriefState::Shipped | BriefState::Failed { .. } => true,
        BriefState::Submitted => false,
        BriefState::Walking {
            evidence, retry, ..
        } => {
            if had_rework {
                retry.attempt > started_attempt
            } else {
                expect_shipped.iter().all(|r| {
                    evidence
                        .get(&NodeId(r.name.0.clone()))
                        .map(|v| matches!(v, EventVerdict::Shipped))
                        .unwrap_or(false)
                })
            }
        }
    }
}

/// Brief-level context threaded into [`prepare_runs`] — groups the
/// four driver-level references shared across every iteration so the
/// function signature stays well under the argument limit.
pub(crate) struct RunPreparationCtx<'a> {
    pub(crate) brief: &'a Brief,
    pub(crate) team: &'a TeamTopology,
    pub(crate) signing_key: &'a SigningKey,
    pub(crate) cfg: &'a orchestrator_infra::Config,
}

/// Setup phase (serial): fetch role records, allocate workspace if
/// needed, mint+narrow+sign permits, build per-role TeamContexts.
///
/// Returns a `Vec<RoleRun>` aligned with `ready` (same iteration
/// order). Short-circuits on the first infrastructure error
/// (fetch_role, repo_resolution::resolve_repo_for_brief, workspace::allocate,
/// mint_permit, permit::sign) — preserves the inline `?`-propagation
/// semantics this extraction replaced. `workspace` is borrowed
/// mutably so the lazy allocation on the FIRST role that declares a
/// `workspace_mount` is observed by the caller across iterations.
///
/// `pub(crate)` for in-crate test surface.
pub(crate) async fn prepare_runs(
    conn: &mut ConnectionManager,
    ctx: RunPreparationCtx<'_>,
    ready: &[RoleRef],
    workspace: &mut Option<BriefWorkspace>,
    trace_msgs_by_role: &HashMap<String, Vec<RoutedMessage>>,
) -> Result<Vec<RoleRun>> {
    let mut runs: Vec<RoleRun> = Vec::with_capacity(ready.len());
    for role_ref in ready {
        tracing::info!(brief = %ctx.brief.id, role = %role_ref.name, "prepare_runs: fetching role definition");
        let role = redis_io::fetch_role(conn, &role_ref.name, role_ref.version).await?;
        tracing::info!(brief = %ctx.brief.id, role = %role_ref.name, "prepare_runs: fetch_role returned");

        if role.workspace_mount.is_some() && workspace.is_none() {
            tracing::info!(brief = %ctx.brief.id, role = %role_ref.name, "prepare_runs: workspace not yet allocated, resolving repo + allocating");
            let repo =
                crate::repo_resolution::resolve_repo_for_brief(ctx.brief, conn, ctx.cfg).await?;
            tracing::info!(brief = %ctx.brief.id, role = %role_ref.name, has_repo = repo.is_some(), "prepare_runs: resolve_repo_for_brief returned, entering workspace::allocate");
            let ws = workspace::allocate(
                &ctx.brief.id,
                repo.as_ref().map(|(u, b)| (u.as_str(), b.as_str())),
            )
            .await?;
            tracing::info!(
                brief = %ctx.brief.id,
                path = %ws.host_path.display(),
                worktree = repo.is_some(),
                "allocated brief workspace"
            );
            *workspace = Some(ws);
        }

        let mut permit = crate::permit::mint_permit(ctx.brief, &role)?;
        // #539 phase 6: permit-narrowing override resolved from the
        // trace-reconstructed inbound messages (the per-iteration
        // `trace_msgs_by_role` slice for this role), NOT an
        // in-process `overrides_for` accumulator. Equivalence pinned
        // by tests/messages_by_role.rs.
        if let Some(o) = overrides_from_messages(
            ctx.team,
            &role.name.0,
            trace_msgs_by_role
                .get(&role.name.0)
                .map(Vec::as_slice)
                .unwrap_or(&[]),
        ) {
            apply_overrides(&mut permit, &o);
            tracing::info!(
                brief = %ctx.brief.id,
                role = %role_ref.name,
                overrides = ?o,
                "applied permit overrides from upstream (trace-derived)"
            );
        }
        permit_mod::sign(&mut permit, ctx.signing_key)?;

        // v2 finale (#539 phase 5b): the role's inbox is now read
        // from the trace stream (via the per-iteration
        // `trace_msgs_by_role` derivation), NOT the in-process
        // `all_messages` accumulator. The equivalence is pinned by
        // `tests/messages_by_role.rs` (#539 phase 5a) — the
        // trace-derived slice reproduces exactly what
        // `all_messages.iter().filter(|m| m.to == role).cloned()`
        // produced. `all_messages` is still WRITTEN below (rework
        // synthetic findings message + `finalize_shipped_team`
        // chain-trigger consume it); phase 5c migrates those two
        // off it and deletes the Vec.
        let team_ctx = TeamContext {
            messages: trace_msgs_by_role
                .get(&role.name.0)
                .cloned()
                .unwrap_or_default(),
        };

        // The declared workspace source: resolved once here at the composition
        // root off the allocator's result (which carries the clone's git
        // identity), gated on the role actually mounting a workspace. A
        // repo-backed clone declares `GitClone` (portable — a cluster backend
        // clones it natively); a scratch role declares `HostBind`. The backend
        // re-derives the realised host bind from the brief id, so only this
        // declaration crosses the port (§6/§16).
        let workspace_source = if role.workspace_mount.is_some() {
            workspace.as_ref().map(BriefWorkspace::declared_source)
        } else {
            None
        };

        runs.push(RoleRun {
            role_ref: role_ref.clone(),
            role,
            permit,
            team_ctx,
            workspace_source,
        });
    }
    Ok(runs)
}

/// Concurrent fan-out: each role is dispatched through the Executor
/// port. The executor owns its own Redis connection, so the per-role
/// ConnectionManager cloning the spawner path required is gone.
pub(crate) async fn fan_out_runs<E: Executor + ?Sized>(
    executor: &E,
    runs: &[RoleRun],
    brief: &Brief,
    cfg: &orchestrator_infra::Config,
    resolved_profile: &Option<orchestrator_types::Profile>,
) -> Vec<Result<orchestrator_types::RunOutcome>> {
    let futs: Vec<_> = runs
        .iter()
        .map(|run| {
            // resource_class / locality are placement / resource INTENT;
            // LocalPodman ignores them, so Bulk is the workstation default
            // — threading real intent from the topology is future work.
            let spec = orchestrator_types::RoleSpec {
                brief: brief.clone(),
                role_kind: run.role_ref.clone(),
                permit: run.permit.clone(),
                resource_class: orchestrator_types::ResourceClass::Bulk,
                locality: orchestrator_types::Locality::Bulk,
                team_context: run.team_ctx.clone(),
                profile: resolved_profile.clone(),
                workspace_source: run.workspace_source.clone(),
                default_forge_host: cfg.forge.default_host.clone(),
                forge_tls_insecure: cfg.forge.tls_insecure,
                default_cluster_window_seconds: cfg.dreaming.cluster_window_seconds,
            };
            async move {
                // The resolved role record was fetched once by `prepare_runs`
                // and carried on `RoleRun`; hand it to the adapter so it does
                // not re-fetch (RFC-declarative-workloads §6/§16).
                let handle = executor.dispatch(spec, &run.role).await?;
                executor.await_outcome(&handle).await
            }
        })
        .collect();
    // The `Executor` port speaks `ExecutorError` (kernel-side, infra-free);
    // the driver speaks `orchestrator_infra::Error`. Translate at the boundary
    // via the `From` bridge — behaviour-neutral (the caller reads Display).
    join_all(futs)
        .await
        .into_iter()
        .map(|r| r.map_err(orchestrator_infra::Error::from))
        .collect()
}

/// Format the operator-visible `team_failure_detail` string for a
/// terminally-failed role. Includes the verdict's `reason` field when
/// present (typically the spawner-prefixed `cause:<slug>` propagated
/// from the runner's `DoneReason.cause`, see issues #1176 / #1189) so
/// the brief's terminal `:state` write carries the diagnostic slug
/// alongside the role name. When the runner emitted Failed with no
/// reason (legacy or substrate-level failures), falls back to the
/// historical bare `<role> verdict=Failed` shape so existing log-grep
/// callers stay unbroken.
///
/// `pub` (not `pub(crate)`) so the wire form is lockable from
/// integration tests in `tests/` — the formatted string is the
/// operator-visible failure surface and any drift would silently
/// break log-grep, dashboards, and downstream classifiers.
pub fn format_failure_detail(role: &RoleRef, reason: Option<&str>) -> String {
    match reason.filter(|r| !r.is_empty()) {
        Some(r) => format!("{} verdict=Failed reason={r}", role.name),
        None => format!("{} verdict=Failed", role.name),
    }
}

/// Routing decision for a Failed verdict on a judge-tier role
/// (INV-JudgeNoDoneEventRespawnOnce, brief_retry_budget.md ## RetryBudget).
enum JudgeNoDoneEventRoute {
    /// Not a no-done-event failure, or this is the entry node (coder tier):
    /// route through the normal failure path unchanged.
    NotApplicable,
    /// First no-done-event death for this node in this attempt: budget-
    /// neutral respawn. Carries the attribution string for infra_blocker.
    FirstDeathRespawn { attribution: String },
    /// Second no-done-event death for this node in this attempt: terminal
    /// AcceptanceFailed. Carries the combined detail (both attributions).
    SecondDeathTerminal { detail: String },
}

/// Classify a Failed verdict for the judge no-done-event respawn path
/// (INV-JudgeNoDoneEventRespawnOnce). Pure (no I/O): reads and mutates
/// `judge_no_done_respawned` in-place to track the per-node count.
///
/// Returns `NotApplicable` when the verdict is not a no-done-event failure
/// or when the role is the entry node (coder tier — out of scope per the INV).
/// Returns `FirstDeathRespawn` on the first death (records the attribution),
/// `SecondDeathTerminal` on the second (combines both attributions in detail).
fn classify_judge_no_done_event(
    role: &orchestrator_types::RoleRef,
    reason: Option<&str>,
    team: &orchestrator_types::TeamTopology,
    judge_no_done_respawned: &mut HashMap<String, String>,
) -> JudgeNoDoneEventRoute {
    if !crate::outcome_processing::is_no_done_event_verdict(reason) {
        return JudgeNoDoneEventRoute::NotApplicable;
    }
    // Entry node (coder tier) is out of scope — coder deaths belong to
    // the recon/rework machinery (INV-JudgeNoDoneEventRespawnOnce).
    if team.incoming(role).is_empty() {
        return JudgeNoDoneEventRoute::NotApplicable;
    }
    let attr = reason.unwrap_or("").to_string();
    match judge_no_done_respawned.get(&role.name.0) {
        None => {
            judge_no_done_respawned.insert(role.name.0.clone(), attr.clone());
            JudgeNoDoneEventRoute::FirstDeathRespawn { attribution: attr }
        }
        Some(first_attr) => {
            let detail = format!(
                "cause:no_done_event (2nd death, terminal); first: {first_attr}; second: {attr}"
            );
            JudgeNoDoneEventRoute::SecondDeathTerminal { detail }
        }
    }
}

/// Emit an advisory `InfraBlocker` trace event for a judge role's
/// first no-done-event death (INV-JudgeNoDoneEventRespawnOnce). Non-terminal
/// and budget-neutral — mirrors the member infra-blocker construction
/// (executor/localpodman.rs `surface_member_infra_blocker`). Best-effort:
/// trace write failure is logged WARN, not propagated.
async fn emit_judge_no_done_event_infra_blocker(
    conn: &mut ConnectionManager,
    brief_id: &BriefId,
    role: &orchestrator_types::RoleRef,
    attribution_reason: &str,
) {
    use crate::lifecycle_ports::TraceWriter;
    let detail = format!(
        "judge role {} died without done event (infra/external kill, respawning once budget-neutral): {attribution_reason}",
        role.name
    );
    let event =
        orchestrator_types::Event::new(orchestrator_types::EventKind::InfraBlocker { detail });
    let mut writer = crate::lifecycle_redis::RedisTraceWriter::new(conn.clone());
    if let Err(e) = writer.append(brief_id, role.name.0.as_str(), &event).await {
        tracing::warn!(
            brief = %brief_id,
            role = %role.name,
            error = %e,
            "judge no-done-event: infra_blocker trace append failed (best-effort)"
        );
    }
    tracing::info!(
        brief = %brief_id,
        role = %role.name,
        attribution = %attribution_reason,
        "judge role died without done event (first death); respawning budget-neutral"
    );
}

/// Emit an advisory `InfraBlocker` trace event and an attribution `Message`
/// for a coder role's no-done-event death (INV-CoderDeathConsumesRetry).
/// Best-effort: trace write failures are logged WARN, not propagated.
async fn emit_coder_death_attribution(
    conn: &mut ConnectionManager,
    brief_id: &BriefId,
    role: &RoleRef,
    attribution: &str,
) {
    use crate::lifecycle_ports::TraceWriter;
    let detail = format!(
        "coder role {} died without done event (process-level death, \
         consuming retry and resetting workspace): {attribution}",
        role.name
    );
    let infra_event =
        orchestrator_types::Event::new(orchestrator_types::EventKind::InfraBlocker { detail });
    let mut writer = crate::lifecycle_redis::RedisTraceWriter::new(conn.clone());
    if let Err(e) = writer
        .append(brief_id, role.name.0.as_str(), &infra_event)
        .await
    {
        tracing::warn!(
            brief = %brief_id,
            role = %role.name,
            error = %e,
            "coder death: infra_blocker trace append failed (best-effort)"
        );
    }
    let attr_msg = orchestrator_types::Event::new(orchestrator_types::EventKind::Message {
        to: role.name.0.clone(),
        payload: serde_json::json!({ "coder_death_attribution": attribution }),
    });
    if let Err(e) = writer
        .append(brief_id, "daemon-coder-death", &attr_msg)
        .await
    {
        tracing::warn!(
            brief = %brief_id,
            role = %role.name,
            error = %e,
            "coder death: attribution message trace append failed (best-effort)"
        );
    }
    tracing::info!(
        brief = %brief_id,
        role = %role.name,
        attribution,
        "coder role died without done event; consuming retry, resetting workspace"
    );
}

/// Inject a `BriefEvent::RoleDone(Failed)` into the FSM via the trace stream
/// (INV-CoderDeathConsumesRetry). This triggers the FSM's
/// `Walking + RoleDone(Failed)` → `rewind_to_entry` → `increment_or_fail`
/// path, consuming one retry attempt. The `attribution` string is encoded as
/// a Blocker `ReviewFinding` so `rewind_to_entry` populates
/// `prior_round_findings` for the respawned Walking state — mirroring how
/// rework findings reach a rework attempt. The lifecycle driver picks up the
/// injected event through `translate_event_payload`. Errors are logged at
/// ERROR; a failure here stalls the settle barrier but does not propagate.
async fn inject_coder_death_role_done(
    conn: &mut ConnectionManager,
    brief_id: &BriefId,
    role: &RoleRef,
    attribution: &str,
) {
    use orchestrator_types::lifecycle::BriefEvent;
    use orchestrator_types::{FindingOrigin, ReviewFinding, Severity};
    let finding = ReviewFinding {
        file: None,
        line: None,
        severity: Severity::Blocker,
        origin: FindingOrigin::Mechanical {
            tool: "daemon-coder-death".to_string(),
            rule: Some("INV-CoderDeathConsumesRetry".to_string()),
        },
        category: "coder_process_death".to_string(),
        message: format!(
            "coder role {} died without a done event (process-level death). Attribution: {attribution}",
            role.name
        ),
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    };
    let event = BriefEvent::RoleDone {
        node_id: orchestrator_types::NodeId(role.name.0.clone()),
        verdict: orchestrator_types::EventVerdict::Failed,
        findings: vec![finding],
        run_data: None,
    };
    if let Err(e) =
        crate::cli_decide::push_decide_event(conn, &brief_id.0, &event, "daemon-coder-death").await
    {
        tracing::error!(
            brief = %brief_id,
            role = %role.name,
            error = %e,
            "coder death: inject RoleDone(Failed) to FSM failed — brief may stall on settle barrier"
        );
    }
}

/// Handle each coder-tier no-done-event death in `coder_deaths`: emit the
/// advisory attribution trace, reset the workspace to its last committed state
/// (INV-CoderDeathConsumesRetry workspace-reset clause), and inject a
/// `RoleDone(Failed)` carrying the attribution as a Blocker finding so the FSM
/// populates `prior_round_findings` for the respawned Walking state. Extracted
/// from `handle_batch_outcomes` to reduce its cognitive complexity.
async fn apply_coder_deaths(
    conn: &mut ConnectionManager,
    brief_id: &BriefId,
    workspace: Option<&BriefWorkspace>,
    coder_deaths: &[(RoleRef, String)],
) {
    for (role, attribution) in coder_deaths {
        emit_coder_death_attribution(conn, brief_id, role, attribution).await;
        if let Some(ws) = workspace {
            if let Err(e) = workspace::reset_uncommitted(ws).await {
                tracing::warn!(
                    brief = %brief_id,
                    role = %role.name,
                    error = %e,
                    "coder death: workspace reset failed (proceeding to retry)"
                );
            }
        }
        inject_coder_death_role_done(conn, brief_id, role, attribution).await;
    }
}

/// Atomically write a terminal `BriefStateRecord` through the supplied
/// projector. The projector is responsible for the underlying
/// three-key Lua atomic write (state_log XADD, state SET, cursor SET).
/// Errors are logged at WARN — the team-orchestration outer loop's
/// terminal-disposition path must not propagate Redis hiccups, since
/// the brief's verdict is already decided and surfacing an error here
/// would mask a Shipped/Failed outcome with a generic handler error.
/// Public so `tests/lifecycle.rs` can drive the helper with the
/// in-memory projector and pin the terminal-record shape.
pub async fn write_team_terminal_state(
    projector: &mut (dyn StateProjector + Send),
    brief_id: &BriefId,
    state: BriefState,
    cursor: &str,
) {
    let record = BriefStateRecord {
        brief_id: brief_id.clone(),
        state,
        parent_brief_id: None,
        composition_role: None,
        at: now(),
    };
    if let Err(e) = projector.write(&record, cursor).await {
        tracing::warn!(
            brief = %brief_id.0,
            error = %e,
            cursor = %cursor,
            "team-orchestration: terminal :state atomic write failed",
        );
    }
}

/// Post-shipping finalize: read every chain-trigger brief into memory and
/// submit it to Redis BEFORE destroying the workspace. The ordering is
/// load-bearing — chain paths can point inside the workspace, so destroying
/// first would ENOENT every read. See the
/// `chain_trigger_runs_before_workspace_destruction` regression test.
pub(crate) async fn finalize_shipped_team(
    conn: &mut ConnectionManager,
    brief: &Brief,
    workspace: Option<BriefWorkspace>,
) -> Result<()> {
    // #539 phase 5c: chain-trigger paths are derived from the trace,
    // not an in-process accumulator. `chain_trigger::collect_chain_paths` scans the
    // brief payload plus every routed-message payload for
    // `next_brief_refs`; the routed messages are reconstructed from the
    // trace (the canonical source — spawner.rs:489 trace-persists every
    // agent `Message`, and the rework synthetic message is appended to
    // the trace at the rework dispatch site above). The grouped map is
    // flattened back to a flat `Vec<RoutedMessage>` since chain-path
    // extraction does not care which role a message was addressed to.
    let mut trace_reader = RedisTraceReader::new(conn.clone());
    let trace_messages: Vec<RoutedMessage> =
        lifecycle_driver::messages_by_role_from_trace(&mut trace_reader, &brief.id)
            .await
            .into_values()
            .flatten()
            .collect();
    for next_ref in crate::chain_trigger::collect_chain_paths(&brief.payload, &trace_messages) {
        if let Some(next_brief) = crate::chain_trigger::load_next_brief(&next_ref).await {
            redis_io::submit_brief(conn, &next_brief).await?;
            tracing::info!(
                from = %brief.id,
                next = %next_brief.id,
                path = %next_ref,
                "chain trigger: next brief submitted"
            );
        }
    }

    if let Some(ws) = workspace {
        // The team shipped — this finalize path only runs when team_shipped is
        // true, so the operator-visible verdict for this brief is "shipped".
        // Route through `disposition_for` to keep the daemon's teardown rule
        // aligned with the disposition table even as future verdict variants
        // (e.g. "review-blocked-*") are added.
        let disposition = workspace::disposition_for("shipped");
        if let Err(e) = workspace::destroy_with_disposition(&ws, disposition).await {
            tracing::warn!(
                brief = %brief.id,
                path = %ws.host_path.display(),
                error = %e,
                "workspace destroy failed"
            );
        } else {
            tracing::info!(
                brief = %brief.id,
                path = %ws.host_path.display(),
                ?disposition,
                "workspace teardown routed (team shipped)"
            );
        }
    }

    Ok(())
}

/// Partition a batch of failed roles, extracting entry-node (coder-tier)
/// no-done-event deaths before the judge partition
/// (INV-CoderDeathConsumesRetry, brief_retry_budget.md ## RetryBudget).
///
/// Returns `(remaining_failures, coder_deaths)`:
/// - `remaining_failures`: everything else — passed to
///   [`partition_judge_no_done_failures`] unchanged.
/// - `coder_deaths`: entry-node no-done-event deaths consumed via FSM
///   `RoleDone(Failed)` injection (retry-budget-consuming, distinct from the
///   budget-neutral judge respawn path).
///
/// `pub` so peer `tests/` can exercise the routing state machine directly
/// (INV-CoderDeathConsumesRetry regression tests in
/// `tests/groups/misc_domain/coder_death_retry.rs`).
#[allow(clippy::type_complexity)]
pub fn partition_coder_no_done_failures(
    failures: Vec<(RoleRef, Option<String>)>,
    team: &TeamTopology,
) -> (Vec<(RoleRef, Option<String>)>, Vec<(RoleRef, String)>) {
    let mut remaining: Vec<(RoleRef, Option<String>)> = Vec::new();
    let mut coder_deaths: Vec<(RoleRef, String)> = Vec::new();
    for (role, reason) in failures {
        if team.incoming(&role).is_empty()
            && crate::outcome_processing::is_no_done_event_verdict(reason.as_deref())
        {
            coder_deaths.push((role, reason.unwrap_or_default()));
        } else {
            remaining.push((role, reason));
        }
    }
    (remaining, coder_deaths)
}

/// Partition a batch of failed roles into regular failures and
/// judge-no-done-event first-death respawns
/// (INV-JudgeNoDoneEventRespawnOnce, brief_retry_budget.md ## RetryBudget).
///
/// Returns `(regular_failures, respawn_roles)`:
/// - `regular_failures`: feed into the existing rewound-subdag squash
///   check unchanged. Includes second-death no-done-event judge failures
///   (combined detail for the failure ledger).
/// - `respawn_roles`: first-death judge failures routed to budget-neutral
///   respawn. The caller emits the `infra_blocker` trace event for each
///   and lets the FSM's next `compute_ready` re-include the unshipped role.
///
/// `pub` so peer `tests/` can exercise the routing state machine directly
/// (INV-JudgeNoDoneEventRespawnOnce regression tests in
/// `tests/groups/misc_domain/judge_no_done_event_respawn.rs`).
#[allow(clippy::type_complexity)]
pub fn partition_judge_no_done_failures(
    failures: Vec<(RoleRef, Option<String>)>,
    team: &TeamTopology,
    judge_no_done_respawned: &mut HashMap<String, String>,
) -> (Vec<(RoleRef, Option<String>)>, Vec<(RoleRef, String)>) {
    let mut regular: Vec<(RoleRef, Option<String>)> = Vec::new();
    let mut respawn: Vec<(RoleRef, String)> = Vec::new();
    for (role, reason) in failures {
        match classify_judge_no_done_event(&role, reason.as_deref(), team, judge_no_done_respawned)
        {
            JudgeNoDoneEventRoute::NotApplicable => {
                regular.push((role, reason));
            }
            JudgeNoDoneEventRoute::FirstDeathRespawn { attribution } => {
                respawn.push((role, attribution));
            }
            JudgeNoDoneEventRoute::SecondDeathTerminal { detail } => {
                regular.push((role, Some(detail)));
            }
        }
    }
    (regular, respawn)
}

/// Handle a single brief end-to-end via DAG walk. Returns the brief's
/// terminal-verdict kind (Shipped or Failed) so the caller can drive the DOL
/// composer.
///
/// `pub` so the captain-decide steady-state integration test
/// (`tests/captain_accept_resumes_role_chain_test.rs`) can drive the function
/// with an in-memory `Spawner` and observe that the post-`CaptainAccepted`
/// outer-loop iteration re-fires and spawns the downstream role(s) — the
/// `pub` here is the only path to pin the bug fix that replaced the early
/// `return Ok(VerdictKind::Failed)` at the `self_review_disagreed` branch
/// with a polling loop that yields back to `'outer` when the FSM advances
/// to `Walking { run_data: RunData::None, .. }`.
#[tracing::instrument(skip_all, fields(brief = %brief.id))]
pub async fn handle_brief(
    conn: &mut ConnectionManager,
    executor: &(dyn Executor + Send + Sync),
    brief: &Brief,
    cfg: &orchestrator_infra::Config,
    signing_key: &SigningKey,
    forge_port: &dyn ForgePort,
) -> Result<VerdictKind> {
    let BriefSetup {
        team,
        resolved_profile,
    } = setup_brief(conn, brief, cfg, forge_port).await?;
    tracing::info!(brief = %brief.id, "handle_brief: setup_brief returned, entering outer loop");
    // #539 phase 5c/6: no in-process `all_messages` / `overrides_for`
    // accumulators — the trace stream is the single source of routed
    // messages, and permit-narrowing overrides resolve per-role from the
    // trace-reconstructed inbound messages at spawn time. The per-brief
    // walk state (workspace, team_shipped, failure detail) lives in
    // `BriefExecutionDriver::run` below.
    let driver = BriefExecutionDriver {
        executor,
        brief,
        team: &team,
        cfg,
        signing_key,
        resolved_profile: &resolved_profile,
    };
    driver.run(conn).await
}

/// Dispatched batch and its execution results for one
/// [`BriefExecutionDriver::handle_batch_outcomes`] call — groups the three
/// roles/outcomes slices that arrive together from the same `fan_out_runs`
/// call.
struct BatchOutcome<'a> {
    runs: &'a [RoleRun],
    outcomes: Vec<Result<orchestrator_types::RunOutcome>>,
    precondition_skipped: &'a [crate::precondition::PreconditionSkip],
}

impl<'a> BriefExecutionDriver<'a> {
    /// Drive the team's role-graph walk to a terminal verdict. Owns the
    /// outer DAG loop: each pass is one [`run_iteration`](Self::run_iteration),
    /// whose [`IterationOutcome`] maps onto `continue` / `break` /
    /// early-return; the loop exits to [`finalize`](Self::finalize), which
    /// writes the terminal `:state` and returns the verdict kind.
    async fn run(&self, conn: &mut ConnectionManager) -> Result<VerdictKind> {
        // Lazily allocated on the first role that declares a `workspace_mount`.
        let mut workspace: Option<BriefWorkspace> = None;
        // Final team-level outcome. `team_failure_detail` is captured on each
        // failure exit so the terminal `:state` write can name the failing
        // role (e.g. `"reviewer-claude-agentry verdict=Failed"`) — operators
        // read WHY without grepping the trace stream.
        let mut team_shipped = true;
        let mut team_failure_detail: Option<String> = None;
        // Driver-local per-node state for INV-JudgeNoDoneEventRespawnOnce:
        // tracks the first-death attribution for each judge node (role name →
        // first attribution reason). Cleared when `fsm_retry_attempt` advances
        // (new attempt = fresh respawn budget per-node). A daemon restart also
        // resets it — accepted best-effort per the INV.
        let mut judge_no_done_respawned: HashMap<String, String> = HashMap::new();
        let mut last_known_attempt: u32 = 0;
        loop {
            match self
                .run_iteration(
                    conn,
                    &mut workspace,
                    &mut judge_no_done_respawned,
                    &mut last_known_attempt,
                )
                .await?
            {
                IterationOutcome::Continue => continue,
                IterationOutcome::BreakShipped => break,
                IterationOutcome::BreakFailed(detail) => {
                    team_shipped = false;
                    team_failure_detail = Some(detail);
                    break;
                }
                IterationOutcome::ReturnFailed => return Ok(VerdictKind::Failed),
            }
        }
        self.finalize(conn, team_shipped, team_failure_detail, workspace)
            .await
    }

    /// Pre-dispatch container-binary SHA-freshness gate (EPIC #635 Slice C;
    /// RFC §9 verify-probe U1), relocated UP from `spawner::preflight` per
    /// RFC §11 so the substrate holds no daemon `StateProjector` and the spawner
    /// tree can move to `provisioning-podman` without depending on the daemon
    /// crates. For each run it fetches the role and compares the daemon's
    /// `BuildProvenance` marker against the runner binary's `--version`
    /// (`check_container_sha_freshness`). On mismatch it records the structured
    /// terminal `Failed{ContainerSHAStaleness}` state — the SHAs reach the audit
    /// trail, so the failure-motive clusterer and dashboard keep classifying it
    /// as `container_sha_staleness` — then returns the refusal error so the
    /// brief terminates before any container spawns, exactly as the in-spawner
    /// check did. Graceful degradation (marker missing / runner absent /
    /// `--version` unparseable) yields `None` and the spawn proceeds unchanged.
    async fn refuse_on_stale_runner(
        &self,
        conn: &mut ConnectionManager,
        runs: &[RoleRun],
    ) -> Result<()> {
        for run in runs {
            let role = redis_io::fetch_role(conn, &run.role_ref.name, run.role_ref.version).await?;
            if let Some(reason) =
                execution_podman::spawner::check_container_sha_freshness(&role, conn).await
            {
                tracing::warn!(
                    brief = %self.brief.id,
                    role = %run.role_ref.name,
                    reason = ?reason,
                    "spawn refused before dispatch: runner SHA stale"
                );
                let mut projector = RedisStateProjector::new(conn.clone(), self.brief.id.clone());
                write_team_terminal_state(
                    &mut projector,
                    &self.brief.id,
                    BriefState::Failed {
                        reason: reason.clone(),
                    },
                    "spawn-refused-sha-mismatch",
                )
                .await;
                return Err(Error::Spawn(format!("{reason:?}")));
            }
        }
        Ok(())
    }

    /// Register the brief's trace stream with the projector before dispatch
    /// (RFC §11): the `STREAMS_SET_KEY` and per-repo in-flight `sadd`s moved
    /// here from `spawner::announce_spawn` so the spawner tree carries no
    /// `orchestrator_observe` dependency when it relocates to
    /// `provisioning-podman`. The projector discovers streams by polling
    /// `STREAMS_SET_KEY` (`smembers` each tick) and `srem`s a brief on its
    /// terminal write — the daemon owns that registration/prune lifecycle, so
    /// registering daemon-side is the natural home. Idempotent (re-`sadd` per
    /// iteration is cheap); the per-repo in-flight index is best-effort (a miss
    /// must never fail the brief — it is a monitoring index, not a gate).
    async fn register_brief_streams(&self, conn: &mut ConnectionManager) -> Result<()> {
        let _: () = conn
            .sadd(
                orchestrator_observe::projector::STREAMS_SET_KEY,
                self.brief.id.0.as_str(),
            )
            .await?;
        if let Some(repo) = self.brief.target_repo() {
            let key = orchestrator_observe::projector::repo_inflight_key(&repo.slug());
            if let Err(e) = conn.sadd::<_, _, i64>(&key, self.brief.id.0.as_str()).await {
                tracing::warn!(
                    brief = %self.brief.id,
                    error = %e,
                    "repo inflight sadd failed (best-effort; dispatch unaffected)"
                );
            }
        }
        Ok(())
    }

    /// One pass of the team-orchestration DAG walk: read the ready set from
    /// the FSM, partition out precondition-elided roles, dispatch the
    /// runnable batch, process per-role outcomes, apply reworks, and block
    /// on the inter-iteration settle barrier. Returns the [`IterationOutcome`]
    /// the outer [`run`](Self::run) loop acts on.
    ///
    /// Load-bearing invariants preserved verbatim from the pre-decompose loop
    /// body (per `orchestration.md ## BriefExecutionDriver`): the FSM is the
    /// SOLE authority for shipped-status and `retry.attempt` (`compute_ready`
    /// reads `Walking.evidence`; `None` ⇒ FSM terminal ⇒ `BreakShipped` so a
    /// post-terminal pass never respawns an already-merged entry role, #562);
    /// precondition-elided roles are synthesized, never dropped (#1000); the
    /// settle barrier is mandatory and a barrier timeout fails the brief.
    async fn run_iteration(
        &self,
        conn: &mut ConnectionManager,
        workspace: &mut Option<BriefWorkspace>,
        judge_no_done_respawned: &mut HashMap<String, String>,
        last_known_attempt: &mut u32,
    ) -> Result<IterationOutcome> {
        let _t = std::time::Instant::now();
        let Some((ready, fsm_retry_attempt)) = compute_ready(conn, &self.brief.id, self.team).await
        else {
            return Ok(IterationOutcome::BreakShipped);
        };
        // Reset per-node respawn counts when the FSM advances to a new
        // attempt (rework cycle) — fresh attempt = fresh respawn budget
        // (INV-JudgeNoDoneEventRespawnOnce "once per attempt").
        let current_attempt = fsm_retry_attempt.unwrap_or(0);
        if current_attempt > *last_known_attempt {
            judge_no_done_respawned.clear();
            *last_known_attempt = current_attempt;
        }
        tracing::info!(brief = %self.brief.id, ready_count = ready.len(), "handle_brief: compute_ready returned");
        dispatch_latency::record_step(&self.brief.id, "compute_ready", _t);

        if ready.is_empty() {
            return Ok(IterationOutcome::BreakShipped);
        }

        // Issue #1000: partition ready into (runnable, precondition_skipped)
        // by evaluating each role's optional `precondition` against
        // brief.payload. Skipped roles get a synthesized RoleDone(Shipped)
        // pushed onto the trace stream (lifecycle projector folds it into
        // Walking.evidence) — saves the ~25 s per-container start cost for
        // ac-verifier-* roles when acceptance_criteria is absent. The runtime
        // degrade-to-shipped path inside the role binary
        // (ac_verifier_runner.rs:91-104) remains as the architectural backstop.
        let _t = std::time::Instant::now();
        let (runnable, precondition_skipped) =
            crate::precondition::partition_by_precondition(conn, self.brief, &ready).await?;
        tracing::info!(brief = %self.brief.id, runnable_count = runnable.len(), skipped_count = precondition_skipped.len(), "handle_brief: partition_by_precondition returned");
        dispatch_latency::record_step(&self.brief.id, "partition_by_precondition", _t);
        if !precondition_skipped.is_empty() {
            crate::precondition::synthesize_precondition_skip(
                conn,
                &self.brief.id,
                &precondition_skipped,
            )
            .await?;
        }
        if runnable.is_empty() {
            // Every ready role was elided by precondition. No batch to
            // dispatch; wait for the synthesised verdicts to land in
            // Walking.evidence and re-poll the ready-set on the next pass.
            let started_attempt = fsm_retry_attempt.unwrap_or(0);
            // await_fsm_settled wants RoleRef slices for FSM settle-tracking;
            // project the per-skip records to their role refs.
            let skipped_refs: Vec<RoleRef> = precondition_skipped
                .iter()
                .map(|s| s.role_ref.clone())
                .collect();
            let settled =
                await_fsm_settled(conn, &self.brief.id, started_attempt, &skipped_refs, false)
                    .await;
            if !settled {
                return Ok(IterationOutcome::BreakFailed(
                    "await_fsm_settled timed out after precondition-skip synthesis".to_string(),
                ));
            }
            return Ok(IterationOutcome::Continue);
        }

        // #539 phase 4: trace-derived inbox. Scan the trace stream once per
        // iteration and group routed messages by destination role; the
        // trace is the authoritative source of routed messages (#539 5c).
        let mut trace_reader = RedisTraceReader::new(conn.clone());
        let _t = std::time::Instant::now();
        let trace_msgs_by_role =
            lifecycle_driver::messages_by_role_from_trace(&mut trace_reader, &self.brief.id).await;
        tracing::info!(brief = %self.brief.id, role_count = trace_msgs_by_role.len(), "handle_brief: messages_by_role_from_trace returned");
        dispatch_latency::record_step(&self.brief.id, "messages_by_role_from_trace", _t);
        tracing::info!(brief = %self.brief.id, "handle_brief: entering prepare_runs");

        let _t = std::time::Instant::now();
        let runs = prepare_runs(
            conn,
            RunPreparationCtx {
                brief: self.brief,
                team: self.team,
                signing_key: self.signing_key,
                cfg: self.cfg,
            },
            &runnable,
            workspace,
            &trace_msgs_by_role,
        )
        .await?;
        dispatch_latency::record_step(&self.brief.id, "prepare_runs", _t);

        // Pre-dispatch SHA-freshness gate (RFC §11): relocated UP from
        // `spawner::preflight` so the substrate no longer holds a daemon
        // `StateProjector`. Refuses the brief before any spawn when a runner
        // binary is stale, writing the structured terminal state daemon-side.
        self.refuse_on_stale_runner(conn, &runs).await?;

        // Register the brief's trace stream with the projector before dispatch
        // (RFC §11): the `STREAMS_SET_KEY` + per-repo in-flight `sadd`s moved
        // here from `spawner::announce_spawn` so the substrate carries no
        // `orchestrator_observe` dependency.
        self.register_brief_streams(conn).await?;

        let outcomes = fan_out_runs(
            self.executor,
            &runs,
            self.brief,
            self.cfg,
            self.resolved_profile,
        )
        .await;

        self.handle_batch_outcomes(
            conn,
            workspace,
            BatchOutcome {
                runs: &runs,
                outcomes,
                precondition_skipped: &precondition_skipped,
            },
            fsm_retry_attempt,
            judge_no_done_respawned,
        )
        .await
    }

    /// Outcome + rework + failures + settle barrier for one dispatched batch.
    /// Extracted from [`run_iteration`] along the phase boundary after
    /// `fan_out_runs`.
    ///
    /// Outcome processing pass: classify each role's verdict, handling the
    /// F6 self-review-disagreed escalation in-place. See
    /// `outcome_processing::process_outcomes` for the F6 detail; here we
    /// dispatch on the three return paths.
    ///
    /// Reworks: rewind to the single upstream. v2 finale (#539 phase 7b):
    /// the FSM's `Walking.retry.attempt` is the sole rework counter; the
    /// settle barrier guarantees `fsm_retry_attempt` reflects the prior
    /// batch, so it is used directly without a local mirror.
    ///
    /// Failures: only fatal if not already part of an active rewind sub-DAG
    /// (the failure is squashed and the role re-fires once its upstream
    /// re-ships). The role's `Verdict.reason` (typically a `cause:<slug>`
    /// from the runner's `DoneReason.cause`, #1176 / #1189) is appended to
    /// the detail when present so the terminal `:state` carries the diagnostic
    /// slug, not just the role name.
    ///
    /// #539 phase 7b sync barrier: wait until the FSM driver has consumed
    /// this batch before the next pass's `compute_ready` reads
    /// `Walking.evidence`. On timeout the brief MUST fail: proceeding with
    /// stale evidence respawns an already-shipped role whose second-run
    /// coder emits `no_changes` and fails the team — discarding the first
    /// run's valid commit (root cause of every trivial-doc brief failure
    /// on `agentry-self-host-v0` between #559 landing and this fix).
    /// Issue #1000 / #1193: include precondition-skipped roles in
    /// `expect_shipped` so the next pass sees evidence reflecting BOTH the
    /// dispatched batch and the synthesised skips.
    /// Accepts `judge_no_done_respawned` (driver-local per-node state for
    /// INV-JudgeNoDoneEventRespawnOnce) so the respawn tracker persists
    /// across iterations within the same driver incarnation.
    async fn handle_batch_outcomes(
        &self,
        conn: &mut ConnectionManager,
        workspace: &mut Option<BriefWorkspace>,
        batch: BatchOutcome<'_>,
        fsm_retry_attempt: Option<u32>,
        judge_no_done_respawned: &mut HashMap<String, String>,
    ) -> Result<IterationOutcome> {
        let (shipped_in_batch, reworks, failures) =
            match crate::outcome_processing::process_outcomes(
                batch.runs,
                batch.outcomes,
                self.brief,
                conn,
                workspace,
            )
            .await?
            {
                OutcomeProcessing::Classified {
                    shipped_in_batch,
                    reworks,
                    failures,
                } => (shipped_in_batch, reworks, failures),
                OutcomeProcessing::F6YieldedToFsmAdvance => return Ok(IterationOutcome::Continue),
                OutcomeProcessing::F6CaptainRejected => return Ok(IterationOutcome::ReturnFailed),
            };

        let effective_reworks_used = fsm_retry_attempt.unwrap_or(0);
        let started_attempt = fsm_retry_attempt.unwrap_or(0);

        // INV-CoderDeathConsumesRetry: extract entry-node no-done-event deaths
        // before the judge partition. Coder deaths consume the retry budget via
        // FSM injection, unlike judges which are budget-neutral.
        let (failures_after_coder, coder_deaths) =
            partition_coder_no_done_failures(failures, self.team);
        apply_coder_deaths(conn, &self.brief.id, workspace.as_ref(), &coder_deaths).await;
        let had_rework = !reworks.is_empty() || !coder_deaths.is_empty();
        let rewound_subdags: HashSet<RoleRef> = match crate::rework_dispatch::dispatch_reworks(
            reworks,
            self.brief,
            self.team,
            effective_reworks_used,
            fsm_retry_attempt,
            conn,
        )
        .await?
        {
            ReworkOutcome::Dispatched { rewound_subdags } => rewound_subdags,
            ReworkOutcome::BudgetExhaustedOrNoUpstream { detail } => {
                return Ok(IterationOutcome::BreakFailed(detail));
            }
        };

        // INV-JudgeNoDoneEventRespawnOnce: partition REMAINING failures (coder
        // deaths already extracted) into judge no-done-event deaths (first →
        // budget-neutral respawn; second → terminal) vs. regular failures.
        let (regular_failures, respawn_roles) = partition_judge_no_done_failures(
            failures_after_coder,
            self.team,
            judge_no_done_respawned,
        );

        for (role, attribution) in &respawn_roles {
            emit_judge_no_done_event_infra_blocker(conn, &self.brief.id, role, attribution).await;
        }

        for (failed_role, failed_reason) in &regular_failures {
            if !rewound_subdags.contains(failed_role) {
                return Ok(IterationOutcome::BreakFailed(format_failure_detail(
                    failed_role,
                    failed_reason.as_deref(),
                )));
            }
        }

        let mut expect_shipped: Vec<RoleRef> =
            Vec::with_capacity(shipped_in_batch.len() + batch.precondition_skipped.len());
        expect_shipped.extend(shipped_in_batch.iter().cloned());
        expect_shipped.extend(
            batch
                .precondition_skipped
                .iter()
                .map(|s| s.role_ref.clone()),
        );
        let settled = await_fsm_settled(
            conn,
            &self.brief.id,
            started_attempt,
            &expect_shipped,
            had_rework,
        )
        .await;
        if !settled {
            return Ok(IterationOutcome::BreakFailed(format!(
                "fsm_settled barrier timeout after ~10min (started_attempt={started_attempt} \
                 had_rework={had_rework} expect_shipped={expect_shipped_count})",
                expect_shipped_count = expect_shipped.len()
            )));
        }
        Ok(IterationOutcome::Continue)
    }

    /// First-terminal-wins write for the `AcceptanceFailed` disposition.
    /// Reads the current `:state`; if it is already terminal `Failed`
    /// (operator `AbortRequested` or reaper `BudgetExhausted`), logs a
    /// debug line and skips the write so the existing reason is preserved.
    /// Otherwise writes the `AcceptanceFailed` state and emits the terminal
    /// verdict exactly as the pre-extraction path did.
    async fn write_team_terminal_state_first_wins(
        &self,
        conn: &mut ConnectionManager,
        detail: String,
    ) {
        let failed_state = BriefState::Failed {
            reason: Reason::AcceptanceFailed { detail },
        };
        if let Ok(Some(rec)) = read_brief_state(conn, &self.brief.id).await {
            if matches!(rec.state, BriefState::Failed { .. }) {
                tracing::debug!(
                    brief = %self.brief.id,
                    "team-orchestration: :state already terminal Failed; skipping AcceptanceFailed write (first-terminal-wins)"
                );
                return;
            }
        }
        let mut projector = RedisStateProjector::new(conn.clone(), self.brief.id.clone());
        write_team_terminal_state(
            &mut projector,
            &self.brief.id,
            failed_state.clone(),
            "team-orchestration-failed",
        )
        .await;
        if let Err(e) = crate::lifecycle_driver::emit_terminal_verdict(
            conn,
            &self.brief.id,
            &failed_state,
            None,
        )
        .await
        {
            tracing::error!(
                brief = %self.brief.id,
                error = %e,
                "team-orchestration: terminal Failed verdict emission failed"
            );
        }
    }

    /// Post-loop terminal disposition. Confirms the terminal role actually
    /// shipped (the FSM is the authority), then atomically writes the
    /// terminal `BriefState` to `:state` BEFORE returning: Failed →
    /// `emit_terminal_verdict` + workspace handoff to the FSM driver's
    /// `cleanup_failed_brief` (EPIC #246); Shipped → defensive verdict
    /// emission + `finalize_shipped_team` (the chain-trigger runs BEFORE
    /// workspace destruction because chain paths can live inside the
    /// workspace). Invariants per `orchestration.md ## BriefExecutionDriver`.
    async fn finalize(
        &self,
        conn: &mut ConnectionManager,
        mut team_shipped: bool,
        mut team_failure_detail: Option<String>,
        mut workspace: Option<BriefWorkspace>,
    ) -> Result<VerdictKind> {
        // Success requires the terminal role to have shipped — read from the
        // FSM (the in-process `shipped_roles` is deleted, #539 7b). The walker
        // only reaches `BriefState::Shipped` when the terminal node ships; a
        // non-terminal `Walking` with the terminal role already `Shipped` in
        // evidence is the equivalent pre-collapse success signal. Anything
        // else is a non-ship.
        if team_shipped {
            let terminal_shipped = match read_brief_state(conn, &self.brief.id).await {
                Ok(Some(rec)) => match rec.state {
                    BriefState::Shipped => true,
                    BriefState::Walking { evidence, .. } => evidence
                        .get(&NodeId(self.team.terminal_role.name.0.clone()))
                        .map(|v| matches!(v, EventVerdict::Shipped))
                        .unwrap_or(false),
                    _ => false,
                },
                Ok(None) => false,
                Err(e) => {
                    tracing::warn!(
                        brief = %self.brief.id,
                        error = %e,
                        "terminal-role FSM read failed; treating as non-ship"
                    );
                    false
                }
            };
            if !terminal_shipped {
                team_shipped = false;
                team_failure_detail = Some(format!(
                    "terminal role {} did not ship",
                    self.team.terminal_role.name
                ));
            }
        }

        // Bail early on team failure — no chain-trigger. The workspace is
        // intentionally NOT torn down here: the lifecycle FSM's
        // `lifecycle_driver::cleanup_failed_brief` is the canonical
        // terminal-Failed cleanup site (L.4 / EPIC #246). The log message
        // names that handoff so an operator grepping the log finds where
        // cleanup actually runs.
        if !team_shipped {
            let detail = team_failure_detail.clone().unwrap_or_else(|| {
                "team-orchestration declared failure without per-role detail".to_string()
            });
            self.write_team_terminal_state_first_wins(conn, detail.clone())
                .await;
            if let Some(ws) = workspace.take() {
                tracing::info!(
                    brief = %self.brief.id,
                    path = %ws.host_path.display(),
                    detail = %detail,
                    "workspace handoff: lifecycle FSM driver cleans up on terminal Failed"
                );
            }
            return Ok(VerdictKind::Failed);
        }

        // Atomically write `BriefState::Shipped` to `:state` BEFORE returning,
        // so the reaper does not fire BudgetExhausted on a shipped brief whose
        // workspace was torn down while the FSM driver was still parked.
        {
            let mut projector = RedisStateProjector::new(conn.clone(), self.brief.id.clone());
            write_team_terminal_state(
                &mut projector,
                &self.brief.id,
                BriefState::Shipped,
                "team-orchestration-shipped",
            )
            .await;
        }
        // Defensive Shipped verdict emission. The FSM-driven projector_task
        // ALSO emits Shipped on the transition; the SETNX inside
        // `emit_terminal_verdict` prevents double-emission — whichever path
        // emits first wins.
        if let Err(e) = crate::lifecycle_driver::emit_terminal_verdict(
            conn,
            &self.brief.id,
            &BriefState::Shipped,
            None,
        )
        .await
        {
            tracing::error!(
                brief = %self.brief.id,
                error = %e,
                "team-orchestration: terminal Shipped verdict emission failed (defensive)"
            );
        }

        // Chain-trigger BEFORE workspace destruction: chain paths often live
        // INSIDE the workspace (e.g. planner emits next_brief_refs into
        // <workspace>/planner-children/), so file reads must complete while
        // the workspace still exists.
        finalize_shipped_team(conn, self.brief, workspace.take()).await?;

        Ok(VerdictKind::Shipped)
    }
}
