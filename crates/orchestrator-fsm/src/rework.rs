//! Retry-budget and rewind helpers for the FSM transition function —
//! `increment_or_fail`, the INV-ConvergingRoundNoBump / INV-DurableAccept
//! finding classifiers, and the two entry-rewind builders. Moved verbatim
//! from `orchestrator_types::lifecycle` (audit cluster 2).

use orchestrator_types::lifecycle::{BriefState, Reason, RetryBudget, MAXIMUM_ATTEMPT_CAP};
use orchestrator_types::run_data::RunData;
use orchestrator_types::team::NodeId;
use orchestrator_types::{FindingOrigin, ReviewFinding, Severity};
use std::collections::BTreeMap;

/// Increment a `RetryBudget` and either build the proposed state with the
/// new budget, or short-circuit to `Failed{RetryExhausted}` when the
/// increment would breach `max`.
pub(crate) fn increment_or_fail(
    retry: RetryBudget,
    build: impl FnOnce(RetryBudget) -> BriefState,
) -> BriefState {
    let next = RetryBudget {
        attempt: retry.attempt.saturating_add(1),
        max: retry.max,
    };
    if next.attempt > next.max {
        BriefState::Failed {
            reason: Reason::RetryExhausted,
        }
    } else {
        build(next)
    }
}

/// The comparison key for INV-ConvergingRoundNoBump (`brief_retry_budget.md`).
/// For Mechanical findings with a named rule, uses `(file, rule)`.
/// For all other findings (Mechanical without rule, Model), uses `(file, message)`.
fn finding_key(f: &ReviewFinding) -> (Option<String>, String) {
    let discriminant = match &f.origin {
        FindingOrigin::Mechanical { rule: Some(r), .. } => r.clone(),
        _ => f.message.clone(),
    };
    (f.file.clone(), discriminant)
}

/// True iff the new findings are disjoint from prior-round Blockers —
/// no Blocker in `new_findings` matches any Blocker in `prior` by
/// `finding_key`. Returns `false` when `prior` has no Blockers (first
/// round or captain rework: no prior to diverge from, so treated as
/// non-converging to preserve the existing budget-bump semantics).
fn is_converging_round(new_findings: &[ReviewFinding], prior: &[ReviewFinding]) -> bool {
    let prior_keys: std::collections::HashSet<(Option<String>, String)> = prior
        .iter()
        .filter(|f| matches!(f.severity, Severity::Blocker))
        .map(finding_key)
        .collect();
    if prior_keys.is_empty() {
        return false;
    }
    !new_findings
        .iter()
        .filter(|f| matches!(f.severity, Severity::Blocker))
        .any(|f| prior_keys.contains(&finding_key(f)))
}

/// True iff `f` is a Blocker whose `finding_key` identity matches any finding
/// in `waived`. Non-Blocker findings are never waived.
/// (INV-DurableAccept, `brief_retry_budget.md`)
pub(crate) fn is_waived(f: &ReviewFinding, waived: &[ReviewFinding]) -> bool {
    if !matches!(f.severity, Severity::Blocker) {
        return false;
    }
    let key = finding_key(f);
    waived.iter().any(|w| finding_key(w) == key)
}

/// The full-reset rewind: re-enter the topology at `entry_node` with empty
/// evidence and no `run_data` so the whole sub-dag re-runs. Applies
/// INV-ConvergingRoundNoBump: when no Blocker in `new_findings` repeats a
/// Blocker from `prior` (by `finding_key` identity), the round is converging
/// and counts only against `MAXIMUM_ATTEMPT_CAP` without consuming the
/// topology `max`. Non-converging rounds call `increment_or_fail` unchanged.
/// `prior_round_findings` on the next state is set to the Blocker subset of
/// `new_findings` in both paths, for the next round's comparison.
/// `waived` is threaded through unchanged (brief-scoped per INV-DurableAccept).
pub(crate) fn rewind_to_entry(
    retry: RetryBudget,
    entry_node: &NodeId,
    new_findings: &[ReviewFinding],
    prior: &[ReviewFinding],
    waived: &[ReviewFinding],
) -> BriefState {
    let next_blockers: Vec<ReviewFinding> = new_findings
        .iter()
        .filter(|f| matches!(f.severity, Severity::Blocker))
        .cloned()
        .collect();
    if is_converging_round(new_findings, prior) {
        let next_attempt = retry.attempt.saturating_add(1);
        // INV-ConvergingRoundNoBump: converging rounds do NOT consume the
        // topology `max`; they count only against MAXIMUM_ATTEMPT_CAP, the
        // absolute backstop. REWORK_HARD_CAP binds non-converging rounds via
        // `increment_or_fail`; applying it here would terminate genuinely
        // converging work prematurely.
        if next_attempt > MAXIMUM_ATTEMPT_CAP {
            return BriefState::Failed {
                reason: Reason::RetryExhausted,
            };
        }
        BriefState::Walking {
            node_id: entry_node.clone(),
            evidence: BTreeMap::new(),
            run_data: RunData::None,
            retry: RetryBudget {
                attempt: next_attempt,
                max: retry.max,
            },
            prior_round_findings: next_blockers,
            waived_findings: waived.to_vec(),
        }
    } else {
        let waived_owned = waived.to_vec();
        increment_or_fail(retry, move |next| BriefState::Walking {
            node_id: entry_node.clone(),
            evidence: BTreeMap::new(),
            run_data: RunData::None,
            retry: next,
            prior_round_findings: next_blockers,
            waived_findings: waived_owned,
        })
    }
}

/// Budget-preserving rewind: re-enter the topology at `entry_node` with empty
/// evidence and no `run_data` so the whole sub-dag re-runs, but leaves
/// `RetryBudget` unchanged. A captain decide-rework is a deliberate operator
/// decision, not an auto-rework attempt, so it must not consume the
/// auto-rework budget and must not instant-fail a brief parked at
/// `attempt == max` (#1578, per `specs/concepts/brief_retry_budget.md ##
/// RetryBudget`). Resets `prior_round_findings` so the next round is not
/// compared against findings from before the operator intervention.
/// Threads `waived` through unchanged (brief-scoped per INV-DurableAccept).
pub(crate) fn rewind_to_entry_keep_budget(
    retry: RetryBudget,
    entry_node: &NodeId,
    waived: &[ReviewFinding],
) -> BriefState {
    BriefState::Walking {
        node_id: entry_node.clone(),
        evidence: BTreeMap::new(),
        run_data: RunData::None,
        retry,
        prior_round_findings: vec![],
        waived_findings: waived.to_vec(),
    }
}
