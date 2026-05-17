//! Integration tests for the `## Prior lessons` section appended by
//! `captain ground`. Exercises the helper that drives the section: a
//! temp workspace, optionally containing a `lessons/` dir with valid
//! lesson markdown, is rendered and the resulting sheet inspected for
//! the heading + either lesson lines or the italic empty-case message.

use std::fs;

use orchestrator_runtime::captain_ground::render_grounding_with_prior_lessons;
use tempfile::TempDir;

const PRIOR_HEADING: &str = "## Prior lessons";
const NO_MATCH_LINE: &str = "*No prior lessons matched this directive.*";

#[test]
fn renders_prior_lessons_section_when_lessons_match() {
    let ws = TempDir::new().expect("tempdir for workspace");
    let lessons_dir = ws.path().join("lessons");
    fs::create_dir_all(&lessons_dir).expect("mkdir lessons/");
    let lesson_md = "---\n\
id: lsn_test\n\
kind: repeated_failure\n\
summary: \"redis timeout during dispatch\"\n\
evidence:\n\
  - brf_work_100\n\
discovered_at: \"2026-05-17T10:00:00Z\"\n\
---\n";
    fs::write(lessons_dir.join("lsn_test.md"), lesson_md).expect("write lesson md");

    let sheet =
        render_grounding_with_prior_lessons("investigate redis pressure", &[], &[], ws.path());

    assert!(
        sheet.contains(PRIOR_HEADING),
        "expected `{PRIOR_HEADING}` heading in sheet:\n{sheet}"
    );
    assert!(
        sheet.contains("redis timeout"),
        "expected summary substring `redis timeout` in sheet:\n{sheet}"
    );
    assert!(
        sheet.contains("lsn_test"),
        "expected lesson id `lsn_test` in sheet:\n{sheet}"
    );
    assert!(
        !sheet.contains(NO_MATCH_LINE),
        "italic no-match line must not render when a lesson matched:\n{sheet}"
    );
}

#[test]
fn renders_no_prior_lessons_message_when_index_empty() {
    let ws = TempDir::new().expect("tempdir for workspace");
    fs::create_dir_all(ws.path().join("lessons")).expect("mkdir empty lessons/");

    let sheet = render_grounding_with_prior_lessons("any directive here", &[], &[], ws.path());

    assert!(
        sheet.contains(PRIOR_HEADING),
        "expected `{PRIOR_HEADING}` heading even when index empty:\n{sheet}"
    );
    assert!(
        sheet.contains(NO_MATCH_LINE),
        "expected italic no-match line when no lessons matched:\n{sheet}"
    );
}

#[test]
fn renders_no_section_when_workspace_root_missing() {
    let ws = TempDir::new().expect("tempdir for workspace");
    // workspace exists but has no `lessons/` subdir at all.

    let sheet = render_grounding_with_prior_lessons("any directive here", &[], &[], ws.path());

    assert!(
        sheet.contains(PRIOR_HEADING),
        "expected `{PRIOR_HEADING}` heading even when lessons dir missing:\n{sheet}"
    );
    assert!(
        sheet.contains(NO_MATCH_LINE),
        "expected italic no-match line when lessons dir missing:\n{sheet}"
    );
}
