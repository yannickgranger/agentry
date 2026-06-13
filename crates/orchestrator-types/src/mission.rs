//! Mission — the Captain's standing engagement with one `target_repo`.
//! Per specs/concepts/mission.md.

use std::collections::HashMap;

use crate::brief::BriefId;
use crate::target_repo::TargetRepo;
use crate::Ts;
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

/// The closed valuation-tier enum — consumed by an exhaustive match at SELECT
/// so a future tier compile-breaks the chooser. Per
/// `specs/concepts/mission.md ## MissionTier`.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MissionTier {
    /// Tier 0: Fleet-regression interval breach. Reserved-empty in v0 — no
    /// population path until the substrate lands (gated B6).
    Containment,
    /// Tier 1: Operator/roadmap priority. Deterministic SELECT key
    /// `(objective_priority, dep_ready, unblock_count)`.
    OffensiveObjective,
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
    /// Count of currently-open forge issues that name this issue in their
    /// `blocked by` — how many resolving it unblocks (pre-computed by caller).
    /// Third component of the Tier-1 SELECT key.
    pub unblock_count: u32,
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

/// One child intake rejection recorded against the objective the child was
/// advancing. Written best-effort by the intake reject path when the rejected
/// brief carries an `issue_number` provenance join key. Records for an
/// objective accumulate consecutively; an accepted child dispatch for the same
/// objective resets the run (deletion of the list key). The
/// consecutive-identical count derived from the run is the stall signal ORIENT
/// consumes (slice b). Per `specs/concepts/mission.md ## ObjectiveRejectionRecord`
/// and `INV-mission-rejection-feedback`.
///
/// Distinct from the per-brief terminal `:state` record (`Failed {
/// IntakeRejected }`) — that is brief-keyed and answers "what happened to this
/// brief"; this record is objective-keyed and answers "is this GOAL stalled
/// across many child briefs". Distinct from `BriefOutcome` (gated B6) — an
/// outcome rules on work that ran; an intake rejection means no work started.
///
/// Maps to `pub struct ObjectiveRejectionRecord`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObjectiveRejectionRecord {
    /// The rejected brief's id.
    pub brief_id: BriefId,
    /// The intake reject reason kind (e.g. `AnchorUnresolved`, `OwnerNotAllowed`).
    pub reason_kind: String,
    /// When the rejection was recorded.
    pub rejected_at: Ts,
}

/// Redis list key for the objective rejection run records.
///
/// Each element is a JSON-serialized [`ObjectiveRejectionRecord`].
/// RPUSH appends on rejection; DEL resets on acceptance.
///
/// `agentry:mission:{slug}:objective:{issue_number}:rejections`
///
/// `pub fn` — no graph-specs entry (only `pub struct/enum/trait/type` are
/// gated, per `specs/dialect.md`). Shared between the write-side
/// (`orchestrator-runtime` intake reject/accept paths) and the read-side
/// (`agentry-role-runtime` ORIENT gather, slice b) so the key is canonical
/// in this types crate rather than duplicated at each call site.
#[must_use]
pub fn objective_rejections_key(slug: &str, issue_number: u64) -> String {
    format!("agentry:mission:{slug}:objective:{issue_number}:rejections")
}

/// Pure deterministic SELECT chooser — ranks the tiered `candidate_space` from
/// `MissionState` and returns the chosen `OffensiveCandidate` with a recorded
/// rationale. Non-`async`, no I/O, no `ConnectionManager`, no `LessonStore`.
///
/// The exhaustive `match` over `MissionTier` is the compiler fence: a future
/// tier variant added to the enum compile-breaks this chooser. Tier 0
/// (`Containment`) is reserved-empty in v0; only Tier-1 candidates are ranked.
///
/// Tier-1 sort key (lexicographic, ascending): `(objective_priority,
/// !dep_ready, u32::MAX - unblock_count)` — lower priority wins, dep_ready=true
/// beats dep_ready=false, higher unblock_count wins. `objective_priority` is
/// joined from `MissionIntent.objectives` by `issue_ref == issue_number`;
/// unmatched candidates rank last (priority = `u8::MAX`).
///
/// Per `specs/concepts/mission.md ## MissionTier` and
/// `INV-mission-valuation-reaches-select`.
pub fn select(
    intent: &MissionIntent,
    state: &MissionState,
) -> Option<(OffensiveCandidate, String)> {
    let tiers = [MissionTier::Containment, MissionTier::OffensiveObjective];
    for tier in &tiers {
        let outcome: Option<(OffensiveCandidate, String)> = match tier {
            MissionTier::Containment => None,
            MissionTier::OffensiveObjective => {
                select_tier1(intent, &state.candidate_space).map(|c| {
                    let priority = intent
                        .objectives
                        .iter()
                        .find(|o| o.issue_number == c.issue_ref)
                        .map_or(u8::MAX, |o| o.priority);
                    let rationale = format!(
                        "Tier-1 OffensiveObjective: issue #{} selected \
                         (priority={}, dep_ready={}, unblock_count={})",
                        c.issue_ref, priority, c.dep_ready, c.unblock_count,
                    );
                    (c, rationale)
                })
            }
        };
        if outcome.is_some() {
            return outcome;
        }
    }
    None
}

/// Rank Tier-1 offensive candidates by the deterministic key
/// `(objective_priority, !dep_ready, u32::MAX - unblock_count)`.
fn select_tier1(
    intent: &MissionIntent,
    candidates: &[OffensiveCandidate],
) -> Option<OffensiveCandidate> {
    candidates
        .iter()
        .min_by_key(|c| {
            let priority = intent
                .objectives
                .iter()
                .find(|o| o.issue_number == c.issue_ref)
                .map_or(u8::MAX, |o| o.priority);
            (priority, !c.dep_ready, u32::MAX - c.unblock_count)
        })
        .cloned()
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
