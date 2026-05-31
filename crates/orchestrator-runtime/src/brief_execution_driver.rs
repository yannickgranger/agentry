use crate::executor::Executor;
use crate::lifecycle_driver;
use crate::lifecycle_ports::{StateProjector, TraceWriter};
use crate::lifecycle_redis::{
    read_brief_state, RedisStateProjector, RedisTraceReader, RedisTraceWriter,
};
use crate::outcome_processing::OutcomeProcessing;
use crate::permit as permit_mod;
use crate::rework_dispatch::ReworkOutcome;
use crate::workspace::{self, BriefWorkspace};
use ed25519_dalek::SigningKey;
use ed25519_dalek::VerifyingKey;
use futures::future::join_all;
use orchestrator_infra::{redis_io, Error, Result};
use orchestrator_types::lifecycle::{BriefState, BriefStateRecord, Reason};
use orchestrator_types::{
    apply_overrides, now, Brief, BriefId, EventKind, EventVerdict, NodeId, PermitOverrides,
    RoleRef, RoutedMessage, TeamContext, TeamTopology, VerdictKind, WorkPermit,
};
use redis::aio::ConnectionManager;
use std::collections::{HashMap, HashSet};

/// Marker type that anchors the `orchestration.md ##
/// BriefExecutionDriver` spec H2 against the per-brief
/// team-orchestration loop in [`handle_brief`]. RFC v4 step 8 — the
/// BriefExecutionDriver concept describes the per-brief responsibility
/// of walking the team's role graph from entry to terminal verdict
/// (spawning role-runners, routing messages between roles per the
/// topology's `message_graph`, observing per-role verdicts, applying
/// the rework loop). The marker exists so graph-specs can resolve the
/// H2 to a pub item; a future PR may refactor [`handle_brief`] into an
/// impl block on this type.
///
/// `#[allow(dead_code)]` is the council-ratified post-review P5c
/// signal — see `crate::brief_sequencer::BriefSequencer` for the rationale.
#[allow(dead_code)]
pub struct BriefExecutionDriver;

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
    forge_client: &reqwest::Client,
) -> Result<BriefSetup> {
    let team = redis_io::fetch_team(conn, &brief.topology).await?;

    // Slice I/2b — fetch `.agentry/profile.toml` from target_repo via the
    // forge contents API. Slice I/2c threads the resolved profile through
    // to the spawner so `profile.{coder,reviewer}.tool_packs` augment the
    // matching role's `tool_packs` at spawn time. Fetch errors are NOT
    // fatal — a missing or unreachable profile downgrades to "use
    // defaults" and the brief proceeds.
    let resolved_profile =
        crate::repo_resolution::fetch_brief_profile(forge_client, brief, cfg).await;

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
    pub(crate) permit: WorkPermit,
    pub(crate) team_ctx: TeamContext,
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
        for edge in team.message_graph.iter().filter(|e| {
            e.from.name.0 == msg.from
                && e.to.name.0 == target_role
                && e.permit_overrides_from.is_some()
        }) {
            let key = edge
                .permit_overrides_from
                .as_ref()
                .expect("filtered to is_some");
            if let Some(value) = msg.payload.get(key) {
                match serde_json::from_value::<PermitOverrides>(value.clone()) {
                    Ok(po) => resolved = Some(po),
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
    }
    resolved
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
#[allow(clippy::too_many_arguments)]
pub(crate) async fn prepare_runs(
    conn: &mut ConnectionManager,
    brief: &Brief,
    team: &TeamTopology,
    ready: &[RoleRef],
    signing_key: &SigningKey,
    cfg: &orchestrator_infra::Config,
    workspace: &mut Option<BriefWorkspace>,
    trace_msgs_by_role: &HashMap<String, Vec<RoutedMessage>>,
) -> Result<Vec<RoleRun>> {
    let mut runs: Vec<RoleRun> = Vec::with_capacity(ready.len());
    for role_ref in ready {
        tracing::info!(brief = %brief.id, role = %role_ref.name, "prepare_runs: fetching role definition");
        let role = redis_io::fetch_role(conn, &role_ref.name, role_ref.version).await?;
        tracing::info!(brief = %brief.id, role = %role_ref.name, "prepare_runs: fetch_role returned");

        if role.workspace_mount.is_some() && workspace.is_none() {
            tracing::info!(brief = %brief.id, role = %role_ref.name, "prepare_runs: workspace not yet allocated, resolving repo + allocating");
            let repo = crate::repo_resolution::resolve_repo_for_brief(brief, conn, cfg).await?;
            tracing::info!(brief = %brief.id, role = %role_ref.name, has_repo = repo.is_some(), "prepare_runs: resolve_repo_for_brief returned, entering workspace::allocate");
            let ws = workspace::allocate(
                &brief.id,
                repo.as_ref().map(|(u, b)| (u.as_str(), b.as_str())),
            )
            .await?;
            tracing::info!(
                brief = %brief.id,
                path = %ws.host_path.display(),
                worktree = repo.is_some(),
                "allocated brief workspace"
            );
            *workspace = Some(ws);
        }

        let mut permit = crate::permit::mint_permit(brief, &role)?;
        // #539 phase 6: permit-narrowing override resolved from the
        // trace-reconstructed inbound messages (the per-iteration
        // `trace_msgs_by_role` slice for this role), NOT an
        // in-process `overrides_for` accumulator. Equivalence pinned
        // by tests/messages_by_role.rs.
        if let Some(o) = overrides_from_messages(
            team,
            &role.name.0,
            trace_msgs_by_role
                .get(&role.name.0)
                .map(Vec::as_slice)
                .unwrap_or(&[]),
        ) {
            apply_overrides(&mut permit, &o);
            tracing::info!(
                brief = %brief.id,
                role = %role_ref.name,
                overrides = ?o,
                "applied permit overrides from upstream (trace-derived)"
            );
        }
        permit_mod::sign(&mut permit, signing_key)?;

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

        runs.push(RoleRun {
            role_ref: role_ref.clone(),
            permit,
            team_ctx,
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
                default_forge_host: cfg.forge.default_host.clone(),
                default_cluster_window_seconds: cfg.dreaming.cluster_window_seconds,
            };
            async move {
                let handle = executor.dispatch(spec).await?;
                executor.await_outcome(&handle).await
            }
        })
        .collect();
    join_all(futs).await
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
    // The Executor adapter owns the verifying key now (constructed in `run`);
    // handle_brief no longer threads it into the dispatch ctx. Kept in the
    // signature so callers (and the test) are unchanged across this slice.
    _verifying_key: &VerifyingKey,
    forge_client: &reqwest::Client,
) -> Result<VerdictKind> {
    let BriefSetup {
        team,
        resolved_profile,
    } = setup_brief(conn, brief, cfg, forge_client).await?;
    tracing::info!(brief = %brief.id, "handle_brief: setup_brief returned, entering outer loop");

    // #539 phase 5c: the in-process `all_messages` accumulator is
    // GONE. The trace stream is the single source of routed messages —
    // agent outboxes are trace-persisted at spawner.rs:489 and the
    // rework synthetic findings message is appended to the trace at the
    // rework dispatch site below. `TeamContext.messages` (per-iteration)
    // and `finalize_shipped_team`'s chain-trigger both reconstruct from
    // the trace via `messages_by_role_from_trace`. Pure-projection
    // invariant satisfied: a brief's routed-message state is fully
    // derivable from `(trace stream)`, no load-bearing in-process Vec.
    // #539 phase 6: permit-narrowing overrides are NOT accumulated in
    // process — `overrides_from_messages` resolves them per-role from
    // the trace-reconstructed inbound messages at spawn time.
    // Lazily allocated on first role that declares a `workspace_mount`.
    let mut workspace: Option<BriefWorkspace> = None;
    // Track the final team-level outcome.
    let mut team_shipped = true;
    // Captured at each `team_shipped = false` break so the terminal
    // `:state` write below can name the failing role (e.g.
    // `"reviewer-claude-agentry verdict=Failed"`). Operators reading the
    // `:state` key see WHY without grepping the trace stream.
    let mut team_failure_detail: Option<String> = None;
    'outer: loop {
        // Ready set: roles whose upstream roles are all shipped and
        // that have not yet shipped themselves. Roles with zero
        // inbound edges are immediately ready.
        //
        // v2 finale (#539 phase 7b): the FSM's `Walking.evidence` is
        // the SOLE authority for shipped-status and `retry.attempt`
        // for the rework budget — the in-process `shipped_roles` /
        // `reworks_used` accumulators and the union are deleted. The
        // `await_fsm_settled` barrier at the end of each iteration
        // guarantees the driver consumed the prior batch before this
        // read, so there is no lag window. Rework is the ratified v2
        // full-reset-to-entry model (FSM empties evidence + bumps
        // retry on the ReworkNeeded RoleDone, lifecycle.rs:516-519);
        // an empty shipped-set here ⇒ ready-set recomputes from the
        // entry node ⇒ the chain re-fires from the coder.
        // `read_walking_view` returns `None` when the FSM has reached
        // a terminal state (`Shipped` / `Failed`); the outer loop must
        // exit on `None` so a post-terminal iteration does not respawn
        // the entry role into a workspace whose commit has already
        // been merged (issue #562). The verdict-kind read after
        // `'outer` derives the final return.
        let _t = std::time::Instant::now();
        let Some((ready, fsm_retry_attempt)) = compute_ready(conn, &brief.id, &team).await else {
            break 'outer;
        };
        tracing::info!(brief = %brief.id, ready_count = ready.len(), "handle_brief: compute_ready returned");
        crate::dispatch_latency::record_step(&brief.id, "compute_ready", _t);

        if ready.is_empty() {
            break;
        }

        // Issue #1000: partition ready into (runnable, precondition_skipped)
        // by evaluating each role's optional `precondition` against
        // brief.payload. Skipped roles get a synthesized RoleDone(Shipped)
        // pushed onto the trace stream (lifecycle projector folds it
        // into Walking.evidence) — saves the ~25 s per-container start
        // cost for ac-verifier-* roles when acceptance_criteria is
        // absent. The runtime degrade-to-shipped path inside the role
        // binary (ac_verifier_runner.rs:91-104) remains as the
        // architectural backstop.
        let _t = std::time::Instant::now();
        let (runnable, precondition_skipped) =
            crate::precondition::partition_by_precondition(conn, brief, &ready).await?;
        tracing::info!(brief = %brief.id, runnable_count = runnable.len(), skipped_count = precondition_skipped.len(), "handle_brief: partition_by_precondition returned");
        crate::dispatch_latency::record_step(&brief.id, "partition_by_precondition", _t);
        if !precondition_skipped.is_empty() {
            crate::precondition::synthesize_precondition_skip(
                conn,
                &brief.id,
                &precondition_skipped,
            )
            .await?;
        }
        if runnable.is_empty() {
            // Every ready role was elided by precondition. No batch to
            // dispatch; wait for the synthesised verdicts to land in
            // Walking.evidence and re-poll the ready-set on the next
            // outer iteration.
            let started_attempt = fsm_retry_attempt.unwrap_or(0);
            // await_fsm_settled wants RoleRef slices for FSM
            // settle-tracking; project the per-skip records to their
            // role refs.
            let skipped_refs: Vec<RoleRef> = precondition_skipped
                .iter()
                .map(|s| s.role_ref.clone())
                .collect();
            let settled =
                await_fsm_settled(conn, &brief.id, started_attempt, &skipped_refs, false).await;
            if !settled {
                team_shipped = false;
                team_failure_detail = Some(
                    "await_fsm_settled timed out after precondition-skip synthesis".to_string(),
                );
                break 'outer;
            }
            continue 'outer;
        }

        // v2 finale (#539 phase 4): trace-derived inbox probe. Scan
        // the trace stream once per iteration and group routed
        // messages by destination role; below at TeamContext
        // construction, log divergence between this trace-derived
        // slice and the in-process `all_messages` slice. Behavior is
        // unchanged this commit — in-process slice remains the
        // authoritative source. Later phase swaps the authoritative
        // source and deletes `all_messages`.
        let mut trace_reader = RedisTraceReader::new(conn.clone());
        let _t = std::time::Instant::now();
        let trace_msgs_by_role =
            lifecycle_driver::messages_by_role_from_trace(&mut trace_reader, &brief.id).await;
        tracing::info!(brief = %brief.id, role_count = trace_msgs_by_role.len(), "handle_brief: messages_by_role_from_trace returned");
        crate::dispatch_latency::record_step(&brief.id, "messages_by_role_from_trace", _t);
        tracing::info!(brief = %brief.id, "handle_brief: entering prepare_runs");

        let _t = std::time::Instant::now();
        let runs = prepare_runs(
            conn,
            brief,
            &team,
            &runnable,
            signing_key,
            cfg,
            &mut workspace,
            &trace_msgs_by_role,
        )
        .await?;
        crate::dispatch_latency::record_step(&brief.id, "prepare_runs", _t);

        let outcomes = fan_out_runs(executor, &runs, brief, cfg, &resolved_profile).await;

        // Outcome processing pass: classify each role's verdict for the
        // state-update phase, handling the F6 self-review-disagreed
        // escalation arm in-place. See `outcome_processing::process_outcomes` for the F6
        // branch detail; here we just dispatch on the three return
        // paths (classified vs F6-yielded vs F6-rejected).
        let (shipped_in_batch, reworks, failures) =
            match crate::outcome_processing::process_outcomes(
                &runs,
                outcomes,
                brief,
                conn,
                &mut workspace,
            )
            .await?
            {
                OutcomeProcessing::Classified {
                    shipped_in_batch,
                    reworks,
                    failures,
                } => (shipped_in_batch, reworks, failures),
                OutcomeProcessing::F6YieldedToFsmAdvance => continue 'outer,
                OutcomeProcessing::F6CaptainRejected => return Ok(VerdictKind::Failed),
            };

        // #539 phase 7b: shipped-status is the FSM's `Walking.evidence`
        // alone (read at loop top via `read_walking_view`); the
        // in-process `shipped_roles` accumulator is deleted. The batch's
        // Shipped roles are still tracked locally in `shipped_in_batch`
        // — not as a source of truth, but as the `expect_shipped`
        // argument to the end-of-iteration `await_fsm_settled` barrier.

        // Reworks: rewind to the single upstream. v2 finale (#539
        // phase 7b): the FSM's `Walking.retry.attempt` is the sole
        // rework counter (the in-process `reworks_used` is deleted).
        // The barrier guarantees `fsm_retry_attempt` reflects the prior
        // batch, so it can be used directly without a max() against a
        // local mirror.
        let effective_reworks_used = fsm_retry_attempt.unwrap_or(0);
        // Barrier inputs (#539 phase 7b): the FSM attempt observed at
        // iteration top, whether this batch dispatched a rework, and
        // the roles that shipped this batch — passed to
        // `await_fsm_settled` at the end of the iteration.
        let started_attempt = fsm_retry_attempt.unwrap_or(0);
        let had_rework = !reworks.is_empty();
        let rewound_subdags: HashSet<RoleRef> = match crate::rework_dispatch::dispatch_reworks(
            reworks,
            brief,
            &team,
            effective_reworks_used,
            fsm_retry_attempt,
            conn,
        )
        .await?
        {
            ReworkOutcome::Dispatched { rewound_subdags } => rewound_subdags,
            ReworkOutcome::BudgetExhaustedOrNoUpstream { detail } => {
                team_shipped = false;
                team_failure_detail = Some(detail);
                break 'outer;
            }
        };

        // Failures: only fatal if not already part of an active rewind
        // sub-DAG (in which case the failure is squashed and the role
        // re-fires once its upstream re-ships). The role's
        // `Verdict.reason` (typically a `cause:<slug>` string emitted
        // by the runner via `DoneReason.cause`, see #1176 / #1189) is
        // appended to the detail when present so the operator-visible
        // terminal `:state` surface carries the diagnostic slug, not
        // just the role name.
        for (failed_role, failed_reason) in &failures {
            if !rewound_subdags.contains(failed_role) {
                team_shipped = false;
                team_failure_detail =
                    Some(format_failure_detail(failed_role, failed_reason.as_deref()));
                break 'outer;
            }
        }

        // #539 phase 7b sync barrier: wait until the FSM driver has
        // consumed this batch before the next iteration's
        // `read_walking_view` reads `Walking.evidence`. Without this
        // the loop would read stale FSM state (the deleted in-process
        // accumulators previously covered that lag window). Bounded;
        // see `await_fsm_settled` / `fsm_settled`.
        //
        // On timeout the brief MUST fail: proceeding with stale
        // `Walking.evidence` causes the loop to respawn already-shipped
        // roles, whose second-run coder correctly emits `no_changes`
        // and fails the team — discarding the first run's valid
        // commit. That was the root cause of every trivial-doc brief
        // failure on `agentry-self-host-v0` between #559 landing and
        // this fix.
        // Issue #1000: include precondition-skipped roles in the
        // barrier's expect_shipped set so the next iteration's
        // compute_ready reads Walking.evidence that reflects BOTH the
        // dispatched batch's outcomes and the synthesised skips.
        // Per #1193: precondition_skipped now carries the unsatisfied
        // pointer alongside the role_ref; project to role refs for the
        // FSM settle barrier (which only cares about the role
        // identity).
        let mut expect_shipped: Vec<RoleRef> =
            Vec::with_capacity(shipped_in_batch.len() + precondition_skipped.len());
        expect_shipped.extend(shipped_in_batch.iter().cloned());
        expect_shipped.extend(precondition_skipped.iter().map(|s| s.role_ref.clone()));
        let settled = await_fsm_settled(
            conn,
            &brief.id,
            started_attempt,
            &expect_shipped,
            had_rework,
        )
        .await;
        if !settled {
            team_shipped = false;
            team_failure_detail = Some(format!(
                "fsm_settled barrier timeout after ~10min (started_attempt={started_attempt} \
                 had_rework={had_rework} expect_shipped={expect_shipped_count})",
                expect_shipped_count = expect_shipped.len()
            ));
            break 'outer;
        }
    }

    // Success requires the terminal role to have shipped — read from
    // the FSM (the in-process `shipped_roles` is deleted, #539 7b).
    // The walker only reaches `BriefState::Shipped` when the terminal
    // node ships; a non-terminal `Walking` with the terminal role
    // already `Shipped` in evidence is the equivalent pre-collapse
    // success signal. Anything else (Failed, Submitted, Walking
    // without the terminal role shipped) is a non-ship.
    if team_shipped {
        let terminal_shipped = match read_brief_state(conn, &brief.id).await {
            Ok(Some(rec)) => match rec.state {
                BriefState::Shipped => true,
                BriefState::Walking { evidence, .. } => evidence
                    .get(&NodeId(team.terminal_role.name.0.clone()))
                    .map(|v| matches!(v, EventVerdict::Shipped))
                    .unwrap_or(false),
                _ => false,
            },
            Ok(None) => false,
            Err(e) => {
                tracing::warn!(
                    brief = %brief.id,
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
                team.terminal_role.name
            ));
        }
    }

    // Bail early on team failure — no chain-trigger. The workspace is
    // intentionally NOT torn down here: the lifecycle FSM's
    // `lifecycle_driver::cleanup_failed_brief` is the canonical
    // terminal-Failed cleanup site (see L.4 / EPIC #246). It removes
    // both the worktree dir and the `auto/<brief_id>` branch once the
    // FSM observes the terminal Failed transition. The log message here
    // names that handoff so an operator grepping the log still finds a
    // pointer to where cleanup actually runs.
    if !team_shipped {
        // Atomically write `BriefState::Failed { AcceptanceFailed }` to
        // `:state` BEFORE returning. Without this, the FSM driver's
        // projector path may never observe a terminating event (the
        // outer loop returns first and the late-reviewer-in-Reworking
        // branch parks the FSM), leaving the reaper firing
        // BudgetExhausted forever on a brief whose container is long
        // gone. See brief: zombie :state — terminal disposition must
        // atomically write Failed.
        let detail = team_failure_detail.clone().unwrap_or_else(|| {
            "team-orchestration declared failure without per-role detail".to_string()
        });
        let failed_state = BriefState::Failed {
            reason: Reason::AcceptanceFailed {
                detail: detail.clone(),
            },
        };
        let mut projector = RedisStateProjector::new(conn.clone(), brief.id.clone());
        write_team_terminal_state(
            &mut projector,
            &brief.id,
            failed_state.clone(),
            "team-orchestration-failed",
        )
        .await;
        // Symmetric Failed verdict emission. The FSM driver's
        // projector_task never observes this transition (no synthetic
        // event is pushed to the trace stream for a team-aggregate
        // failure), so without this call `agentry:verdicts` is silent
        // on every team-orchestration Failed disposition and the dream
        // listener never sees the failure. Errors are logged but NOT
        // propagated — the brief's :state already records the terminal
        // disposition definitively; verdict-stream emission is for
        // downstream observability and a Redis hiccup must not mask
        // the underlying failure verdict.
        if let Err(e) =
            crate::lifecycle_driver::emit_terminal_verdict(conn, &brief.id, &failed_state, None)
                .await
        {
            tracing::error!(
                brief = %brief.id,
                error = %e,
                "team-orchestration: terminal Failed verdict emission failed"
            );
        }
        if let Some(ws) = workspace.take() {
            tracing::info!(
                brief = %brief.id,
                path = %ws.host_path.display(),
                detail = %detail,
                "workspace handoff: lifecycle FSM driver cleans up on terminal Failed"
            );
        }
        return Ok(VerdictKind::Failed);
    }

    // Atomically write `BriefState::Shipped` to `:state` BEFORE
    // returning. Without this, the FSM driver may still be parked on
    // `source.next().await` when the team-orchestration outer loop
    // declares team_shipped=true and tears down the workspace, leaving
    // the reaper firing BudgetExhausted on a brief that has shipped.
    {
        let mut projector = RedisStateProjector::new(conn.clone(), brief.id.clone());
        write_team_terminal_state(
            &mut projector,
            &brief.id,
            BriefState::Shipped,
            "team-orchestration-shipped",
        )
        .await;
    }
    // Defensive Shipped verdict emission. The FSM-driven projector_task
    // ALSO emits Shipped on the BriefState::Shipped transition (via the
    // reviewer's RoleDone(Shipped) trace event), and the SETNX flag
    // inside `emit_terminal_verdict` prevents double-emission — whichever
    // path emits first wins. The defensive layer guarantees emission
    // even if a future topology has no per-role RoleDone trace.
    if let Err(e) =
        crate::lifecycle_driver::emit_terminal_verdict(conn, &brief.id, &BriefState::Shipped, None)
            .await
    {
        tracing::error!(
            brief = %brief.id,
            error = %e,
            "team-orchestration: terminal Shipped verdict emission failed (defensive)"
        );
    }

    // Chain-trigger BEFORE workspace destruction: chain paths often live
    // INSIDE the workspace (e.g. planner emits next_brief_refs into
    // <workspace>/planner-children/), so file reads must complete while the
    // workspace still exists. Destruction follows once every brief is parsed
    // into memory and submitted to Redis.
    finalize_shipped_team(conn, brief, workspace.take()).await?;

    Ok(VerdictKind::Shipped)
}
