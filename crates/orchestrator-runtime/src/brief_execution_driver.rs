use crate::lifecycle_redis::read_brief_state;
use orchestrator_types::lifecycle::BriefState;
use orchestrator_types::{
    BriefId, EventKind, EventVerdict, NodeId, PermitOverrides, RoleRef, RoutedMessage, TeamContext,
    TeamTopology, WorkPermit,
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
/// signal — see [`BriefSequencer`] above for the rationale.
#[allow(dead_code)]
pub struct BriefExecutionDriver;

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
