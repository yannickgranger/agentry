use crate::brief_execution_driver::RoleRun;
use crate::lifecycle_redis::read_brief_state;
use crate::workspace::BriefWorkspace;
use orchestrator_infra::{redis_io, Result};
use orchestrator_types::lifecycle::BriefState;
use orchestrator_types::{
    Brief, BriefId, EscalationMode, ReviewFinding, RoleRef, RunData, Severity, VerdictKind,
};
use redis::aio::ConnectionManager;

/// Route a `ReworkNeeded` verdict by its propagated `cause:` reason
/// (`spawner::compute_verdict`). Realizes `outcome.md ## ReworkRoute`.
///
/// A ReworkNeeded verdict is not one thing (brf_work_1762_v4 RCA): the
/// ci-watcher emits it both for a code-red CI result (a genuine,
/// budget-consuming coder rework) and for non-code conclusions — poll
/// window exhausted with CI still pending/unreachable (#1212), or an
/// infrastructure-classified red (`infra_ci`, INV-InfraBlockerNoBump).
/// Collapsing them into one rework class made the driver count a
/// stay-at-node verdict as rework, and the `await_fsm_settled` barrier
/// then waited on a retry bump the FSM (which saw `CiResult(Pending)`,
/// a no-op) never performs — a guaranteed 10-minute stall and an opaque
/// `acceptance_failed` terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReworkRoute {
    /// Genuine rework: dispatch findings to the rework target and let
    /// the FSM's budget transition decide (the default; all non-ci-stay
    /// causes, including reviewer reworks, take this path unchanged).
    Rework,
    /// CI conclusion still pending (`ci_runner_pending`) or status
    /// endpoint unreachable (`ci_runner_unreachable`): not a rework —
    /// the role is respawned by the next iteration's ready-set to keep
    /// watching.
    Stay,
    /// Infrastructure-classified CI red (`infra_ci`): never a
    /// budget-consuming rework (INV-InfraBlockerNoBump); surfaced as a
    /// terminal failure carrying the faithful cause until a
    /// must_decide_human escalation park exists for watcher roles.
    InfraFail,
}

/// Classify a `ReworkNeeded` verdict's `Verdict.reason` into its
/// [`ReworkRoute`]. The reason carries the runner's `DoneReason.cause`
/// as a `cause:<slug>` prefix; an absent or unrecognized cause is a
/// genuine rework (conservative default — reviewer reworks carry no
/// stay cause and must keep consuming budget).
#[must_use]
pub fn rework_route(reason: Option<&str>) -> ReworkRoute {
    match reason.and_then(|s| s.strip_prefix("cause:")) {
        Some("ci_runner_pending") | Some("ci_runner_unreachable") => ReworkRoute::Stay,
        Some("infra_ci") | Some("infra_acceptance") => ReworkRoute::InfraFail,
        _ => ReworkRoute::Rework,
    }
}

/// True iff `findings` carries at least one Blocker AND every Blocker is a
/// substrate failure (`ReviewFinding::is_substrate_blocker` — `ra-query`
/// unavailable, the reviewer's own tooling broke). Such a round is infra-shaped
/// and routes `ReworkRoute::InfraFail` (never a budget-consuming rework,
/// `brief_retry_budget.md INV-InfraBlockerNoBump`; `review.md ## ReviewFinding`
/// #### Substrate blockers, #1985).
///
/// A round mixing a substrate blocker with a genuine code Blocker is NOT
/// substrate-only — the real failure keeps its normal route; substrate noise
/// must not launder it. A round with no Blockers (Warns only) is not
/// substrate-only either — it has no infra cause to surface.
#[must_use]
pub fn findings_are_substrate_only(findings: &[ReviewFinding]) -> bool {
    let mut saw_blocker = false;
    for f in findings {
        if f.severity != Severity::Blocker {
            continue;
        }
        saw_blocker = true;
        if !f.is_substrate_blocker() {
            return false;
        }
    }
    saw_blocker
}

/// Returns `true` when a `Failed` verdict's reason indicates the agent
/// died without emitting a terminal `done` event — the `cause:no_done_event`
/// prefix emitted by `spawner::compute_verdict` (INV-JudgeNoDoneEventRespawnOnce,
/// per spawner.md ## AgentExitAttribution and brief_retry_budget.md ## RetryBudget).
///
/// `pub` so `brief_execution_driver` can use it and peer tests can pin the
/// detection contract without Redis.
#[must_use]
pub fn is_no_done_event_verdict(reason: Option<&str>) -> bool {
    reason
        .and_then(|s| s.strip_prefix("cause:"))
        .map(|s| s.starts_with("no_done_event"))
        .unwrap_or(false)
}

/// Three-way result of [`process_outcomes`] — discriminates the three
/// control-flow paths a single batch of role outcomes can produce.
///
/// `Classified` is the normal case: the caller proceeds with rework
/// dispatch using the partitioned `shipped_in_batch` / `reworks` /
/// `failures` vecs.
///
/// `F6YieldedToFsmAdvance` and `F6CaptainRejected` are the two terminals
/// of the F6 self-review-disagreed branch (the autonomous-policy /
/// captain-decide arm). When the coder reports
/// `cause:self_review_disagreed`, `process_outcomes` synthesizes (in
/// Autonomous mode) or awaits (Supervised / Manual) a captain decision;
/// the outer loop in `handle_brief` must either re-enter to spawn
/// downstream roles (yielded) or terminate the brief as captain-rejected.
///
/// Rich enum, not a bool — yielded vs rejected are semantically distinct
/// outer-loop actions (`continue 'outer` vs `return Ok(VerdictKind::Failed)`).
pub enum OutcomeProcessing {
    Classified {
        shipped_in_batch: Vec<RoleRef>,
        reworks: Vec<(RoleRef, Vec<orchestrator_types::ReviewFinding>)>,
        /// Per-failure tuple carrying the role identity plus the
        /// `Verdict.reason` string the spawner propagated from the
        /// runner's `DoneReason.cause` (issues #1176, #1189). Carried
        /// alongside the role so the operator-visible
        /// `team_failure_detail` on the brief's terminal `:state`
        /// surface can include the diagnostic cause slug, not just the
        /// role name. `None` means the runner emitted a Failed verdict
        /// without a cause (legacy / agent-side gap to close).
        failures: Vec<(RoleRef, Option<String>)>,
    },
    F6YieldedToFsmAdvance,
    F6CaptainRejected,
}

/// Outcome processing pass for one batch of role runs. Iterates the
/// `runs ↔ outcomes` zip, classifying each role's verdict into the three
/// buckets the rework-dispatch and terminal-state phases need
/// (`shipped_in_batch` / `reworks` / `failures`), while handling the F6
/// (`cause:self_review_disagreed`) escalation arm in-place.
///
/// Loop semantics: outer for-loop is partition-and-aggregate
/// (`?` on per-role `outcome_res` short-circuits the whole batch only
/// on infrastructure failure — preserved behaviour). Inner F6 poll is
/// short-circuit-on-terminal — it returns `F6YieldedToFsmAdvance` on
/// FSM advance or `F6CaptainRejected` on terminal `Failed`.
///
/// F6 arm behaviour:
/// - The workspace handle is detached via `workspace.take()` so the FSM
///   driver's cleanup fires on the eventual terminal
///   CaptainAccepted/CaptainRejected transition (no premature teardown).
/// - When `brief.escalation == EscalationMode::Autonomous`, a synthetic
///   `BriefEvent::CaptainAccepted` is pushed via
///   `cli_decide::push_decide_event` with `agent = AUTONOMOUS_AGENT_ID`
///   (distinct from `captain-cli` so dashboards distinguish auto from
///   manual decisions). Supervised / Manual modes park exactly as before.
/// - The inner poll has no upper bound — `watchdog.rs` is the single
///   wall-clock timeout authority for stuck briefs.
///
/// Extracted from `handle_brief` (godobj sweep W17 of #968 §2 Phase 5).
/// Behaviour-preserving — covered end-to-end by
/// `tests/autonomous_resolver_test::autonomous_escalation_synthesizes_captain_accepted_on_coder_disagreed`
/// and
/// `tests/captain_accept_resumes_role_chain_test::captain_accept_resumes_role_chain_without_daemon_restart`.
pub(crate) async fn process_outcomes(
    runs: &[RoleRun],
    outcomes: Vec<Result<orchestrator_types::RunOutcome>>,
    brief: &Brief,
    conn: &mut ConnectionManager,
    workspace: &mut Option<BriefWorkspace>,
) -> Result<OutcomeProcessing> {
    let mut shipped_in_batch: Vec<RoleRef> = Vec::new();
    let mut reworks: Vec<(RoleRef, Vec<orchestrator_types::ReviewFinding>)> = Vec::new();
    let mut failures: Vec<(RoleRef, Option<String>)> = Vec::new();

    for (run, outcome_res) in runs.iter().zip(outcomes) {
        let outcome = outcome_res?;
        tracing::info!(
            brief = %brief.id,
            role = %run.role_ref.name,
            verdict = ?outcome.verdict.kind,
            "role completed"
        );

        // F6 escalation: when the coder reports verdict=Failed with
        // cause=self_review_disagreed, the translator has emitted
        // BriefEvent::CoderDisagreed and the FSM has flipped
        // Walking{Coder} → Walking{OperatorDecision}. The daemon
        // must NOT mark this as a team failure — that would
        // atomically overwrite the FSM's parked state with terminal
        // Failed, breaking captain decide. Dissolves #529 (the F6
        // routing regression caused by the daemon's mini-FSM
        // pre-empting the canonical lifecycle FSM). The spawner
        // propagates `cause:` prefixed reason onto the verdict, see
        // `spawner::compute_verdict`.
        if matches!(outcome.verdict.kind, VerdictKind::Failed)
            && outcome
                .verdict
                .reason
                .as_deref()
                .and_then(|s| s.strip_prefix("cause:"))
                .is_some_and(orchestrator_types::is_disagreement_park_cause)
        {
            tracing::info!(
                brief = %brief.id,
                role = %run.role_ref.name,
                "coder reported self_review_disagreed; team-orchestration yields to FSM (Walking{{OperatorDecision}}) for captain decide"
            );
            return Ok(handle_f6_disagreement(brief, &run.role_ref, conn, workspace).await);
        }
        match outcome.verdict.kind {
            VerdictKind::Shipped => shipped_in_batch.push(run.role_ref.clone()),
            VerdictKind::ReworkNeeded { findings } => {
                // A round whose Blocker findings are SUBSTRATE-ONLY
                // (`ra-query` unavailable — the reviewer's own tooling broke,
                // not the diff) is infra-shaped: it routes `InfraFail` (never a
                // budget-consuming rework, INV-InfraBlockerNoBump) regardless of
                // the verdict's cause slug. A reviewer fence's fail-closed
                // substrate blocker carries no `infra_*` cause, so without this
                // it would default to `Rework` and march a healthy diff toward
                // `Failed{RetryExhausted}` on a broken reviewer substrate (the
                // #1985 scar: brf_work_1917_..._v5). A round mixing a substrate
                // blocker with a genuine code blocker keeps its normal route —
                // substrate noise must not launder a real failure.
                let route = if findings_are_substrate_only(&findings) {
                    ReworkRoute::InfraFail
                } else {
                    rework_route(outcome.verdict.reason.as_deref())
                };
                // Upsert durable failure motive BEFORE routing consumes the
                // findings. Covers all ReworkNeeded paths including
                // substrate-only and infra-classified rounds whose Blocker
                // findings ARE the deep blocker the ledger needs. Latest round
                // wins. Best-effort: a write failure is logged and never blocks
                // any brief step (brief_state_stream.md ## StateProjector
                // #### Retention bounds "Failure-motive durability").
                if let Err(e) = redis_io::upsert_failure_motive(
                    conn,
                    &brief.id,
                    &findings,
                    outcome.verdict.reason.as_deref(),
                    outcome.verdict.at,
                )
                .await
                {
                    tracing::warn!(
                        brief = %brief.id,
                        role = %run.role_ref.name,
                        error = %e,
                        "failure-motive write failed (best-effort); routing unchanged"
                    );
                }
                match route {
                    ReworkRoute::Rework => reworks.push((run.role_ref.clone(), findings)),
                    ReworkRoute::Stay => {
                        // ci-watcher poll-window exhaustion (#1212): CI is
                        // still pending or its status endpoint was
                        // unreachable — not a code failure, not a rework.
                        // The FSM saw `CiResult(Pending)` (a no-op), so the
                        // role stays un-shipped in `Walking.evidence` and
                        // the next iteration's `compute_ready` respawns it
                        // to keep watching. Counting this as rework stalled
                        // the `await_fsm_settled` barrier for 10 minutes
                        // and failed the brief (brf_work_1762_v4 RCA).
                        tracing::info!(
                            brief = %brief.id,
                            role = %run.role_ref.name,
                            reason = ?outcome.verdict.reason,
                            "CI conclusion still pending — role will be respawned to keep watching (not a rework)"
                        );
                    }
                    ReworkRoute::InfraFail => {
                        // Infrastructure-classified failure (INV-InfraBlockerNoBump):
                        // never a budget-consuming rework — the coder has nothing
                        // actionable. Two sources reach here: an `infra_ci` /
                        // `infra_acceptance` cause slug (ci-watcher / acceptance),
                        // and a SUBSTRATE-ONLY finding set (`ra-query` unavailable,
                        // #1985). Until the must_decide_human escalation park
                        // exists, surface it as a terminal failure carrying the
                        // faithful cause (the infra_blocker advisory is already on
                        // the trace). NOT a rework: the budget is untouched and the
                        // coder is not blind-respawned on a broken-substrate round.
                        failures.push((run.role_ref.clone(), outcome.verdict.reason.clone()));
                    }
                }
            }
            _ => failures.push((run.role_ref.clone(), outcome.verdict.reason.clone())),
        }
    }

    Ok(OutcomeProcessing::Classified {
        shipped_in_batch,
        reworks,
        failures,
    })
}

/// F6 disagreement park: detach workspace, log for autonomous briefs, then
/// hand off to [`poll_captain_decision`] until the operator resolves the park.
///
/// Detaches the workspace handle without tearing it down so the FSM driver's
/// cleanup fires on the eventual terminal CaptainAccepted/CaptainRejected
/// transition. The pre-#1388 path auto-synthesized CaptainAccepted for
/// Autonomous briefs (accept-all v0) — rubber-stamping every coder
/// disagreement unreviewed (#1309). Removed: "autonomous" means the
/// Commandant decides, not "the daemon auto-blesses". Once the embedded
/// Commandant role lands (#612), this branch escalates the disagreement to
/// the officer-in-charge; until then the human operator decides via the
/// dashboard.
async fn handle_f6_disagreement(
    brief: &Brief,
    role_ref: &RoleRef,
    conn: &mut ConnectionManager,
    workspace: &mut Option<BriefWorkspace>,
) -> OutcomeProcessing {
    // Detach the workspace handle without tearing it down —
    // the FSM driver's cleanup fires on the eventual
    // terminal CaptainAccepted/CaptainRejected transition.
    let _ = workspace.take();
    // #1388 — interim disagreement policy (pre-embedded-Commandant):
    // the daemon does NOT arbitrate the disagreement. It parks the
    // brief at Walking{OperatorDecision} (the FSM flipped above),
    // preserves the workspace (detached, not torn down, via the
    // `workspace.take()` above), and surfaces the disagreement in the
    // dashboard (the OperatorDecision disagreements payload is rendered
    // by orchestrator-dashboard). The operator decides via
    // `captain decide accept|reject`.
    if brief.escalation == EscalationMode::Autonomous {
        tracing::warn!(
            brief = %brief.id,
            role = %role_ref.name,
            "autonomous brief parked on coder disagreement — auto-accept disabled (#1388); operator decides via dashboard / `captain decide` (embedded Commandant #612 will escalate to the officer-in-charge)"
        );
    }
    poll_captain_decision(&brief.id, &role_ref.name.0, conn).await
}

/// Poll the FSM until the operator resolves a captain-decide park
/// (`CaptainAccepted` → `Walking{None}`) or the brief reaches terminal
/// `Failed`. Returns `F6YieldedToFsmAdvance` on FSM advance or
/// `F6CaptainRejected` on `Failed`.
///
/// Park inside the outer iteration until the FSM resolves the
/// operator-decision (operator runs `captain decide accept|reject`).
/// The poll has no upper bound: per #1388 a parked brief survives
/// until decision — `reaper_ports::is_orphan` and `is_trace_orphan`
/// both exempt Walking{OperatorDecision}, so the wall-clock reaper
/// no longer kills it. The brief holds its project permit until the
/// decision (the operator sees it in the dashboard and decides
/// promptly); permit-release-on-park is a follow-up (#1322 GAP-3).
async fn poll_captain_decision(
    brief_id: &BriefId,
    role_name: &str,
    conn: &mut ConnectionManager,
) -> OutcomeProcessing {
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let state = match read_brief_state(conn, brief_id).await {
            Ok(Some(rec)) => rec.state,
            Ok(None) => continue,
            Err(e) => {
                tracing::warn!(
                    brief = %brief_id,
                    error = %e,
                    "operator-decision poll: FSM state read failed; retrying"
                );
                continue;
            }
        };
        match state {
            BriefState::Walking {
                run_data: RunData::None,
                ..
            } => {
                tracing::info!(
                    brief = %brief_id,
                    role = %role_name,
                    "operator-decision poll: FSM advanced past park; resuming outer loop to spawn downstream role(s)"
                );
                return OutcomeProcessing::F6YieldedToFsmAdvance;
            }
            BriefState::Failed { .. } => {
                tracing::info!(
                    brief = %brief_id,
                    role = %role_name,
                    "operator-decision poll: FSM reached terminal Failed (captain rejected or other failure); returning"
                );
                return OutcomeProcessing::F6CaptainRejected;
            }
            BriefState::Walking {
                run_data: RunData::OperatorDecision { .. },
                ..
            } => continue,
            _ => continue,
        }
    }
}
