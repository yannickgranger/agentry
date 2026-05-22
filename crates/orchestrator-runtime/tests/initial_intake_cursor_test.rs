//! Unit coverage for the daemon's intake-cursor default rule
//! (`initial_intake_cursor`). The pure-fn test below is the required
//! coverage; it pins the first-boot default WITHOUT a live Redis.
//!
//! Why this matters (#712): the absent-key default MUST be "$" (only-new),
//! never "0-0". Defaulting to "0-0" would re-intake every historical brief
//! on first boot and storm the pipeline. A persisted cursor resumes the
//! intake loop after the last consumed brief, closing the restart/boot-window
//! gap.

use orchestrator_runtime::daemon::initial_intake_cursor;

#[test]
fn absent_cursor_defaults_to_dollar_only_new() {
    // First-ever boot (key absent) -> "$" (only-new), NEVER "0-0".
    assert_eq!(initial_intake_cursor(None), "$");
}

#[test]
fn persisted_cursor_resumes_after_last_consumed_brief() {
    // A persisted cursor resumes the intake loop from where it left off.
    assert_eq!(initial_intake_cursor(Some("1700-0".to_string())), "1700-0");
}
