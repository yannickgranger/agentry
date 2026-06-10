//! Unit tests for the write-pass recon gate (EPIC #1499 slice #1502 + #1737).
//!
//! `recon_decision_gate(scratch_path, blocker_finding_count)` is the testable
//! core of the gate the executor runs between the recon pass and the write
//! pass. On first attempts (`blocker_finding_count == 0`) the gate checks only
//! `decision.json`; on rework attempts (`blocker_finding_count > 0`) it
//! additionally requires a valid `rework_decision.json` that covers every prior
//! finding. Tests use a tempdir scratch dir — pure file I/O, no Redis, no
//! podman.

use std::fs;

use orchestrator_runtime::executor::localpodman::recon_decision_gate;
use tempfile::tempdir;

// ---------------------------------------------------------------------------
// First-attempt gate (blocker_finding_count == 0) — behaviour unchanged
// ---------------------------------------------------------------------------

#[test]
fn gate_blocks_when_decision_absent() {
    let scratch = tempdir().expect("tempdir");
    // No decision.json written.
    let result = recon_decision_gate(scratch.path(), 0);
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
    let result = recon_decision_gate(scratch.path(), 0);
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
    let result = recon_decision_gate(scratch.path(), 0);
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
    let result = recon_decision_gate(scratch.path(), 0);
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
    let result = recon_decision_gate(scratch.path(), 0);
    assert_eq!(
        result,
        Ok(()),
        "a decision with at least one citation must unlock the write pass on first attempt"
    );
}

// ---------------------------------------------------------------------------
// Rework gate (blocker_finding_count > 0) — ReworkDecision additionally required
// ---------------------------------------------------------------------------

/// A valid ReconDecision written to `scratch/decision.json` for rework tests.
fn write_valid_recon_decision(scratch: &tempfile::TempDir) {
    let decision = r#"{"citations":[{"claim":"test","file":"src/lib.rs","line_start":1,"line_end":1}]}"#;
    fs::write(scratch.path().join("decision.json"), decision).expect("write recon decision");
}

#[test]
fn rework_gate_blocks_when_rework_decision_missing() {
    let scratch = tempdir().expect("tempdir");
    write_valid_recon_decision(&scratch);
    // No rework_decision.json — the runner's rotation deleted the prior one
    // and Claude failed to write a fresh one.
    let result = recon_decision_gate(scratch.path(), 1);
    assert_eq!(
        result,
        Err("rework recon pass emitted no ReworkDecision".to_string()),
        "a missing rework_decision.json must block the write pass on a rework attempt"
    );
}

#[test]
fn rework_gate_blocks_when_rework_decision_incomplete() {
    let scratch = tempdir().expect("tempdir");
    write_valid_recon_decision(&scratch);
    // Only one entry but two findings required.
    let rework = r#"{
        "entries": [
            {"type":"root_cause","finding_ordinal":0,"cause":"x","file":"src/lib.rs","line_start":1,"line_end":2,"divergence":"changed approach"}
        ]
    }"#;
    fs::write(
        scratch.path().join("rework_decision.json"),
        rework,
    )
    .expect("write partial rework decision");
    let result = recon_decision_gate(scratch.path(), 2);
    assert!(
        matches!(result, Err(ref r) if r.contains("addresses 1 findings but 2 prior blockers require coverage")),
        "fewer entries than required findings must block the write pass; got {result:?}"
    );
}

#[test]
fn rework_gate_blocks_when_ordinal_out_of_range() {
    let scratch = tempdir().expect("tempdir");
    write_valid_recon_decision(&scratch);
    // Entry refers to ordinal 99 but only 1 finding exists.
    let rework = r#"{
        "entries": [
            {"type":"conflict","finding_ordinal":99,"reason":"r","cited_boundary":"b","cited_spec_clause":"s"}
        ]
    }"#;
    fs::write(scratch.path().join("rework_decision.json"), rework)
        .expect("write out-of-range ordinal");
    let result = recon_decision_gate(scratch.path(), 1);
    assert!(
        matches!(result, Err(ref r) if r.contains("out of range")),
        "an out-of-range finding_ordinal must block the write pass; got {result:?}"
    );
}

#[test]
fn rework_gate_unlocks_when_all_findings_addressed() {
    let scratch = tempdir().expect("tempdir");
    write_valid_recon_decision(&scratch);
    // Two findings, two entries with ordinals 0 and 1.
    let rework = r#"{
        "entries": [
            {"type":"root_cause","finding_ordinal":0,"cause":"fixed","file":"src/lib.rs","line_start":1,"line_end":3,"divergence":"new approach"},
            {"type":"conflict","finding_ordinal":1,"reason":"out of scope","cited_boundary":"verb set","cited_spec_clause":"specs/concepts/foo.md ## Bar"}
        ]
    }"#;
    fs::write(scratch.path().join("rework_decision.json"), rework)
        .expect("write complete rework decision");
    let result = recon_decision_gate(scratch.path(), 2);
    assert_eq!(
        result,
        Ok(()),
        "a complete ReworkDecision covering all findings must unlock the write pass"
    );
}

#[test]
fn staleness_invariant_prior_artifact_alone_does_not_unlock() {
    // Scenario: the runner DID NOT rotate the prior-round artifact (bug or
    // test setup). The scratch contains a valid-looking rework_decision.json
    // from a prior round, but the runner failed to write a fresh one this
    // round. The gate should block when the runner's rotation makes the file
    // absent — this test verifies the gate-blocks-when-missing path, which
    // is the gate-side half of the staleness guarantee. The runner-side half
    // (deletion) is tested separately in agentry-role-runtime.
    //
    // Here we simulate: blocker count = 1, but rework_decision.json absent
    // (as it would be after the runner's rotation + Claude not writing).
    let scratch = tempdir().expect("tempdir");
    write_valid_recon_decision(&scratch);
    // rework_decision.json deliberately NOT written (rotation deleted it).
    let result = recon_decision_gate(scratch.path(), 1);
    assert!(
        matches!(result, Err(ref r) if r.contains("rework recon pass emitted no ReworkDecision")),
        "absent rework_decision.json (post-rotation, no new write) must block; got {result:?}"
    );
}
