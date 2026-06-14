//! Peer tests for `recon_warmstart::read_recon_decision` (#2065).
//!
//! The write boot reads the recon pass's ReconDecision back from the shared
//! scratch dir. The load-bearing property is DEGRADE-SAFE: a missing,
//! unreadable, or malformed artifact returns `None` so the write boot runs the
//! unchanged pre-#2065 prompt — never an error, never a half-formed decision.

use std::path::PathBuf;

use agentry_role_runtime::prompt::build_coder_prompt;
use agentry_role_runtime::recon_warmstart::read_recon_decision;

/// Write `decision.json` into a fresh tempdir and return the dir handle.
fn scratch_with_decision(contents: &str) -> tempfile::TempDir {
    let dir = tempfile::TempDir::new().expect("tempdir");
    std::fs::write(dir.path().join("decision.json"), contents).expect("write decision.json");
    dir
}

#[test]
fn reads_a_valid_decision_round_trip() {
    let dir = scratch_with_decision(
        r#"{"citations":[
            {"claim":"fn foo() -> Bar","file":"crates/x/src/y.rs","line_start":10,"line_end":20}
        ]}"#,
    );
    let decision = read_recon_decision(dir.path()).expect("valid decision parses to Some");
    assert_eq!(decision.citations.len(), 1);
    assert_eq!(decision.citations[0].claim, "fn foo() -> Bar");
    assert_eq!(
        decision.citations[0].file,
        PathBuf::from("crates/x/src/y.rs")
    );
    assert_eq!(decision.citations[0].line_start, 10);
    assert_eq!(decision.citations[0].line_end, 20);
}

#[test]
fn missing_file_is_none() {
    // Empty tempdir: no decision.json at all (a role with no recon pass).
    let dir = tempfile::TempDir::new().expect("tempdir");
    assert!(
        read_recon_decision(dir.path()).is_none(),
        "absent decision.json must read as None (degrade-safe)"
    );
}

#[test]
fn malformed_json_is_none() {
    let dir = scratch_with_decision("{ this is not valid json ");
    assert!(
        read_recon_decision(dir.path()).is_none(),
        "unparseable decision.json must read as None, never an error"
    );
}

#[test]
fn wrong_shape_json_is_none() {
    // Valid JSON, wrong schema (no `citations` key) — must not deserialize.
    let dir = scratch_with_decision(r#"{"focus":[{"path":"x","why":"y"}]}"#);
    assert!(
        read_recon_decision(dir.path()).is_none(),
        "JSON that is not a ReconDecision must read as None"
    );
}

#[test]
fn read_then_render_seeds_the_coder_prompt_end_to_end() {
    // The full warm-start pipeline minus the container: a recon pass wrote
    // decision.json; the write boot reads it (recon_warmstart) and seeds the
    // coder prompt (prompt) with the citations. Proves the read and the render
    // compose — the two halves the runner wires together at write-pass startup.
    let dir = scratch_with_decision(
        r#"{"citations":[
            {"claim":"pub fn dispatch(&self) -> Result<Outcome, Error>","file":"crates/orchestrator-runtime/src/executor/localpodman.rs","line_start":561,"line_end":700}
        ]}"#,
    );
    let recon = read_recon_decision(dir.path());
    assert!(recon.is_some(), "valid decision must read as Some");
    let prompt = build_coder_prompt(
        "develop",
        "auto/brf_2065",
        "",
        "title",
        "body",
        recon.as_ref(),
    );
    assert!(prompt.contains("Verified recon findings"));
    assert!(prompt.contains("- pub fn dispatch(&self) -> Result<Outcome, Error>  [crates/orchestrator-runtime/src/executor/localpodman.rs:561-700]"));
}

#[test]
fn empty_citations_is_some_empty() {
    // The READER does not enforce non-empty — that is the write-pass gate's job.
    // A zero-citation decision parses to Some(empty); build_coder_prompt then
    // renders nothing for it (the inert path).
    let dir = scratch_with_decision(r#"{"citations":[]}"#);
    let decision = read_recon_decision(dir.path()).expect("empty citations still parse");
    assert!(decision.citations.is_empty());
}
