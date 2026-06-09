//! Mission — the Captain's standing engagement with one `target_repo`.
//! Per specs/concepts/mission.md.

use std::collections::HashMap;

use crate::brief::BriefId;
use crate::target_repo::TargetRepo;
use serde::{Deserialize, Serialize};

/// The only durable surface of a Mission — the tiny seed `MissionState`
/// (a later slice) is re-derived from it. Per `specs/concepts/mission.md
/// ## MissionIntent`. Carries NO derived field (`progress`/`in_flight`/
/// `candidate_space`) — fenced by
/// `.cfdb/queries/arch-ban-mission-intent-derived-fields.cypher`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissionIntent {
    /// Per-`target_repo` engagement; no cross-repo auto-promotion.
    pub target_repo: TargetRepo,
    /// Reviewed (L2) objective pointers. Order is the SELECT cursor.
    pub objectives: Vec<MissionObjective>,
    /// L3 continuity cursor — the last SELECT override rationale (#228 handoff).
    #[serde(default)]
    pub select_rationale: Option<String>,
}

/// One objective pointer inside `MissionIntent` — a forge-anchored pointer
/// plus its justification, never a copy of the work. Per
/// `specs/concepts/mission.md ## MissionObjective`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissionObjective {
    /// Forge issue number — the machine anchor the roadmap already cites.
    pub issue_number: u64,
    /// Operator/roadmap priority (lower = higher).
    pub priority: u8,
    /// Why this objective is on the seed.
    pub rationale: String,
    /// What it cites: a forge issue / roadmap reference / operator directive.
    pub derivation_source: String,
}

/// Derived lifecycle status for one seed objective — held on `MissionState`,
/// **never persisted** on `MissionIntent`/`MissionObjective`. Resolved by the
/// ORIENT fold from forge issue state + `BriefOutcome`s (empty in P2).
/// Per `specs/concepts/mission.md ## ObjectiveState`.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObjectiveState {
    /// In the intent, no brief dispatched yet.
    Pending,
    /// At least one brief is in flight advancing it.
    Active,
    /// A `Shipped` `BriefOutcome` whose contract anchors resolved. Set by the
    /// B6 valuation feed; always absent in the P2 fold (empty outcome vector).
    Achieved,
    /// Cannot proceed: an unmet `blocked by` dependency or external blocker.
    /// In P2, signalled by `dep_ready = false` on the `OffensiveCandidate`.
    Blocked,
    /// Handed to the operator on the must-decide-human channel.
    Escalated,
    /// Descoped by forge close-as-wontfix or an operator directive.
    Abandoned,
}

/// One offensive candidate in `MissionState.candidate_space` — pre-computed
/// by the caller from forge/cfdb before the pure ORIENT fold runs.
/// Per `specs/concepts/mission.md ## OffensiveCandidate`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OffensiveCandidate {
    /// Forge issue number — matches `MissionObjective.issue_number`.
    pub issue_ref: u64,
    /// All `blocked by` dependencies satisfied (pre-computed by caller).
    pub dep_ready: bool,
    /// cfdb-resolved touched-cluster size (pre-computed by caller).
    pub blast_radius: u32,
}

/// The re-derived ORIENT projection — never persisted. Computed by `orient`
/// from `MissionIntent` + a caller-gathered forge/cfdb/in-flight snapshot.
/// Per `specs/concepts/mission.md ## MissionState`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissionState {
    /// Count of `Achieved` objectives. In P2 (empty outcome vector) always `0`.
    pub progress: u32,
    /// Brief IDs currently in flight for this repo, from
    /// `agentry:repo:{slug}:inflight`. Untyped Redis by the caller.
    pub in_flight: Vec<BriefId>,
    /// Offensive candidates for the SELECT phase — dep_ready and blast_radius
    /// pre-computed by the caller.
    pub candidate_space: Vec<OffensiveCandidate>,
    /// Derived per-objective view: issue_number → `ObjectiveState`, in seed
    /// order. Recomputed by the fold from the same snapshot; not persisted.
    pub objective_states: HashMap<u64, ObjectiveState>,
}

/// Pure ORIENT fold — re-derives `MissionState` from the durable `MissionIntent`
/// seed plus caller-gathered forge/cfdb/in-flight snapshot data. Non-`async`,
/// no I/O, no `ConnectionManager`. Per `specs/concepts/mission.md ## MissionState`.
///
/// `active_issue_numbers` — issue numbers that have at least one in-flight brief
/// advancing them (caller resolves from the in-flight brief set + brief metadata).
/// `abandoned_issue_numbers` — issues closed-as-wontfix or operator-removed.
/// `escalated_issue_numbers` — issues on the must-decide-human channel.
///
/// `Achieved` is never set in P2 (requires `BriefOutcome`, gated B6); the B6
/// slice will extend this signature with `outcomes: &[BriefOutcome]`.
pub fn orient(
    intent: &MissionIntent,
    candidates: Vec<OffensiveCandidate>,
    in_flight_brief_ids: Vec<BriefId>,
    active_issue_numbers: &[u64],
    abandoned_issue_numbers: &[u64],
    escalated_issue_numbers: &[u64],
) -> MissionState {
    let objective_states: HashMap<u64, ObjectiveState> = intent
        .objectives
        .iter()
        .map(|obj| {
            let n = obj.issue_number;
            let state = if abandoned_issue_numbers.contains(&n) {
                ObjectiveState::Abandoned
            } else if escalated_issue_numbers.contains(&n) {
                ObjectiveState::Escalated
            } else if active_issue_numbers.contains(&n) {
                ObjectiveState::Active
            } else if candidates.iter().any(|c| c.issue_ref == n && !c.dep_ready) {
                ObjectiveState::Blocked
            } else {
                ObjectiveState::Pending
            };
            (n, state)
        })
        .collect();

    let progress = objective_states
        .values()
        .filter(|s| **s == ObjectiveState::Achieved)
        .count() as u32;

    MissionState {
        progress,
        in_flight: in_flight_brief_ids,
        candidate_space: candidates,
        objective_states,
    }
}
