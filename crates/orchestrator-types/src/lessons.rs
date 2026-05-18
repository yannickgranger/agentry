//! Lessons — patterns extracted across multiple briefs.
//!
//! Where `Verdict` is one brief's terminal record and `ReviewFinding` is one
//! actionable issue within a role run, a `Lesson` is a recurring root-cause
//! pattern observed across N briefs and classified by a closed kind. The
//! `dreaming` bounded context produces lessons; the operational captain
//! consumes them at brief authoring time via the `LessonsIndex`.
//!
//! See `specs/concepts/lessons.md`.

use serde::{Deserialize, Serialize};

use crate::lesson_status::LessonStatus;
use crate::{BriefId, Ts};

/// Opaque identifier for a single lesson, prefixed `lsn_…` so it is
/// distinguishable from `brf_…`, `agt_…`, `prm_…`. Newtype around `String`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LessonId(pub String);

/// The closed set of recurring failure pattern classes the diagnostic crew
/// emits. Closed and additive-only — new variants land in their own brief
/// with a fence update.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LessonKind {
    /// Same root cause observed in N≥k briefs (default k=3, configurable per
    /// crew member).
    RepeatedFailure,
    /// A brief failed because no `specs/concepts/` section covered the case.
    DoctrineGap,
    /// A brief introduced a structurally preventable defect that no cfdb
    /// ban / lint / validator catches.
    FenceGap,
    /// Two bounded contexts redefined the same concept.
    SplitBrain,
    /// Code diverged from `specs/concepts/` H1 prose without a corresponding
    /// spec update.
    DriftFromSpec,
    /// Latent debt hotspot identified by audit but not yet remediated.
    BoyScoutDebt,
}

/// One classified pattern. Storage v1 is one markdown file per lesson under
/// `lessons/` in the agentry repo; migrates to a redis-queryable index when
/// planning-time read latency justifies it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lesson {
    pub id: LessonId,
    pub kind: LessonKind,
    /// One-line human-readable headline. MUST fit on a single grounding-sheet
    /// line (≤120 chars enforced at construction).
    pub summary: String,
    /// Promotion state in the dreaming arc's curation cycle. See
    /// [`LessonStatus`]. `#[serde(default)]` keeps pre-Slice-A markdown
    /// lessons (without a `status` field) deserializing cleanly as
    /// `Provisional`.
    #[serde(default)]
    pub status: LessonStatus,
    /// Briefs the diagnostic crew folded to derive the pattern. Empty list
    /// is rejected at construction; a lesson without evidence is opinion,
    /// not learning.
    pub evidence: Vec<BriefId>,
    /// Structural remediation the diagnostic crew prescribes (cypher rule
    /// path, lint rule name, validator name, or spec section to add). Absent
    /// when the pattern is identified but the fence is not yet designed.
    #[serde(default)]
    pub proposed_fence: Option<String>,
    pub discovered_at: Ts,
    /// Points at a more specific lesson that subsumes this one. Lessons are
    /// not deleted; they are superseded so the grounding sheet can still
    /// resolve historical references in older briefs.
    #[serde(default)]
    pub superseded_by: Option<LessonId>,
}

/// The queryable surface the captain consults during brief authoring.
/// Implementations in v1 substring-scan the markdown corpus; the contract is
/// the signature, not the algorithm.
///
/// Consumed by `captain ground` to fold relevant lessons into the grounding
/// sheet under a `## Prior lessons` heading.
pub trait LessonsIndex {
    /// Returns lessons whose `summary`, `evidence`, or `proposed_fence`
    /// matches keywords / anchors in the candidate brief payload.
    fn relevant_for(&self, payload: &str) -> Vec<Lesson>;
}
