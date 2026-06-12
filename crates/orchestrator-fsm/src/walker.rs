//! Topology-walker advance + late-event fence for the FSM transition
//! function. Moved verbatim from `orchestrator_types::lifecycle`
//! (audit cluster 2).

use crate::gate::decide;
use crate::rework::increment_or_fail;
use orchestrator_types::lifecycle::{
    BriefState, Decide, GateConfig, InvalidTransition, Reason, RetryBudget, WalkConfig,
};
use orchestrator_types::run_data::RunData;
use orchestrator_types::team::NodeId;
use orchestrator_types::{EventVerdict, ReviewFinding};
use std::collections::BTreeMap;

/// Findings context bundled for `advance_walker` to stay within the
/// 7-argument limit while carrying both thread-through slices together
/// (INV-DurableAccept, `brief_retry_budget.md`).
pub(crate) struct WalkFindings<'a> {
    pub(crate) prior_round: &'a [ReviewFinding],
    pub(crate) waived: &'a [ReviewFinding],
}

/// Walker advance: called after `evidence[reporter] = verdict` was
/// recorded. For each downstream of `reporter` in the adjacency, check
/// whether that downstream's gate (expected_inbound + policy) is
/// satisfied by the new evidence. Advance to the first downstream
/// whose gate Passes; on Wait/Reject/Rework, apply the canonical
/// response without advancing.
///
/// `inherited_run_data` is the `run_data` payload the reporter's
/// `RoleDone` event carried (e.g. `Some(PrTracking{..})` from the
/// shipper). It is propagated to the next node's `Walking` state only
/// when the next node's `class` opts in (here we treat any non-None
/// inherited payload as opt-in; the runtime convention is that
/// shippers and shipper-like roles emit non-None payloads and only
/// PrTracking-consumer nodes should be downstream of them).
///
/// `prior_round_findings` is the Blocker subset from the prior rework
/// round, threaded through normal advances unchanged. On gate-based
/// `Decide::Rework` (where the reporter shipped but an accumulated gate
/// decided rework), it is reset to `vec![]` and the round is treated as
/// non-converging — explicit `ReworkNeeded/Failed` verdicts handled in
/// `rewind_to_entry` carry convergence semantics instead.
///
/// `waived_findings` is the INV-DurableAccept waiver set, threaded
/// through unchanged in all paths.
///
/// If the reporter has no downstreams in adjacency, the walk has
/// reached a sink — terminal `Shipped`.
pub(crate) fn advance_walker(
    reporter: &NodeId,
    new_evidence: BTreeMap<NodeId, EventVerdict>,
    inherited_run_data: RunData,
    retry: RetryBudget,
    walk_config: &WalkConfig,
    entry_node: &NodeId,
    wf: WalkFindings<'_>,
) -> Result<BriefState, Box<InvalidTransition>> {
    let downstreams: &[NodeId] = walk_config
        .adjacency
        .get(reporter)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    if downstreams.is_empty() {
        return Ok(BriefState::Shipped);
    }

    for d in downstreams {
        let Some(node_cfg) = walk_config.node_configs.get(d) else {
            continue;
        };
        let gate = GateConfig {
            expected_roles: node_cfg
                .expected_inbound
                .iter()
                .map(|n| n.0.clone())
                .collect(),
            policy: node_cfg.policy.clone(),
        };
        let received_for_d: BTreeMap<String, EventVerdict> = new_evidence
            .iter()
            .filter(|(k, _)| node_cfg.expected_inbound.contains(k))
            .map(|(k, v)| (k.0.clone(), *v))
            .collect();
        match decide(&received_for_d, &gate) {
            Decide::Pass => {
                let next_run_data = if matches!(inherited_run_data, RunData::PrTracking { .. }) {
                    inherited_run_data
                } else {
                    RunData::None
                };
                return Ok(BriefState::Walking {
                    node_id: d.clone(),
                    evidence: new_evidence,
                    run_data: next_run_data,
                    retry,
                    prior_round_findings: wf.prior_round.to_vec(),
                    waived_findings: wf.waived.to_vec(),
                });
            }
            Decide::Wait => continue,
            Decide::Rework { detail: _ } => {
                let waived_owned = wf.waived.to_vec();
                return Ok(increment_or_fail(retry, |next| BriefState::Walking {
                    node_id: entry_node.clone(),
                    evidence: BTreeMap::new(),
                    run_data: RunData::None,
                    retry: next,
                    prior_round_findings: vec![],
                    waived_findings: waived_owned,
                }));
            }
            Decide::Reject { detail } => {
                return Ok(BriefState::Failed {
                    reason: Reason::AcceptanceFailed { detail },
                });
            }
        }
    }

    // No downstream advanced — stay at reporter with the updated
    // evidence and inherited run_data so a future RoleDone for one of
    // reporter's siblings can complete the gate.
    Ok(BriefState::Walking {
        node_id: reporter.clone(),
        evidence: new_evidence,
        run_data: inherited_run_data,
        retry,
        prior_round_findings: wf.prior_round.to_vec(),
        waived_findings: wf.waived.to_vec(),
    })
}

/// Late-event fence: a `RoleDone` for `reporter` while the walker's
/// current position is `current` is a "late event" when `reporter` is
/// strictly upstream of `current` in the adjacency (i.e., the walker
/// has already moved past it). In that case `handle()` returns the
/// state unchanged and the lifecycle_driver logs a warn.
///
/// Implementation: reachability from `reporter` to `current` in the
/// adjacency-forward direction. If `current` is reachable from
/// `reporter` (and they're not equal), `reporter` is upstream → late.
pub(crate) fn is_late_event(reporter: &NodeId, current: &NodeId, walk_config: &WalkConfig) -> bool {
    if reporter == current {
        return false;
    }
    // BFS forward from reporter; if we reach current, reporter is upstream.
    let mut frontier: Vec<NodeId> = walk_config
        .adjacency
        .get(reporter)
        .cloned()
        .unwrap_or_default();
    let mut visited: std::collections::HashSet<NodeId> = std::collections::HashSet::new();
    while let Some(n) = frontier.pop() {
        if &n == current {
            return true;
        }
        if !visited.insert(n.clone()) {
            continue;
        }
        if let Some(adj) = walk_config.adjacency.get(&n) {
            frontier.extend(adj.iter().cloned());
        }
    }
    false
}
