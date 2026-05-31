use crate::lessons::LessonId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LessonCouncil {
    pub council_id: String,
    pub lenses: Vec<String>,
    pub lesson_id: LessonId,
    pub verdict: Option<CouncilVerdict>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum CouncilVerdict {
    Promoted,
    Suppressed { reason: String },
    Stale,
}
