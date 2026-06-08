use crate::lesson_status::LessonStatus;
use crate::lessons::LessonId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LessonCouncil {
    pub council_id: String,
    pub lenses: Vec<String>,
    pub lesson_id: LessonId,
    /// The council's terminal outcome, expressed in the canonical
    /// `LessonStatus` vocabulary (`Accepted` / `Rejected { rationale }`).
    /// The dreaming context defines no parallel verdict enum — see
    /// `specs/concepts/lessons.md ## LessonStatus`.
    pub verdict: Option<LessonStatus>,
}
