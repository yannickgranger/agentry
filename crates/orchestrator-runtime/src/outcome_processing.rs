use crate::brief_execution_driver::RoleRun;
use crate::lifecycle_redis::read_brief_state;
use crate::workspace::BriefWorkspace;
use orchestrator_infra::Result;
use orchestrator_types::lifecycle::BriefState;
use orchestrator_types::{Brief, EscalationMode, RoleRef, RunData, VerdictKind};
use redis::aio::ConnectionManager;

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

    for (run, outcome_res) in runs.iter().zip(outcomes.into_iter()) {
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
            && outcome.verdict.reason.as_deref() == Some("cause:self_review_disagreed")
        {
            tracing::info!(
                brief = %brief.id,
                role = %run.role_ref.name,
                "coder reported self_review_disagreed; team-orchestration yields to FSM (Walking{{OperatorDecision}}) for captain decide"
            );
            // Detach the workspace handle without tearing it down —
            // the FSM driver's cleanup fires on the eventual
            // terminal CaptainAccepted/CaptainRejected transition.
            let _ = workspace.take();
            // F6 autonomous resolution: when the brief's escalation
            // mode is Autonomous, synthesize a CaptainAccepted onto
            // the trace stream with `agent = "autonomous-policy"`
            // (distinct from `captain-cli` so dashboards and audit
            // can distinguish auto-decisions). The pure FSM is
            // unchanged; the synthetic event is consumed by the
            // per-brief lifecycle driver identically to a manual
            // `captain decide accept`. Supervised / Manual modes
            // continue to park exactly as before.
            if brief.escalation == EscalationMode::Autonomous {
                crate::cli_decide::push_decide_event(
                    conn,
                    brief.id.0.as_str(),
                    &orchestrator_types::lifecycle::BriefEvent::CaptainAccepted,
                    crate::cli_decide::AUTONOMOUS_AGENT_ID,
                )
                .await?;
                tracing::info!(
                    brief = %brief.id,
                    actor = crate::cli_decide::AUTONOMOUS_AGENT_ID,
                    "autonomous-policy: synthesized CaptainAccepted for parked brief"
                );
            }
            // Park inside the outer iteration until the FSM resolves
            // the operator-decision. Pre-fix the daemon returned
            // here, so the only re-entry path was
            // `daemon_resume::reattach_brief` on the next daemon boot
            // — observed as briefs sitting at `Walking{OperatorDecision}`
            // for an hour and then getting reaped by the wall-clock
            // watchdog. The poll has no upper bound; the wall-clock
            // reaper at `watchdog.rs` is the single timeout authority
            // for stuck briefs.
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                let state = match read_brief_state(conn, &brief.id).await {
                    Ok(Some(rec)) => rec.state,
                    Ok(None) => continue,
                    Err(e) => {
                        tracing::warn!(
                            brief = %brief.id,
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
                            brief = %brief.id,
                            role = %run.role_ref.name,
                            "operator-decision poll: FSM advanced past park; resuming outer loop to spawn downstream role(s)"
                        );
                        return Ok(OutcomeProcessing::F6YieldedToFsmAdvance);
                    }
                    BriefState::Failed { .. } => {
                        tracing::info!(
                            brief = %brief.id,
                            role = %run.role_ref.name,
                            "operator-decision poll: FSM reached terminal Failed (captain rejected or other failure); returning"
                        );
                        return Ok(OutcomeProcessing::F6CaptainRejected);
                    }
                    BriefState::Walking {
                        run_data: RunData::OperatorDecision { .. },
                        ..
                    } => continue,
                    _ => continue,
                }
            }
        }
        match outcome.verdict.kind {
            VerdictKind::Shipped => shipped_in_batch.push(run.role_ref.clone()),
            VerdictKind::ReworkNeeded { findings } => {
                reworks.push((run.role_ref.clone(), findings));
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
