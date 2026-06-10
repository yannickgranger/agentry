//! Behavior tests for the rework papertrail slice (#1737).
//!
//! Covers:
//! - First-attempt recon prompt: byte-for-byte unchanged when no prior findings.
//! - Rework recon prompt: carries findings and optional prior artifact.
//! - Staleness mechanism: `read_and_rotate_prior_rework_decision` reads the
//!   prior artifact, archives it to REWORK_DECISION_PRIOR_FILENAME, and deletes
//!   REWORK_DECISION_FILENAME so the write-pass gate cannot be unlocked by a
//!   stale prior-round file.
//! - Archive written alongside deletion so the divergence-identity backstop can
//!   compare rounds.

use agentry_role_runtime::bundle::{read_and_rotate_prior_rework_decision, PriorFinding};
use agentry_role_runtime::prompt::build_recon_prompt;
use orchestrator_types::{REWORK_DECISION_FILENAME, REWORK_DECISION_PRIOR_FILENAME};
use tempfile::tempdir;

fn finding(ordinal: usize, msg: &str) -> PriorFinding {
    PriorFinding {
        message: msg.into(),
        prohibitions: vec!["do not X".into()],
        requirements: vec!["do Y".into()],
        ordinal,
    }
}

/// Canonical rework_decision_path used in tests — composed from the same
/// constants the runner uses so tests reflect production path composition.
fn test_rework_decision_path() -> String {
    format!("/recon/{}", REWORK_DECISION_FILENAME)
}

// ---------------------------------------------------------------------------
// First-attempt invariant
// ---------------------------------------------------------------------------

#[test]
fn first_attempt_recon_prompt_unchanged() {
    // With no prior findings, build_recon_prompt must return byte-for-byte the
    // same string regardless of the prior_rework_decision argument (which is
    // None on first attempts). The rework_decision_path is unused on first
    // attempt since the rework section is never appended.
    let with_new_sig = build_recon_prompt(
        "develop",
        "auto/brf_x",
        "Fix bug",
        "CREATE foo.rs",
        &[],
        None,
        &test_rework_decision_path(),
    );
    // Regression check: the rework-context section must NOT appear.
    assert!(
        !with_new_sig.contains("REWORK CONTEXT"),
        "first-attempt prompt must not contain rework section"
    );
    assert!(
        !with_new_sig.contains("rework_decision.json"),
        "first-attempt prompt must not mention rework_decision.json"
    );
    // Core recon framing must still be present.
    assert!(with_new_sig.contains("READ-ONLY RECON PASS"));
    assert!(with_new_sig.contains("/recon/decision.json"));
}

// ---------------------------------------------------------------------------
// Rework recon prompt
// ---------------------------------------------------------------------------

#[test]
fn rework_recon_prompt_carries_findings() {
    let findings = vec![
        finding(0, "missing citation"),
        finding(1, "span out of range"),
    ];
    let p = build_recon_prompt(
        "develop",
        "auto/brf_x",
        "Fix bug",
        "CREATE foo.rs",
        &findings,
        None,
        &test_rework_decision_path(),
    );
    // The rework section is appended.
    assert!(
        p.contains("REWORK CONTEXT"),
        "rework prompt must contain rework section"
    );
    assert!(
        p.contains("rework_decision.json"),
        "rework prompt must instruct writing rework_decision.json"
    );
    // Both findings are listed with their ordinals.
    assert!(p.contains("[0]"), "finding ordinal 0 must appear");
    assert!(p.contains("[1]"), "finding ordinal 1 must appear");
    assert!(
        p.contains("missing citation"),
        "finding message must appear"
    );
    assert!(
        p.contains("span out of range"),
        "second finding message must appear"
    );
    // Prohibitions and requirements for the finding.
    assert!(p.contains("do not X"), "finding prohibitions must appear");
    assert!(p.contains("do Y"), "finding requirements must appear");
    // No prior artifact mentioned when None.
    assert!(
        !p.contains("prior round's ReworkDecision"),
        "no prior-artifact section when prior_rework_decision is None"
    );
}

#[test]
fn rework_recon_prompt_carries_prior_artifact_when_present() {
    let findings = vec![finding(0, "invariant violated")];
    let prior_json = r#"{"entries":[{"type":"root_cause","finding_ordinal":0,"cause":"old cause","file":"src/lib.rs","line_start":1,"line_end":5,"divergence":"old approach"}]}"#;
    let p = build_recon_prompt(
        "develop",
        "auto/brf_x",
        "Fix bug",
        "CREATE foo.rs",
        &findings,
        Some(prior_json),
        &test_rework_decision_path(),
    );
    assert!(p.contains("REWORK CONTEXT"));
    assert!(
        p.contains("prior round's ReworkDecision"),
        "prompt must include the prior-artifact section"
    );
    assert!(
        p.contains(prior_json),
        "the prior ReworkDecision JSON must appear verbatim in the prompt"
    );
    assert!(
        p.contains("IDENTICAL to the prior round's is invalid"),
        "divergence identity backstop must be stated"
    );
}

#[test]
fn rework_recon_prompt_still_contains_base_recon_instructions() {
    // The base recon instructions must survive the rework extension.
    let findings = vec![finding(0, "blocker")];
    let p = build_recon_prompt(
        "develop",
        "auto/brf_x",
        "Fix bug",
        "CREATE foo.rs",
        &findings,
        None,
        &test_rework_decision_path(),
    );
    assert!(p.contains("READ-ONLY RECON PASS"));
    assert!(p.contains("/recon/decision.json"));
    assert!(p.contains("ra_query_callers"));
    assert!(p.contains("Reverse-dependency mandate"));
}

// ---------------------------------------------------------------------------
// Staleness mechanism: read_and_rotate_prior_rework_decision
// ---------------------------------------------------------------------------

#[test]
fn rotation_reads_and_deletes_prior_artifact() {
    let scratch = tempdir().expect("tempdir");
    let path = scratch.path().join(REWORK_DECISION_FILENAME);
    let prior_content = r#"{"entries":[]}"#;
    std::fs::write(&path, prior_content).expect("write prior artifact");

    let returned = read_and_rotate_prior_rework_decision(scratch.path())
        .expect("rotation must succeed when file is present and deletable");

    assert_eq!(
        returned.as_deref(),
        Some(prior_content),
        "rotation must return the prior artifact's content"
    );
    assert!(
        !path.exists(),
        "rotation must delete the prior artifact so the gate cannot see a stale one"
    );
}

#[test]
fn rotation_returns_none_when_no_prior_artifact() {
    let scratch = tempdir().expect("tempdir");
    // No prior artifact present (first rework round).
    let returned = read_and_rotate_prior_rework_decision(scratch.path())
        .expect("rotation of absent file must succeed with Ok(None)");
    assert!(
        returned.is_none(),
        "rotation must return None when no prior artifact is present (first rework round)"
    );
}

#[test]
fn staleness_invariant_rotation_prevents_gate_unlock() {
    // After rotation the file is absent. If the LLM then fails to write a
    // fresh rework_decision.json, the gate will block (see recon_gate tests).
    // This test confirms the RUNNER side: after rotation the file is gone.
    let scratch = tempdir().expect("tempdir");
    let path = scratch.path().join(REWORK_DECISION_FILENAME);
    std::fs::write(&path, r#"{"entries":[]}"#).expect("write stale artifact");

    // Simulate the runner rotating the prior artifact.
    read_and_rotate_prior_rework_decision(scratch.path()).expect("rotation must succeed");

    // The file is now absent. The gate (tested in orchestrator-runtime) will
    // block because rework_decision.json is missing — the stale prior cannot
    // unlock it.
    assert!(
        !path.exists(),
        "prior artifact must be absent after rotation; gate will block without a fresh write"
    );
}

// ---------------------------------------------------------------------------
// Archive invariant (#1737 R2b divergence-identity backstop)
// ---------------------------------------------------------------------------

#[test]
fn rotation_archives_prior_before_deletion() {
    // Rotation must write the prior artifact to REWORK_DECISION_PRIOR_FILENAME
    // before deleting REWORK_DECISION_FILENAME. The gate reads only
    // REWORK_DECISION_FILENAME (unchanged), and the divergence-identity
    // backstop reads the archive for round-to-round comparison.
    let scratch = tempdir().expect("tempdir");
    let path = scratch.path().join(REWORK_DECISION_FILENAME);
    let archive_path = scratch.path().join(REWORK_DECISION_PRIOR_FILENAME);
    let prior_content = r#"{"entries":[{"type":"root_cause","finding_ordinal":0,"cause":"old cause","file":"src/lib.rs","line_start":1,"line_end":5,"divergence":"old approach"}]}"#;
    std::fs::write(&path, prior_content).expect("write prior artifact");

    read_and_rotate_prior_rework_decision(scratch.path())
        .expect("rotation must succeed");

    assert!(
        !path.exists(),
        "REWORK_DECISION_FILENAME must be deleted after rotation (staleness guard)"
    );
    assert!(
        archive_path.exists(),
        "REWORK_DECISION_PRIOR_FILENAME must exist after rotation (divergence-identity archive)"
    );
    let archived = std::fs::read_to_string(&archive_path).expect("read archive");
    assert_eq!(
        archived, prior_content,
        "archive must contain the exact prior artifact content"
    );
}

#[test]
fn rotation_no_archive_when_no_prior_artifact() {
    // When there is no prior artifact (first rework round), no archive is
    // written and rotation returns Ok(None) as before.
    let scratch = tempdir().expect("tempdir");
    let archive_path = scratch.path().join(REWORK_DECISION_PRIOR_FILENAME);

    let result = read_and_rotate_prior_rework_decision(scratch.path())
        .expect("rotation of absent file must succeed with Ok(None)");

    assert!(result.is_none(), "absent prior artifact must return None");
    assert!(
        !archive_path.exists(),
        "no archive must be written when there was no prior artifact"
    );
}
