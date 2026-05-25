//! Lessons — patterns extracted across multiple briefs.
//!
//! Where `Verdict` is one brief's terminal record and `ReviewFinding` is one
//! actionable issue within a role run, a `Lesson` is a recurring root-cause
//! pattern observed across N briefs and classified by a closed kind. The
//! `dreaming` bounded context produces lessons; the operational captain
//! consumes them at brief authoring time via the `LessonStore`.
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
    /// Fence-emission attenuation at the structural layer — a fence rule
    /// emitted at Severity Warn instead of Severity Blocker, a baseline /
    /// allowlist / ceiling file (populated or empty), or deferral language in
    /// code comments or PR bodies such as 'ratchet later', 'Slice N tightens',
    /// or 'demoted until'. Lesson body cites the attenuated fence and the
    /// doctrinal-correct alternative (Blocker from day 1 plus same-PR cleanup,
    /// or sequenced cleanup briefs first).
    CrystallizingDrift,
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
    /// Briefs the diagnostic crew folded to derive the pattern. Brief-origin
    /// producers (post_mortem_clusterer and any future brief-folding crew)
    /// reject empty evidence at the producer's constructor — a brief-folding
    /// lesson without a triggering brief is opinion, not learning.
    /// Sweep-origin producers (crystallizing-drift-hunter, split-brain-hunter,
    /// graph-specs-checker, cfdb-sweeper, clean-arch-auditor) permit empty
    /// evidence because the pattern derives from workspace state; the summary
    /// and proposed_fence fields carry the evidentiary load. The struct itself
    /// imposes no construction-time evidence check — the invariant is
    /// per-producer. See specs/concepts/lessons.md ## Lesson.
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

/// Tokenize a candidate brief `payload` for lesson relevance matching:
/// whitespace-split, lowercased, kept only when longer than three characters
/// (drops common short words like `the`, `and`, `for`), and dropping
/// all-punctuation tokens. The single tokenizer every `LessonStore` backend
/// shares — extracting it here keeps the redis scan and any future backend
/// from drifting into two algorithms.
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
/// one match predicate shared across `LessonStore` backends so every backend
/// agrees on relevance. A backend whose storage carries additional matchable
/// text the typed `Lesson` does not hold ORs that extra check on top of this
/// predicate — it does not reimplement it.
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

/// The write+query persistence port for lessons — the sole lessons port.
/// Abstracts WHERE and HOW lessons are stored (redis, meilisearch) so
/// producers (the dreaming post-mortem) and consumers (captain ground) share
/// one corpus behind a single port instead of each reaching for a concrete
/// backend. Async because the durable adapter (the redis-backed
/// `RedisLessonStore` in `orchestrator-infra`) is async; dyn-compatible via
/// `#[async_trait]`, matching the workspace's port convention (`EventSource`,
/// `StateProjector`, `BriefInventory`).
///
/// It is the sole read+query port for lessons. See
/// `specs/concepts/lessons.md ## LessonStore`.
#[async_trait]
pub trait LessonStore: Send + Sync {
    /// Durably store one lesson. Idempotent on `lesson.id`: persisting the
    /// same id twice overwrites the stored record and does not duplicate it
    /// in the membership index.
    async fn persist(&mut self, lesson: &Lesson) -> Result<(), String>;

    /// The lesson read contract, fallible and async: return lessons whose
    /// `summary`, any `evidence` `BriefId`, or `proposed_fence` matches
    /// keywords in `payload` (per [`lessons_tokenize`] + [`lesson_matches`]),
    /// sorted by `discovered_at` descending.
    async fn relevant_for(&self, payload: &str) -> Result<Vec<Lesson>, String>;
}

/// Marker type anchoring the `specs/concepts/lessons.md ## LessonsFileSchema`
/// contract — the human-canonical `.agentry/lessons.md` append-only markdown
/// file schema. Filled with parse logic in M4 #922 (LessonsIndexer).
///
/// See `specs/concepts/lessons.md ## LessonsFileSchema`.
pub struct LessonsFileSchema;
