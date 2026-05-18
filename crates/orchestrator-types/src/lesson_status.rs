//! Lesson promotion status — the closed set of states a Lesson can be in
//! during the dreaming arc's curation cycle. Slice A of #601 delivers
//! the type + Provisional/Accepted transitions inline. Slice B replaces
//! the dummy promotion with a real TeamCreate-driven LessonCouncil.
//!
//! See specs/concepts/lessons.md ## LessonStatus.

use serde::{Deserialize, Serialize};

/// Closed set of promotion states for a `Lesson`. Captain ground renders
/// status-aware tags in the `## Prior lessons` section so a planning-time
/// reader can weigh evidence appropriately.
///
/// Closed and additive-only — new variants land in their own brief.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LessonStatus {
    /// Diagnostic crew wrote the Lesson but the council has not yet ruled.
    /// Default state for newly-emitted Lessons.
    #[default]
    Provisional,
    /// Council ruled unanimously Accept; the Lesson is fleet-truth.
    Accepted,
    /// Council ruled Reject; the rationale carries the dissenting lens's
    /// reason. Lessons are not deleted — rejection is part of the audit
    /// trail.
    Rejected { rationale: String },
}
