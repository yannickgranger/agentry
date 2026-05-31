use orchestrator_runtime::brief_sequencer::{default_work_root_inner, initial_intake_cursor};

#[test]
fn relocated_helpers_resolve_via_brief_sequencer() {
    assert_eq!(initial_intake_cursor(None), "$");
    assert_eq!(initial_intake_cursor(Some("1700-0".to_string())), "1700-0");
    assert_eq!(
        default_work_root_inner(Some("/x".to_string()), None),
        std::path::PathBuf::from("/x")
    );
    assert_eq!(
        default_work_root_inner(None, None),
        std::path::PathBuf::from("/tmp/agentry-work")
    );
}
