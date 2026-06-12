//! The pure FSM transition function — `handle(state, event, walk_config,
//! entry_node)`. Moved verbatim from `orchestrator_types::lifecycle`
//! (audit cluster 2); the types it transitions stay there.

use crate::rework::{increment_or_fail, is_waived, rewind_to_entry, rewind_to_entry_keep_budget};
use crate::walker::{advance_walker, is_late_event, WalkFindings};
use orchestrator_types::lifecycle::{
    BriefEvent, BriefState, CiState, InvalidTransition, Reason, RetryBudget, WalkConfig,
};
use orchestrator_types::run_data::RunData;
use orchestrator_types::team::NodeId;
use orchestrator_types::{EventVerdict, ReviewFinding, Severity};
use std::collections::BTreeMap;

/// Pure transition function. Returns the new state for a valid transition,
/// or `InvalidTransition` for an event that is not allowed in the current
/// state. Never panics, never awaits, never performs I/O.
///
/// Post-#495-beta-b shape: drives a generic topology-walker. Inputs are
/// the current `BriefState`, the next `BriefEvent`, the precomputed
/// `WalkConfig` for the brief's team topology (adjacency + per-node
/// gate config), and `entry_node` (the unique topology root — the node
/// whose `expected_inbound` is empty; the projector computes it once
/// from `WalkConfig` and threads it here on every call).
///
/// Retry-budget contract: when a transition would push `attempt > max`
/// on a non-terminal state, the function returns `Failed{RetryExhausted}`
/// instead of the proposed next state.
///
/// Error type is boxed because [`InvalidTransition`] embeds `BriefState +
/// BriefEvent`, both of which grow whenever a new variant lands; clippy's
/// `result_large_err` lint (denied as error in CI) flags the unboxed
/// shape once the inner pair crosses the 128-byte threshold.
pub fn handle(
    state: &BriefState,
    event: &BriefEvent,
    walk_config: &WalkConfig,
    entry_node: &NodeId,
) -> Result<BriefState, Box<InvalidTransition>> {
    let invalid = || {
        Err(Box::new(InvalidTransition {
            from: state.clone(),
            event: event.clone(),
        }))
    };

    // Universal aborts on every non-terminal state.
    if !matches!(state, BriefState::Shipped | BriefState::Failed { .. }) {
        match event {
            BriefEvent::AbortRequested { actor, message } => {
                return Ok(BriefState::Failed {
                    reason: Reason::AbortRequested {
                        actor: actor.clone(),
                        message: message.clone(),
                    },
                });
            }
            BriefEvent::BudgetExhausted => {
                return Ok(BriefState::Failed {
                    reason: Reason::BudgetExhausted,
                });
            }
            _ => {}
        }
    }

    match (state, event) {
        // ---- Submitted ----
        // First coder spawn: enter Walking at the entry node. The
        // node_id comes from the event's role_name (the spawner-emitted
        // role identifier) — DO NOT hardcode any coder role name here.
        // The entry_node arg is the topology root (computed by the
        // projector from WalkConfig.adjacency) and must equal
        // NodeId(role_name) for a well-formed dispatch; if it doesn't,
        // that's a topology-vs-spawn mismatch and we trust the event
        // since it reflects the actually-spawned role.
        (
            BriefState::Submitted,
            BriefEvent::CoderStarted {
                agent_id,
                role_name,
                ..
            },
        ) => Ok(BriefState::Walking {
            node_id: NodeId(role_name.clone()),
            evidence: BTreeMap::new(),
            run_data: RunData::Coder {
                agent_id: agent_id.clone(),
            },
            retry: RetryBudget {
                attempt: 1,
                max: walk_config.max_attempts,
            },
            prior_round_findings: vec![],
            waived_findings: vec![],
        }),

        // ---- Submitted + RoleStarted (non-coder entry node) ----
        // The spawn-side symmetry of CoderStarted for a non-coder entry
        // node: enter Walking at the entry node keyed off the event's
        // role_name with RunData::None (no coder agent payload). The FSM
        // stays role-kind-free — the translator decides which entry event
        // to emit by entry-node identity.
        (BriefState::Submitted, BriefEvent::RoleStarted { role_name, .. }) => {
            Ok(BriefState::Walking {
                node_id: NodeId(role_name.clone()),
                evidence: BTreeMap::new(),
                run_data: RunData::None,
                retry: RetryBudget {
                    attempt: 1,
                    max: walk_config.max_attempts,
                },
                prior_round_findings: vec![],
                waived_findings: vec![],
            })
        }

        // ---- Walking + preflight smell (only at the entry coder node) ----
        (
            BriefState::Walking {
                node_id,
                run_data: RunData::Coder { .. },
                ..
            },
            BriefEvent::PreflightSmellDetected { .. },
        ) if node_id == entry_node => Ok(BriefState::Failed {
            reason: Reason::PreflightSmell,
        }),

        // ---- Walking + no-op short-circuit (only at the entry coder node) ----
        // Acceptance passed against work already on base; skip every
        // downstream node since there's nothing to operate on.
        (
            BriefState::Walking {
                node_id,
                run_data: RunData::Coder { .. },
                ..
            },
            BriefEvent::CoderDoneNoOp { .. },
        ) if node_id == entry_node => Ok(BriefState::Shipped),

        // ---- Walking + CoderDisagreed (only at coder node with Coder run_data) ----
        // Flip the run_data to OperatorDecision; keep the node_id and
        // evidence intact. The brief is now parked awaiting captain decide.
        (
            BriefState::Walking {
                node_id,
                evidence,
                run_data: RunData::Coder { .. },
                retry,
                prior_round_findings,
                waived_findings,
            },
            BriefEvent::CoderDisagreed { disagreements },
        ) => Ok(BriefState::Walking {
            node_id: node_id.clone(),
            evidence: evidence.clone(),
            run_data: RunData::OperatorDecision {
                disagreements: disagreements.clone(),
            },
            retry: *retry,
            prior_round_findings: prior_round_findings.clone(),
            waived_findings: waived_findings.clone(),
        }),

        // ---- Walking + CaptainAccepted (only with OperatorDecision run_data) ----
        // Treat as if the coder had shipped: record Shipped in evidence
        // and advance the walker. The agent_id is no longer known
        // (operator-decision park is post-coder-exit), so run_data resets
        // to None on the next node.
        //
        // INV-DurableAccept: capture park-round Blocker identities from
        // `prior_round_findings` as the brief's waived findings. These are
        // already the Blocker subset (set by `rewind_to_entry`), so no
        // re-filter is needed here. The accept replaces any prior waiver.
        (
            BriefState::Walking {
                node_id,
                evidence,
                run_data: RunData::OperatorDecision { .. },
                retry,
                prior_round_findings,
                ..
            },
            BriefEvent::CaptainAccepted,
        ) => {
            let mut new_evidence = evidence.clone();
            new_evidence.insert(node_id.clone(), EventVerdict::Shipped);
            let waived = prior_round_findings.clone();
            advance_walker(
                node_id,
                new_evidence,
                RunData::None,
                *retry,
                walk_config,
                entry_node,
                WalkFindings {
                    prior_round: prior_round_findings,
                    waived: &waived,
                },
            )
        }

        // ---- Walking + CaptainRejected ----
        (
            BriefState::Walking {
                run_data: RunData::OperatorDecision { .. },
                ..
            },
            BriefEvent::CaptainRejected { reason },
        ) => Ok(BriefState::Failed {
            reason: Reason::CaptainRejectedDisagreement {
                reason: reason.clone(),
            },
        }),

        // ---- Walking + CaptainRework (re-run the coder sub-dag with directives) ----
        // The third decision outcome: neither ship (CaptainAccepted) nor fail
        // (CaptainRejected), but rework. A captain decide-rework PRESERVES the
        // retry budget — it is a deliberate decision, not an auto-rework attempt,
        // so it never consumes the auto-rework budget and never instant-fails a
        // brief parked at attempt==max (#1578). The corrective directives reach
        // the re-spawned coder out-of-band, via the trace findings-message
        // `cli_decide::run_rework` appends (the same channel a reviewer
        // `ReworkNeeded` uses in `dispatch_reworks`), so no FSM state carries
        // them — the rewind only re-runs the sub-dag.
        (
            BriefState::Walking {
                run_data: RunData::OperatorDecision { .. },
                retry,
                waived_findings,
                ..
            },
            BriefEvent::CaptainRework { .. },
        ) => Ok(rewind_to_entry_keep_budget(
            *retry,
            entry_node,
            waived_findings,
        )),

        // ---- Walking + RoleDone (the universal node-completion event) ----
        // Update evidence with the just-reported node's verdict, then
        // advance the walker based on adjacency + per-node gates.
        // Late-event check: if the reporting node is upstream of the
        // current walker position (i.e., already passed), drop silently
        // (return state unchanged). The lifecycle_driver caller is
        // expected to emit a tracing::warn for the dropped event but
        // does so by detecting state == new_state with event = RoleDone.
        (
            BriefState::Walking {
                node_id,
                evidence,
                run_data,
                retry,
                prior_round_findings,
                waived_findings,
            },
            BriefEvent::RoleDone {
                node_id: reporter,
                verdict,
                findings,
                run_data: rd_payload,
            },
        ) => {
            if is_late_event(reporter, node_id, walk_config) {
                return Ok(BriefState::Walking {
                    node_id: node_id.clone(),
                    evidence: evidence.clone(),
                    run_data: run_data.clone(),
                    retry: *retry,
                    prior_round_findings: prior_round_findings.clone(),
                    waived_findings: waived_findings.clone(),
                });
            }
            let mut new_evidence = evidence.clone();
            new_evidence.insert(reporter.clone(), *verdict);
            let inherited_run_data = rd_payload.clone().unwrap_or(RunData::None);
            match verdict {
                EventVerdict::Shipped => advance_walker(
                    reporter,
                    new_evidence,
                    inherited_run_data,
                    *retry,
                    walk_config,
                    entry_node,
                    WalkFindings {
                        prior_round: prior_round_findings,
                        waived: waived_findings,
                    },
                ),
                EventVerdict::ReworkNeeded | EventVerdict::Failed => {
                    // INV-DurableAccept: filter out Blocker findings whose identity was
                    // waived at CaptainAccepted before applying rewind classification.
                    // When no Blockers survive the filter, treat the verdict as Shipped
                    // and advance — a reviewer re-flagging an accepted finding is not a
                    // rework. Empty waiver set is handled implicitly: is_waived returns
                    // false for every finding when waived is empty, so effective_findings
                    // equals findings unchanged.
                    let effective_findings: Vec<ReviewFinding> = findings
                        .iter()
                        .filter(|f| !is_waived(f, waived_findings))
                        .cloned()
                        .collect();
                    let surviving_blockers = effective_findings
                        .iter()
                        .any(|f| matches!(f.severity, Severity::Blocker));
                    if !waived_findings.is_empty() && !surviving_blockers {
                        // All Blockers were waived — advance as Shipped.
                        advance_walker(
                            reporter,
                            new_evidence,
                            inherited_run_data,
                            *retry,
                            walk_config,
                            entry_node,
                            WalkFindings {
                                prior_round: prior_round_findings,
                                waived: waived_findings,
                            },
                        )
                    } else {
                        Ok(rewind_to_entry(
                            *retry,
                            entry_node,
                            &effective_findings,
                            prior_round_findings,
                            waived_findings,
                        ))
                    }
                }
                EventVerdict::Escalated => Ok(BriefState::Failed {
                    reason: Reason::AcceptanceFailed {
                        detail: format!("{} escalated", reporter.0),
                    },
                }),
                EventVerdict::Rejected => Ok(BriefState::Failed {
                    reason: Reason::AcceptanceFailed {
                        detail: format!("{} rejected", reporter.0),
                    },
                }),
            }
        }

        // ---- Walking + CoderStarted (rework re-spawn at entry node) ----
        (
            BriefState::Walking {
                retry,
                prior_round_findings,
                waived_findings,
                ..
            },
            BriefEvent::CoderStarted {
                agent_id,
                role_name,
                ..
            },
        ) if role_name == &entry_node.0 => Ok(BriefState::Walking {
            node_id: entry_node.clone(),
            evidence: BTreeMap::new(),
            run_data: RunData::Coder {
                agent_id: agent_id.clone(),
            },
            retry: *retry,
            prior_round_findings: prior_round_findings.clone(),
            waived_findings: waived_findings.clone(),
        }),

        // ---- Walking + CiResult ----
        // CI watcher reports success/failure/pending. Success → terminal
        // Shipped; failed → rewind to entry (or RetryExhausted);
        // pending → stay. We accept any run_data shape — when PrTracking
        // is plumbed end-to-end (B7 follow-up), the run_data carries
        // the head_sha and the daemon's rebase plumbing uses it; until
        // then we ignore the run_data variant on the CiResult arm.
        (
            BriefState::Walking {
                retry,
                waived_findings,
                ..
            },
            BriefEvent::CiResult { state: ci, .. },
        ) => match ci {
            CiState::Success => Ok(BriefState::Shipped),
            CiState::Failed => {
                let waived = waived_findings.clone();
                Ok(increment_or_fail(*retry, |next| BriefState::Walking {
                    node_id: entry_node.clone(),
                    evidence: BTreeMap::new(),
                    run_data: RunData::None,
                    retry: next,
                    prior_round_findings: vec![],
                    waived_findings: waived,
                }))
            }
            CiState::Pending => Ok(state.clone()),
        },

        // ---- Walking + RebaseStarted (no state change) ----
        (BriefState::Walking { .. }, BriefEvent::RebaseStarted) => Ok(state.clone()),

        // ---- Walking + Rebased: update head_sha when run_data carries
        // PrTracking; otherwise no-op stay.
        (
            BriefState::Walking {
                node_id,
                evidence,
                run_data:
                    RunData::PrTracking {
                        pr_number,
                        head_sha: _,
                    },
                retry,
                prior_round_findings,
                waived_findings,
            },
            BriefEvent::Rebased { new_head_sha },
        ) => Ok(BriefState::Walking {
            node_id: node_id.clone(),
            evidence: evidence.clone(),
            run_data: RunData::PrTracking {
                pr_number: *pr_number,
                head_sha: new_head_sha.clone(),
            },
            retry: *retry,
            prior_round_findings: prior_round_findings.clone(),
            waived_findings: waived_findings.clone(),
        }),
        (BriefState::Walking { .. }, BriefEvent::Rebased { .. }) => Ok(state.clone()),

        // ---- Failed + RetryRequested (operator-driven retry) ----
        (BriefState::Failed { .. }, BriefEvent::RetryRequested { .. }) => Ok(BriefState::Submitted),

        // ---- Everything else: not allowed in this state. ----
        _ => invalid(),
    }
}
