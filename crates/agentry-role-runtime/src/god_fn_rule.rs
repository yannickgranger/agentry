use orchestrator_types::ReviewFinding;
use std::path::Path;

pub const MAX_LOC: u32 = 100;
pub const MAX_CYCLOMATIC: u32 = 15;
pub const MAX_PARAMS: u32 = 5;

/// STUB — real impl in Slice B #954
pub fn check_god_fn(_workspace_root: &Path) -> Vec<ReviewFinding> {
    Vec::new()
}
