//! Lessons — patterns extracted across multiple briefs.
//!
//! Where `Verdict` is one brief's terminal record and `ReviewFinding` is one
//! actionable issue within a role run, a `Lesson` is a recurring root-cause
//! pattern observed across N briefs and classified by a closed kind. The
//! `dreaming` bounded context produces lessons; the operational captain
//! consumes them at brief authoring time via the `LessonsIndex`.
//!
//! See `specs/concepts/lessons.md`.

use async_trait::async_trait;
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

/// Tokenize a candidate brief `payload` for lesson relevance matching:
/// whitespace-split, lowercased, kept only when longer than three characters
/// (drops common short words like `the`, `and`, `for`), and dropping
/// all-punctuation tokens. The single tokenizer every `LessonStore` /
/// `LessonsIndex` backend shares — extracting it here keeps the markdown scan
/// and the redis scan from drifting into two algorithms.
#[must_use]
pub fn lessons_tokenize(payload: &str) -> Vec<String> {
    payload
        .split_whitespace()
        .map(str::to_lowercase)
        .filter(|t| t.chars().count() > 3)
        .filter(|t| !t.chars().all(|c| c.is_ascii_punctuation()))
        .collect()
}

/// True iff any token in `tokens` appears as a substring of the lesson's
/// lowercased `summary`, any `evidence` `BriefId`, or `proposed_fence`. The
/// one match predicate shared across `LessonStore` / `LessonsIndex` backends
/// so the markdown corpus scan and the redis scan agree on relevance. A
/// backend whose storage carries additional matchable text (e.g. the
/// markdown body prose, which the typed `Lesson` does not hold) ORs that
/// extra check on top of this predicate — it does not reimplement it.
#[must_use]
pub fn lesson_matches(lesson: &Lesson, tokens: &[String]) -> bool {
    let summary = lesson.summary.to_lowercase();
    let fence = lesson.proposed_fence.as_deref().map(str::to_lowercase);
    let evidence: Vec<String> = lesson.evidence.iter().map(|b| b.0.to_lowercase()).collect();

    tokens.iter().any(|tok| {
        summary.contains(tok)
            || fence.as_deref().is_some_and(|s| s.contains(tok))
            || evidence.iter().any(|e| e.contains(tok))
    })
}

/// The write+query persistence port for lessons — sibling to the read-only
/// [`LessonsIndex`]. Abstracts WHERE and HOW lessons are stored (markdown
/// corpus, redis, meilisearch) so producers (the dreaming post-mortem) and
/// consumers (captain ground) share one corpus behind a single port instead
/// of each reaching for a concrete backend. Async because the durable adapter
/// (the redis-backed `RedisLessonStore` in `orchestrator-infra`) is async;
/// dyn-compatible via `#[async_trait]`, matching the workspace's port
/// convention (`EventSource`, `StateProjector`, `BriefInventory`).
///
/// [`LessonsIndex`] is the legacy read-only port a later slice folds into
/// this one. See `specs/concepts/lessons.md ## LessonStore`.
#[async_trait]
pub trait LessonStore: Send + Sync {
    /// Durably store one lesson. Idempotent on `lesson.id`: persisting the
    /// same id twice overwrites the stored record and does not duplicate it
    /// in the membership index.
    async fn persist(&mut self, lesson: &Lesson) -> Result<(), String>;

    /// The same query contract as [`LessonsIndex::relevant_for`] but fallible
    /// and async: return lessons whose `summary`, any `evidence` `BriefId`, or
    /// `proposed_fence` matches keywords in `payload` (per [`lessons_tokenize`]
    /// + [`lesson_matches`]), sorted by `discovered_at` descending.
    async fn relevant_for(&self, payload: &str) -> Result<Vec<Lesson>, String>;
}
