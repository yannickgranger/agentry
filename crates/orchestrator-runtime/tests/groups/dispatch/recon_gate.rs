//! Unit tests for the write-pass recon gate (EPIC #1499 slice #1502).
//!
//! `recon_decision_gate(scratch_path)` is the testable core of the gate the
//! executor runs between the recon pass and the write pass: the recon decision
//! artifact at `<scratch_path>/decision.json` must EXIST, PARSE as a
//! `ReconDecision`, and carry at least one citation, else the write pass is
//! blocked (`Err(reason)`). These tests pin the four block / unlock states
//! against a tempdir scratch dir — pure file I/O, no Redis, no podman.

use std::fs;

use orchestrator_runtime::executor::localpodman::recon_decision_gate;
use tempfile::tempdir;

#[test]
fn gate_blocks_when_decision_absent() {
    let scratch = tempdir().expect("tempdir");
    // No decision.json written.
    let result = recon_decision_gate(scratch.path());
    assert_eq!(
        result,
        Err("recon pass emitted no decision".to_string()),
        "an absent decision.json must block the write pass"
    );
}

#[test]
fn gate_blocks_when_decision_unparseable() {
    let scratch = tempdir().expect("tempdir");
    fs::write(scratch.path().join("decision.json"), "{ not valid json")
        .expect("write malformed decision");
    let result = recon_decision_gate(scratch.path());
    assert!(
        matches!(result, Err(ref r) if r.starts_with("recon decision malformed:")),
        "an unparseable decision.json must block the write pass with a 'malformed' reason; \
         got {result:?}"
    );
}

#[test]
fn gate_blocks_when_decision_empty_file() {
    let scratch = tempdir().expect("tempdir");
    fs::write(scratch.path().join("decision.json"), "").expect("write empty decision");
    let result = recon_decision_gate(scratch.path());
    assert!(
        matches!(result, Err(ref r) if r.starts_with("recon decision malformed:")),
        "an empty decision.json fails to parse as a ReconDecision and must block; got {result:?}"
    );
}

#[test]
fn gate_blocks_when_citations_empty() {
    let scratch = tempdir().expect("tempdir");
    fs::write(scratch.path().join("decision.json"), r#"{"citations":[]}"#)
        .expect("write empty-citations decision");
    let result = recon_decision_gate(scratch.path());
    assert_eq!(
        result,
        Err("recon decision has no citations — recon incomplete".to_string()),
        "a parseable decision with zero citations must block the write pass"
    );
}

#[test]
fn gate_unlocks_when_one_valid_citation_present() {
    let scratch = tempdir().expect("tempdir");
    let decision = r#"{
        "citations": [
            {
                "claim": "Spawner::run_agent(ctx, conn) -> Result<AgentOutcome>",
                "file": "crates/orchestrator-runtime/src/spawner.rs",
                "line_start": 116,
                "line_end": 120
            }
        ]
    }"#;
    fs::write(scratch.path().join("decision.json"), decision).expect("write valid decision");
    let result = recon_decision_gate(scratch.path());
    assert_eq!(
        result,
        Ok(()),
        "a decision with at least one citation must unlock the write pass"
    );
}
