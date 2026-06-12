use crate::lifecycle_ports::TraceWriter;
use crate::lifecycle_redis::RedisTraceWriter;
use orchestrator_infra::Result;
use orchestrator_types::{Brief, EventKind, ReviewFinding, RoleRef, TeamTopology};
use redis::aio::ConnectionManager;
use std::collections::HashSet;

/// Two-way result of [`dispatch_reworks`] — discriminates the two
/// outer-loop control-flow paths that a batch of rework requests can
/// drive.
///
/// `Dispatched` is the happy case (including the no-reworks case where
/// the set is empty): caller proceeds with the failures-squash check
/// using the returned `rewound_subdags` (failures inside a rewound
/// subdag are squashed because the rewind will re-run the role).
///
/// `BudgetExhaustedOrNoUpstream` collapses the two terminal-Failed
/// arms of the inner match into one variant. Both produce the same
/// caller behaviour — set `team_shipped = false`, capture `detail`
/// in `team_failure_detail`, and `break 'outer` — so a single variant
/// carrying the detail string is honest about the call-site semantics.
///
/// Rich enum, not `Option<String>` — yielded-set vs terminal-fail are
/// semantically distinct outer-loop actions, not "value or absence".
pub enum ReworkOutcome {
    Dispatched { rewound_subdags: HashSet<RoleRef> },
    BudgetExhaustedOrNoUpstream { detail: String },
}

/// Partition a rework batch into motived (non-empty findings) and
/// nil-motive (empty findings) requests.
///
/// A rework round exists to act on findings, so a round with no findings
/// has no motive (per `brief_lifecycle.md ## DisagreementSummary`,
/// no-op-rework paragraph). Nil-motive requests must not dispatch a coder
/// round; the caller warns about each skipped role and only processes the
/// motived half.
///
/// Mirrors the shape of `dispatch_on_landing::downgrade_empty_rework`,
/// which is the established precedent on the DOL meta-verdict path
/// (per `orchestration.md ## DispatchOnLanding`). Both guards enforce
/// the same nil-motive invariant: never dispatch on zero findings, never
/// silently drop, always emit warn-level observability naming the requester.
///
/// `pub` so `tests/groups/misc_domain/rework_nil_motive.rs` can drive
/// the three behavioral scenarios (empty-only / non-empty-only / mixed)
/// as pure unit tests without a Redis fixture.
pub fn partition_reworks_by_motive(
    reworks: Vec<(RoleRef, Vec<ReviewFinding>)>,
) -> (Vec<(RoleRef, Vec<ReviewFinding>)>, Vec<RoleRef>) {
    let mut motived: Vec<(RoleRef, Vec<ReviewFinding>)> = Vec::new();
    let mut nil_motive: Vec<RoleRef> = Vec::new();
    for (role_ref, findings) in reworks {
        if findings.is_empty() {
            nil_motive.push(role_ref);
        } else {
            motived.push((role_ref, findings));
        }
    }
    (motived, nil_motive)
}

/// Dispatch one batch of rework requests. For each `(from_ref, findings)`
/// pair, resolve the rework target via [`resolve_rework_target`] (the
/// declared `rework_target` edge wins; otherwise fall back to the single
/// upstream — see `specs/concepts/registry.md ## MessageEdge #### Rework routing (rework_target)`).
///
/// Nil-motive guard: requests whose findings set is empty are skipped
/// before the dispatch loop via [`partition_reworks_by_motive`]. Each
/// skipped role is logged at WARN — never silently dropped and never
/// dispatched. Non-empty requests proceed byte-for-byte as before.
///
/// Three inner-match arms (motived requests only):
/// - `Some(up)` AND retry budget available: delegate to
///   [`emit_rework_findings`] (append the daemon-synthesized findings
///   Message to the trace stream and record the rewound roles).
/// - `Some(up)` AND budget exhausted: return
///   `ReworkOutcome::BudgetExhaustedOrNoUpstream` with a formatted detail.
/// - `None` (rework requested for a role with no upstream): return
///   `ReworkOutcome::BudgetExhaustedOrNoUpstream` with a formatted detail.
///
/// FSM-rewind contract (#539 phase 7b): the rewind itself is the FSM's
/// job. On the `ReworkNeeded`/`Failed` RoleDone the FSM empties
/// `Walking.evidence` and resets `node_id` to the entry node
/// (lifecycle.rs:516-519, ratified v2 full-reset model). This fn does
/// NOT mutate FSM state — it only emits the findings Message to the
/// trace + computes `rewound_subdags` for the caller's failures-squash.
///
/// Loop semantics: partition-and-aggregate — every rework request is
/// processed (the `break 'outer` cases short-circuit only when
/// budget-exhausted or no-upstream is hit, by returning the rich enum).
/// `?` inside the loop only propagates infrastructure failures from
/// `redis_io::append_trace` — wait, no — that one is warn-and-continue
/// (a degraded rework beats a crashed brief), so this fn has NO `?` in
/// the loop body itself.
///
/// Extracted from `handle_brief` (godobj sweep W18 of #968 §2 Phase 6).
/// Behaviour-preserving — covered end-to-end by `lifecycle::mem_adapters_carry_retry_budget_through_rework`,
/// `lifecycle::redis_event_source_translates_retry_requested`,
/// `lifecycle::reaper_budget_exhausted_drives_fsm_to_failed`,
/// `fsm_barrier::rework_batch_settled_only_when_retry_attempt_advanced`,
/// `fsm_barrier::rework_signal_ignores_expect_shipped`, plus the #311
/// fence in `daemon_test`.
#[tracing::instrument(skip_all, fields(brief = %brief.id))]
pub(crate) async fn dispatch_reworks(
    reworks: Vec<(RoleRef, Vec<ReviewFinding>)>,
    brief: &Brief,
    team: &TeamTopology,
    effective_reworks_used: u32,
    fsm_retry_attempt: Option<u32>,
    conn: &mut ConnectionManager,
) -> Result<ReworkOutcome> {
    let (motived_reworks, nil_motive_roles) = partition_reworks_by_motive(reworks);
    for role_ref in &nil_motive_roles {
        tracing::warn!(
            brief = %brief.id,
            role = %role_ref.name,
            "rework requested with empty findings — nil-motive guard: skipping dispatch (no coder round, no findings message)"
        );
    }
    let mut rewound_subdags: HashSet<RoleRef> = HashSet::new();
    for (from_ref, findings) in motived_reworks {
        let upstream = resolve_rework_target(&from_ref, team);
        // The FSM is the single budget authority (INV-ConvergingRoundNoBump,
        // `brief_retry_budget.md`): its `rewind_to_entry` decides per round
        // whether the topology `max` is consumed (non-converging) or only
        // the `MAXIMUM_ATTEMPT_CAP` backstop is spent (converging), and it
        // terminates the brief `Failed{RetryExhausted}` when either limit
        // breaches. This gate therefore checks only the absolute backstop:
        // gating on `team.max_retries` here re-owned the budget decision
        // with no convergence awareness and failed converging briefs the
        // FSM would have allowed (the gap that made the #1762 fix inert).
        match upstream {
            Some(up)
                if effective_reworks_used < orchestrator_types::lifecycle::MAXIMUM_ATTEMPT_CAP =>
            {
                emit_rework_findings(
                    brief,
                    team,
                    ReworkRequest {
                        from_ref: &from_ref,
                        up: &up,
                        findings,
                    },
                    effective_reworks_used,
                    fsm_retry_attempt,
                    conn,
                    &mut rewound_subdags,
                )
                .await;
            }
            Some(up) => {
                tracing::warn!(
                    brief = %brief.id,
                    role = %from_ref.name,
                    upstream = %up.name,
                    effective_reworks_used,
                    fsm_attempt = ?fsm_retry_attempt,
                    max_retries = team.max_retries,
                    "rework requested but absolute attempt cap reached"
                );
                return Ok(ReworkOutcome::BudgetExhaustedOrNoUpstream {
                    detail: format!(
                        "{} rework budget exhausted (attempt={}, cap={})",
                        from_ref.name,
                        effective_reworks_used,
                        orchestrator_types::lifecycle::MAXIMUM_ATTEMPT_CAP
                    ),
                });
            }
            None => {
                tracing::warn!(
                    brief = %brief.id,
                    role = %from_ref.name,
                    "rework requested but role has no upstream — treating as failed"
                );
                return Ok(ReworkOutcome::BudgetExhaustedOrNoUpstream {
                    detail: format!("{} requested rework with no upstream", from_ref.name),
                });
            }
        }
    }
    Ok(ReworkOutcome::Dispatched { rewound_subdags })
}

/// Rework message to dispatch: the source role, the resolved upstream
/// target, and the findings payload. Groups the three values that travel
/// together as the rework message content for one motived request.
struct ReworkRequest<'a> {
    from_ref: &'a RoleRef,
    up: &'a RoleRef,
    findings: Vec<ReviewFinding>,
}

/// Append the daemon-synthesized rework findings message to the brief's
/// trace stream and record the rewound upstream + its downstream sub-DAG
/// in `rewound_subdags`. Called from [`dispatch_reworks`] for each motived
/// rework request whose budget is not yet exhausted.
///
/// #539 phase 5c: the rework findings message is daemon-synthesized (no
/// agent emitted it). The trace `agent` field is set to the source role's
/// NAME (not a UUID) so `group_messages_by_role`'s daemon-attributed
/// fallback reconstructs `from = from_ref.name.0` — exactly what the
/// deleted in-process `all_messages.push(RoutedMessage { from:
/// from_ref.name.0, .. })` produced. The trace is now the single source:
/// the next outer-loop iteration's `messages_by_role_from_trace` delivers
/// this into the rewound upstream's `TeamContext.messages`.
///
/// A Redis error on `append_trace` is logged WARN and the rework still
/// proceeds via the FSM rewind — a degraded rework beats a crashed brief.
///
/// #539 phase 7b: the rewind itself is the FSM's job. On the
/// `ReworkNeeded`/`Failed` RoleDone the FSM empties `Walking.evidence`
/// and resets `node_id` to the entry node (lifecycle.rs:516-519, ratified
/// v2 full-reset model). `rewound_subdags` is populated so the caller's
/// failures-squash guard knows these roles are mid-rewind (a Failed
/// verdict for a role in the rewound set is not fatal — it re-runs).
async fn emit_rework_findings(
    brief: &Brief,
    team: &TeamTopology,
    request: ReworkRequest<'_>,
    effective_reworks_used: u32,
    fsm_retry_attempt: Option<u32>,
    conn: &mut ConnectionManager,
    rewound_subdags: &mut HashSet<RoleRef>,
) {
    let rework_msg = orchestrator_types::Event::new(EventKind::Message {
        to: request.up.name.0.clone(),
        // INV-ReworkHardCap: carry round + cap so the coder prompt can display
        // "round N of 3" — the bound must be visible to prevent grinding.
        // `rework_round` is 1-based: first rework = 1, second = 2, third = 3.
        payload: serde_json::json!({
            "findings": request.findings,
            "rework_round": effective_reworks_used,
            "rework_cap": orchestrator_types::lifecycle::REWORK_HARD_CAP,
        }),
    });
    let mut writer = RedisTraceWriter::new(conn.clone());
    if let Err(e) = writer
        .append(&brief.id, &request.from_ref.name.0, &rework_msg)
        .await
    {
        tracing::warn!(
            brief = %brief.id,
            from = %request.from_ref.name,
            to = %request.up.name,
            error = %e,
            "rework findings message append_trace failed; rework proceeds without the findings payload"
        );
    }
    let route_kind = if team
        .incoming(request.from_ref)
        .iter()
        .any(|e| e.rework_target.is_some())
    {
        "rework_target"
    } else {
        "fallback_upstream"
    };
    tracing::info!(
        brief = %brief.id,
        from = %request.from_ref.name,
        to = %request.up.name,
        findings_count = request.findings.len(),
        effective_reworks_used,
        fsm_attempt = ?fsm_retry_attempt,
        max_retries = team.max_retries,
        route_kind = %route_kind,
        "rework requested — FSM full-reset to entry node"
    );
    rewound_subdags.insert(request.up.clone());
    for r in downstream_subdag(request.up, team) {
        rewound_subdags.insert(r);
    }
}

/// All roles reachable from `role` via outbound edges in `team.message_graph`.
/// Used by rework: when `role` is rewound to Pending, every role in its
/// downstream sub-DAG must also be reset to Pending so the slice re-fires
/// once `role` re-ships.
fn downstream_subdag(role: &RoleRef, team: &TeamTopology) -> HashSet<RoleRef> {
    let mut out: HashSet<RoleRef> = HashSet::new();
    let mut stack: Vec<RoleRef> = team.outgoing(role).iter().map(|e| e.to.clone()).collect();
    while let Some(r) = stack.pop() {
        if out.insert(r.clone()) {
            for e in team.outgoing(&r) {
                stack.push(e.to.clone());
            }
        }
    }
    out
}

/// Pick the role to rewind to when `from_ref` emitted ReworkNeeded.
///
/// Priority order:
///   1. If ANY incoming edge to `from_ref` has `rework_target: Some(target)`,
///      return that target. (If multiple incoming edges set different targets,
///      pick the FIRST one in `team.message_graph[]` order — deterministic
///      and operator-debuggable. Workflow authors should not normally set
///      conflicting targets; the validator does not enforce uniqueness in
///      this brief, see follow-up note.)
///   2. Otherwise fall back to the immediate upstream (`incoming.first().from`).
///   3. Returns None if `from_ref` has no incoming edges at all.
fn resolve_rework_target(from_ref: &RoleRef, team: &TeamTopology) -> Option<RoleRef> {
    let incoming = team.incoming(from_ref);
    for edge in &incoming {
        if let Some(target) = &edge.rework_target {
            return Some(target.clone());
        }
    }
    incoming.first().map(|e| e.from.clone())
}
