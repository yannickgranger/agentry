//! Integration tests for `MarkdownLessonsIndex`.
//!
//! Each test exercises a distinct branch of the substring-scan algorithm
//! (missing dir, empty dir, summary hit, evidence hit, body hit, parse skip,
//! sort order, short-token filter). Removing the algorithm body would cause
//! every match-and-sort test to fail.

use std::fs;
use std::path::Path;

use orchestrator_runtime::lessons_markdown::MarkdownLessonsIndex;
use orchestrator_types::LessonsIndex;
use tempfile::TempDir;

fn write_lesson(dir: &Path, filename: &str, frontmatter: &str, body: &str) {
    let path = dir.join(filename);
    let content = format!("---\n{frontmatter}---\n{body}");
    fs::write(&path, content).expect("write lesson markdown");
}

#[test]
fn relevant_for_returns_empty_when_dir_missing() {
    let idx = MarkdownLessonsIndex::new("/nonexistent/path/that/should/not/exist");
    let got = idx.relevant_for("anything goes here");
    assert!(
        got.is_empty(),
        "expected empty for missing dir, got {got:?}"
    );
}

#[test]
fn relevant_for_returns_empty_when_dir_has_no_md_files() {
    let dir = TempDir::new().expect("tempdir");
    let idx = MarkdownLessonsIndex::new(dir.path());
    let got = idx.relevant_for("anything goes here");
    assert!(got.is_empty(), "expected empty for empty dir, got {got:?}");
}

#[test]
fn relevant_for_matches_by_summary_substring() {
    let dir = TempDir::new().expect("tempdir");
    write_lesson(
        dir.path(),
        "lsn_a.md",
        r#"id: lsn_a
kind: repeated_failure
summary: "redis timeout during dispatch"
evidence:
  - brf_work_100
discovered_at: "2026-05-17T10:00:00Z"
"#,
        "",
    );

    let idx = MarkdownLessonsIndex::new(dir.path());
    let got = idx.relevant_for("investigate redis pressure");
    assert_eq!(got.len(), 1, "expected one summary match, got {got:?}");
    assert_eq!(got[0].id.0, "lsn_a");
}

#[test]
fn relevant_for_matches_by_evidence_brief_id() {
    let dir = TempDir::new().expect("tempdir");
    write_lesson(
        dir.path(),
        "lsn_b.md",
        r#"id: lsn_b
kind: doctrine_gap
summary: "diagnostic crew classification gap"
evidence:
  - brf_work_588
discovered_at: "2026-05-17T11:00:00Z"
"#,
        "",
    );

    let idx = MarkdownLessonsIndex::new(dir.path());
    let got = idx.relevant_for("reviewing failure of brf_work_588 today");
    assert_eq!(got.len(), 1, "expected one evidence match, got {got:?}");
    assert_eq!(got[0].id.0, "lsn_b");
}

#[test]
fn relevant_for_matches_by_body_text() {
    let dir = TempDir::new().expect("tempdir");
    write_lesson(
        dir.path(),
        "lsn_c.md",
        r#"id: lsn_c
kind: fence_gap
summary: "transient error swallowed by task loop"
evidence:
  - brf_work_200
discovered_at: "2026-05-17T12:00:00Z"
"#,
        "the root cause was projector_task exiting on transient errors\n",
    );

    let idx = MarkdownLessonsIndex::new(dir.path());
    let got = idx.relevant_for("projector failures");
    assert_eq!(got.len(), 1, "expected one body match, got {got:?}");
    assert_eq!(got[0].id.0, "lsn_c");
}

#[test]
fn relevant_for_skips_unparseable_files() {
    let dir = TempDir::new().expect("tempdir");
    let path = dir.path().join("not_a_lesson.md");
    fs::write(&path, "no frontmatter here, just prose about anything\n")
        .expect("write plain markdown");

    let idx = MarkdownLessonsIndex::new(dir.path());
    let got = idx.relevant_for("anything anywhere");
    assert!(
        got.is_empty(),
        "expected no matches when file unparseable, got {got:?}"
    );
}

#[test]
fn relevant_for_sorts_by_discovered_at_descending() {
    let dir = TempDir::new().expect("tempdir");
    write_lesson(
        dir.path(),
        "older.md",
        r#"id: lsn_older
kind: repeated_failure
summary: "redis pressure observed"
evidence:
  - brf_work_300
discovered_at: "2026-04-01T09:00:00Z"
"#,
        "",
    );
    write_lesson(
        dir.path(),
        "newer.md",
        r#"id: lsn_newer
kind: repeated_failure
summary: "redis backpressure recurs"
evidence:
  - brf_work_301
discovered_at: "2026-05-15T09:00:00Z"
"#,
        "",
    );

    let idx = MarkdownLessonsIndex::new(dir.path());
    let got = idx.relevant_for("investigate redis pressure");
    assert_eq!(got.len(), 2, "expected both lessons to match, got {got:?}");
    assert_eq!(got[0].id.0, "lsn_newer", "most recent must come first");
    assert_eq!(got[1].id.0, "lsn_older");
}

#[test]
fn relevant_for_ignores_short_tokens() {
    let dir = TempDir::new().expect("tempdir");
    write_lesson(
        dir.path(),
        "lsn_d.md",
        r#"id: lsn_d
kind: doctrine_gap
summary: "the redis backend"
evidence:
  - brf_work_400
discovered_at: "2026-05-17T13:00:00Z"
"#,
        "",
    );

    let idx = MarkdownLessonsIndex::new(dir.path());
    let got = idx.relevant_for("a the of");
    assert!(
        got.is_empty(),
        "expected empty result when all payload tokens are short, got {got:?}"
    );
}
