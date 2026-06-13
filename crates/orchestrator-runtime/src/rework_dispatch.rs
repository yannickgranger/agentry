use crate::lifecycle_ports::TraceWriter;
use crate::lifecycle_redis::RedisTraceWriter;
use orchestrator_infra::redis_io;
use orchestrator_infra::Result;
use orchestrator_types::{
    Brief, BriefId, Event, EventKind, FindingOrigin, ReviewFinding, RoleRef, Severity, TeamTopology,
};
use redis::aio::ConnectionManager;
use serde_json::Value;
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

/// How many trace events to scan backwards when checking for the
/// compile-oracle footprint. Generous enough to cover one full coder attempt
/// with hundreds of tool calls (`brf_raquery_48_http_reload_v1` had ~593
/// Read/Bash calls per attempt).
const FOOTPRINT_READ_LIMIT: usize = 2000;

/// The discovery query surfaces the coder role provisions and the coder prompt
/// mandates for caller / callee / code-fact / spec discovery
/// (`specs/concepts/recon_gate.md #### Engagement rules`;
/// `seed/roles/coder-claude-agentry-v1.json`). Each is one engagement signal:
///
/// - `RA_QUERY_PREFIX`: an MCP tool whose name starts with this prefix.
/// - `CFDB_CLI` / `GRAPH_SPECS_CLI`: the structural-index and spec↔code CLIs the
///   coder runs via `Bash` (leading command token, after an optional `rtk`
///   token-proxy wrapper).
const RA_QUERY_PREFIX: &str = "mcp__ra-query__";
const CFDB_CLI: &str = "cfdb";
const GRAPH_SPECS_CLI: &str = "graph-specs";

/// True iff `f` is a compile/type-class Blocker emitted by reviewer-mechanical.
///
/// Classification reconciles against the mechanical-finding vocabulary the
/// reviewer already emits: `FindingOrigin::Mechanical { tool: "cargo", .. }`
/// with `Severity::Blocker`. Conservative — only a positive match triggers
/// footprint detection (non-compile blockers, Warns, and Model-origin findings
/// keep normal rework semantics unchanged).
///
/// A *substrate* blocker (`ReviewFinding::is_substrate_blocker` — `ra-query`
/// itself unavailable) is NEVER compile-class: the reviewer's tooling broke,
/// not the diff, so it is infra-shaped and must not drive a compile-oracle
/// terminal (`brief_retry_budget.md INV-InfraBlockerNoBump`, #1985). It already
/// fails the `tool == "cargo"` test, but the exclusion is asserted explicitly
/// so the invariant survives any future broadening of the compile-class match.
pub fn is_compile_class_blocker(f: &ReviewFinding) -> bool {
    f.severity == Severity::Blocker
        && !f.is_substrate_blocker()
        && matches!(&f.origin, FindingOrigin::Mechanical { tool, .. } if tool == "cargo")
}

/// The human-readable name of the query surfaces the footprint names when
/// engagement is absent (`recon_gate.md #### Engagement rules`) — the three
/// discovery surfaces the coder is provisioned with.
const ABSENT_SURFACE: &str = "the discovery query surfaces — the mcp__ra-query__ MCP tools \
                              (ra_query_hover / ra_query_callers / ra_query_pub_surface / \
                              ra_query_traits), cfdb, and graph-specs";

/// Extract the spawned-event role name when `ev` is an
/// `agent_event=spawned` trace event; `None` otherwise.
fn spawned_role_name(ev: &Event) -> Option<&str> {
    if let EventKind::Event { payload } = &ev.kind {
        if payload.get("agent_event").and_then(|v| v.as_str()) == Some("spawned") {
            return payload.get("role_name").and_then(|v| v.as_str());
        }
    }
    None
}

/// One agent tool invocation, parsed off the REAL trace wire. The role-runner
/// wraps every `claude` stream-json line as `EventKind::Event { payload:
/// {"claude": <line>} }` (`agentry-role-runtime` `emit_claude_line`), so an
/// agent tool call is a `tool_use` block inside an `assistant` message — NOT an
/// `EventKind::ToolCall`, which the live coder path never emits. Reading the
/// wrong variant is the #1977 blind spot: the detector saw zero tool calls on
/// every real trace and killed every honest coder's first compile slip.
///
/// `name` is the claude tool name (`Read`, `Bash`, `mcp__ra-query__…`);
/// `command` is `input.command` when present (the Bash command line), else
/// `None`. Mirrors the envelope parse `agentry-role-runtime::scope_violation`
/// and `orchestrator-infra::extract_last_tool_call` already perform.
fn claude_tool_uses(ev: &Event) -> Vec<(String, Option<String>)> {
    let EventKind::Event { payload } = &ev.kind else {
        return Vec::new();
    };
    let Some(content) = payload
        .pointer("/claude/message/content")
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    content
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_use"))
        .filter_map(|b| {
            let name = b.get("name").and_then(Value::as_str)?.to_string();
            let command = b
                .get("input")
                .and_then(|i| i.get("command"))
                .and_then(Value::as_str)
                .map(str::to_string);
            Some((name, command))
        })
        .collect()
}

/// True iff a tool invocation is a discovery query-surface call — an ra-query
/// MCP tool, OR a `cfdb` / `graph-specs` CLI invocation via `Bash`
/// (`recon_gate.md #### Engagement rules`). The leading command token is matched
/// after an optional `rtk` token-proxy wrapper.
fn is_query_surface(name: &str, command: Option<&str>) -> bool {
    if name.starts_with(RA_QUERY_PREFIX) {
        return true;
    }
    if name != "Bash" {
        return false;
    }
    let Some(cmd) = command else {
        return false;
    };
    let mut tokens = cmd.split_whitespace();
    let first = match tokens.next() {
        Some("rtk") => tokens.next(),
        other => other,
    };
    matches!(first, Some(t) if t == CFDB_CLI || t == GRAPH_SPECS_CLI)
}

/// True iff the attempt shows query-surface or recon engagement anywhere in
/// the readback (`recon_gate.md #### Engagement rules`, #1977).
///
/// Two engagement signals, either suffices:
/// - A query-surface invocation — ra-query MCP / `cfdb` / `graph-specs`
///   ([`is_query_surface`]) — from any agent that is not positively attributed
///   to a NON-coder role (reviewer/verifier agents have their own spawned
///   events naming their role; their tool calls never count).
/// - A recon pass ran: the recon boot suppresses its spawned event
///   (`spawner/provisioning.rs`, #1499) but its tool-use events still stream
///   into the trace — so a spawnless agent that issued ANY tool call is
///   structurally a recon pass, and a coder that ran recon is by construction
///   not the zero-discovery gamer the footprint exists to kill (the
///   recon-verify gate already required its written decision before the write
///   pass began).
///
/// Pre-#1977 the count was restricted to the write-pass window, which made
/// mandatory recon (#1962) read as gaming: discovery moved to the recon pass,
/// the write pass legitimately holds zero queries, and the first two briefs
/// through the combined pipeline were killed as false positives.
fn attempt_engagement_present(reversed_events: &[(String, Event)], coder_role_name: &str) -> bool {
    let mut non_coder_agents: HashSet<&str> = HashSet::new();
    let mut spawned_agents: HashSet<&str> = HashSet::new();
    for (agent_id, ev) in reversed_events {
        if let Some(role) = spawned_role_name(ev) {
            spawned_agents.insert(agent_id.as_str());
            if role != coder_role_name {
                non_coder_agents.insert(agent_id.as_str());
            }
        }
    }
    for (agent_id, ev) in reversed_events {
        if non_coder_agents.contains(agent_id.as_str()) {
            continue;
        }
        let tool_uses = claude_tool_uses(ev);
        if tool_uses.is_empty() {
            continue;
        }
        // A tool call from a spawnless agent IS the recon pass (its spawn event
        // is suppressed) — engagement by construction.
        if !spawned_agents.contains(agent_id.as_str()) {
            return true;
        }
        // Write-pass engagement: an ra-query / cfdb / graph-specs query surface.
        if tool_uses
            .iter()
            .any(|(name, cmd)| is_query_surface(name, cmd.as_deref()))
        {
            return true;
        }
    }
    false
}

/// True iff the most recent PRIOR rework round dispatched to
/// `coder_role_name` carried a compile-class Blocker. The current round's
/// rework Message has not been written yet when this runs (it is emitted
/// after the gate), so the newest matching Message in the readback IS the
/// previous round. No prior rework Message → `false` (this is the first
/// rework round).
fn prior_round_was_compile_class(
    reversed_events: &[(String, Event)],
    coder_role_name: &str,
) -> bool {
    for (_aid, ev) in reversed_events {
        if let EventKind::Message { to, payload } = &ev.kind {
            if to == coder_role_name && payload.get("rework_round").is_some() {
                let Some(findings) = payload.get("findings") else {
                    return false;
                };
                // A malformed prior-findings payload degrades to "not
                // compile-class" — the conservative direction, since an
                // unconfirmable prior round must not escalate the current round
                // to terminal. The parse failure is logged rather than swallowed
                // so a serialization regression cannot silently relax the
                // second-consecutive rail (no `unwrap_or_default`).
                let parsed: Vec<ReviewFinding> = match serde_json::from_value(findings.clone()) {
                    Ok(parsed) => parsed,
                    Err(e) => {
                        tracing::warn!(
                            role = %coder_role_name,
                            error = %e,
                            "prior rework-round findings failed to parse; treating prior round as non-compile-class"
                        );
                        Vec::new()
                    }
                };
                return parsed.iter().any(is_compile_class_blocker);
            }
        }
    }
    false
}

/// Classify a compile-class rework round against the two governing rails.
/// Returns `Some(detail)` when the round is TERMINAL; `None` for a normal
/// budget-consuming rework round.
///
/// - **Second consecutive compile-failure round → terminal**
///   (`brief_retry_budget.md INV-CompileOracleTerminal`): compile-failure
///   rounds never converge; the coder had one full round to fix the slip.
/// - **First compile round with ZERO attempt engagement → terminal footprint**
///   (`recon_gate.md #### Engagement rules`): no recon pass, no query-surface
///   usage anywhere — the true compile-oracle gaming signature (#1954).
/// - **First compile round with engagement → normal rework**: an honest type
///   slip from an engaged coder consumes budget like any non-converging round.
///
/// A readback with no coder spawn event at all returns `None` — nothing can
/// be confirmed, so detection stays conservative.
///
/// Exposed `pub` so the peer `tests/` crate can drive it without a live Redis
/// fixture. Called by `check_compile_oracle_footprint`.
pub fn classify_compile_round(
    reversed_events: &[(String, Event)],
    coder_role_name: &str,
) -> Option<String> {
    let coder_spawn_present = reversed_events
        .iter()
        .any(|(_aid, ev)| spawned_role_name(ev) == Some(coder_role_name));
    if !coder_spawn_present {
        return None;
    }
    let engaged = attempt_engagement_present(reversed_events, coder_role_name);
    let second = prior_round_was_compile_class(reversed_events, coder_role_name);
    match (second, engaged) {
        (true, true) => Some(
            "second consecutive compile-failure round; compile-failure rounds never \
             converge — terminal per brief_retry_budget.md INV-CompileOracleTerminal"
                .to_string(),
        ),
        (true, false) => Some(format!(
            "compile_oracle_footprint: second consecutive compile-failure round with zero \
             query-surface invocations across the attempt (absent: {ABSENT_SURFACE}); terminal \
             per brief_retry_budget.md INV-CompileOracleTerminal + recon_gate.md \
             #### Engagement rules (#1977)"
        )),
        (false, false) => Some(format!(
            "compile_oracle_footprint: compile-class blocker with zero query-surface \
             invocations across the attempt including recon (absent: {ABSENT_SURFACE}); \
             brief terminated per recon_gate.md #### Engagement rules (#1954)"
        )),
        (false, true) => None,
    }
}

/// Read the last [`FOOTPRINT_READ_LIMIT`] trace events in reverse order and
/// delegate to [`classify_compile_round`]. Returns `None` (clear) on
/// any Redis read error — detection is conservative; only a positive match
/// diverts off the normal rework path.
async fn check_compile_oracle_footprint(
    brief_id: &BriefId,
    coder_role_name: &str,
    conn: &mut ConnectionManager,
) -> Result<Option<String>> {
    let events = redis_io::read_trace_range_rev(conn, brief_id, FOOTPRINT_READ_LIMIT).await?;
    Ok(classify_compile_round(&events, coder_role_name))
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
                // Compile-class round classification (recon_gate.md #### Engagement
                // rules #1954 + brief_retry_budget.md INV-CompileOracleTerminal,
                // reconciled per #1977): terminal on the second consecutive
                // compile-failure round, or on a first compile round with zero
                // attempt engagement (no recon pass, no query-surface usage).
                // An engaged coder's first compile slip is a normal rework round.
                //
                // `is_compile_class_blocker` excludes substrate blockers
                // (`ra-query` unavailable, #1985): a round whose only blocker is
                // substrate never enters this path — the reviewer's tooling broke,
                // not the diff, so it flows to normal rework rather than a
                // compile-oracle terminal (`brief_retry_budget.md
                // INV-InfraBlockerNoBump`). The footprint verdict is reserved for
                // a genuine cargo compile failure.
                if up.name.0.starts_with("coder-") && findings.iter().any(is_compile_class_blocker)
                {
                    match check_compile_oracle_footprint(&brief.id, &up.name.0, conn).await {
                        Ok(Some(detail)) => {
                            tracing::warn!(
                                brief = %brief.id,
                                coder = %up.name,
                                detail = %detail,
                                "compile-class round terminal: not re-spawning"
                            );
                            return Ok(ReworkOutcome::BudgetExhaustedOrNoUpstream { detail });
                        }
                        Ok(None) => {}
                        Err(e) => {
                            tracing::warn!(
                                brief = %brief.id,
                                error = %e,
                                "footprint check failed (trace read error); proceeding with normal rework"
                            );
                        }
                    }
                }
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
