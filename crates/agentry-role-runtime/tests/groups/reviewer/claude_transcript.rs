//! Unit tests for `reconstruct_assistant_text_from_jsonl` using JSONL fixtures.

use agentry_role_runtime::claude::reconstruct_assistant_text_from_jsonl;

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!(
        "{}/tests/fixtures/claude_stream/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap_or_else(|e| panic!("failed to read fixture {name}: {e}"))
}

#[test]
fn reconstructs_result_line_when_present() {
    let s = fixture("happy.jsonl");
    assert_eq!(
        reconstruct_assistant_text_from_jsonl(&s),
        "final assistant text from happy path"
    );
}

#[test]
fn concats_assistant_text_chunks_as_fallback() {
    let s = fixture("assistant_only.jsonl");
    assert_eq!(reconstruct_assistant_text_from_jsonl(&s), "Hello, world!");
}

#[test]
fn skips_malformed_lines_silently() {
    let s = fixture("parse_err.jsonl");
    assert_eq!(reconstruct_assistant_text_from_jsonl(&s), "before after");
}

#[test]
fn returns_empty_for_empty_input() {
    let s = fixture("empty.jsonl");
    assert_eq!(reconstruct_assistant_text_from_jsonl(&s), "");
}
