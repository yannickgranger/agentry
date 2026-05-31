//! Structured payload emitted by the post-mortem-clusterer role.
//!
//! Spec: `specs/concepts/dreaming.md ## PostMortemPayload`
//! Producer: `crates/agentry-role-runtime/src/post_mortem_clusterer.rs`

use crate::brief::BriefId;
use crate::review::Severity;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Payload emitted by post-mortem-clusterer summarizing N consecutive brief
/// failures with similar root cause. Consumed by `Trigger::PostMortem` to
/// dispatch fence-proposer / lesson-writer crew. Distinct from
/// `RepeatedFailure` `LessonKind`: this is the input; `RepeatedFailure` is
/// one possible `Lesson` output.
///
/// Spec: `specs/concepts/dreaming.md ## PostMortemPayload`
/// Producer: `crates/agentry-role-runtime/src/post_mortem_clusterer.rs`
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PostMortemPayload {
    pub failed_brief_ids: Vec<BriefId>,
    pub root_cause_summary: String,
    pub affected_files: Vec<PathBuf>,
    pub severity: Severity,
}
