//! Mission — the Captain's standing engagement with one `target_repo`.
//! Per specs/concepts/mission.md.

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
