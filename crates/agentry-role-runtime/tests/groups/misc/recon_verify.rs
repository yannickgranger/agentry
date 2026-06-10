//! Tests for the recon-citation resolver (`recon_verify::verify_recon_citations`,
//! slice 1503, and `recon_verify::verify_rework_citations`, slice #1737 R2b).
//!
//! The verifier is the testable core of the mechanical half of the recon gate:
//! it reads a `ReconDecision` or `ReworkDecision` back against a workspace and
//! reports every citation whose span does not resolve to real source.
//!
//! Each test builds a tempdir workspace with a known file (so the resolution is
//! deterministic, no hardcoded paths) and asserts the partition-and-aggregate
//! contract: all-resolve → empty Vec; each failure mode → one failure; multiple
//! bad citations → ALL reported in one pass.

use std::path::PathBuf;

use agentry_role_runtime::recon_verify::{
    verify_recon_citations, verify_rework_citations, CitationFailure,
};
use orchestrator_types::{Citation, ReconDecision, ReworkDecision, ReworkEntry};
use tempfile::TempDir;

/// Create a tempdir workspace containing `known.rs` with `line_count` lines
/// plus a `src/` subdir file `src/lib.rs` with 3 lines. Returns the dir handle
/// (kept alive by the caller so the tempdir is not reaped mid-test).
fn workspace_with_known_file(line_count: usize) -> TempDir {
    let dir = TempDir::new().expect("tempdir");
    let body: String = (1..=line_count)
        .map(|n| format!("line {n}\n"))
        .collect::<String>();
    std::fs::write(dir.path().join("known.rs"), body).expect("write known.rs");
    std::fs::create_dir_all(dir.path().join("src")).expect("mkdir src");
    std::fs::write(dir.path().join("src/lib.rs"), "a\nb\nc\n").expect("write src/lib.rs");
    dir
}

fn citation(claim: &str, file: &str, line_start: u32, line_end: u32) -> Citation {
    Citation {
        claim: claim.to_string(),
        file: PathBuf::from(file),
        line_start,
        line_end,
    }
}

#[test]
fn all_citations_resolve_yields_empty_vec() {
    let dir = workspace_with_known_file(10);
    let decision = ReconDecision {
        citations: vec![
            citation("reads known.rs head", "known.rs", 1, 5),
            citation("reads known.rs tail", "known.rs", 6, 10),
            citation("reads nested file", "src/lib.rs", 1, 3),
            citation("single line", "known.rs", 4, 4),
        ],
    };
    let failures = verify_recon_citations(&decision, dir.path());
    assert!(
        failures.is_empty(),
        "every citation resolves; got {failures:?}"
    );
}

#[test]
fn missing_file_yields_one_file_not_found() {
    let dir = workspace_with_known_file(10);
    let decision = ReconDecision {
        citations: vec![citation("reads a file that isn't there", "ghost.rs", 1, 3)],
    };
    let failures = verify_recon_citations(&decision, dir.path());
    assert_eq!(failures.len(), 1);
    assert_eq!(
        failures[0],
        CitationFailure {
            claim: "reads a file that isn't there".to_string(),
            file: "ghost.rs".to_string(),
            reason: "file not found".to_string(),
        }
    );
}

#[test]
fn line_end_past_eof_yields_span_exceeds_failure() {
    let dir = workspace_with_known_file(10);
    let decision = ReconDecision {
        citations: vec![citation("cites past the end", "known.rs", 8, 99)],
    };
    let failures = verify_recon_citations(&decision, dir.path());
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].claim, "cites past the end");
    assert_eq!(failures[0].file, "known.rs");
    assert_eq!(failures[0].reason, "span exceeds file length (10 lines)");
}

#[test]
fn line_start_zero_yields_invalid_span() {
    let dir = workspace_with_known_file(10);
    let decision = ReconDecision {
        citations: vec![citation("zero start", "known.rs", 0, 5)],
    };
    let failures = verify_recon_citations(&decision, dir.path());
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].reason, "invalid span");
}

#[test]
fn inverted_span_yields_invalid_span() {
    let dir = workspace_with_known_file(10);
    let decision = ReconDecision {
        citations: vec![citation("start after end", "known.rs", 7, 3)],
    };
    let failures = verify_recon_citations(&decision, dir.path());
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].reason, "invalid span");
}

#[test]
fn multiple_bad_citations_all_reported_in_order() {
    // Partition-and-aggregate: the verifier must NOT short-circuit on the
    // first failure. A decision with one good citation interleaved among
    // three bad ones reports exactly the three bad ones, in citation order.
    let dir = workspace_with_known_file(10);
    let decision = ReconDecision {
        citations: vec![
            citation("missing", "ghost.rs", 1, 2),
            citation("good", "known.rs", 1, 10),
            citation("inverted", "known.rs", 9, 2),
            citation("past eof", "known.rs", 5, 50),
        ],
    };
    let failures = verify_recon_citations(&decision, dir.path());
    assert_eq!(failures.len(), 3, "all three bad citations reported");
    assert_eq!(failures[0].claim, "missing");
    assert_eq!(failures[0].reason, "file not found");
    assert_eq!(failures[1].claim, "inverted");
    assert_eq!(failures[1].reason, "invalid span");
    assert_eq!(failures[2].claim, "past eof");
    assert_eq!(failures[2].reason, "span exceeds file length (10 lines)");
}

#[test]
fn empty_decision_yields_empty_vec() {
    // No citations to check → nothing fails. (The non-empty contract is the
    // write-pass gate's job, not the resolver's.)
    let dir = workspace_with_known_file(10);
    let decision = ReconDecision { citations: vec![] };
    let failures = verify_recon_citations(&decision, dir.path());
    assert!(failures.is_empty());
}

// ---------------------------------------------------------------------------
// verify_rework_citations — #1737 R2b
// ---------------------------------------------------------------------------

fn root_cause_entry(
    ordinal: usize,
    cause: &str,
    file: &str,
    line_start: u32,
    line_end: u32,
    divergence: &str,
) -> ReworkEntry {
    ReworkEntry::RootCause {
        finding_ordinal: ordinal,
        cause: cause.into(),
        file: file.into(),
        line_start,
        line_end,
        divergence: divergence.into(),
    }
}

fn conflict_entry(ordinal: usize) -> ReworkEntry {
    ReworkEntry::Conflict {
        finding_ordinal: ordinal,
        reason: "out of scope".into(),
        cited_boundary: "verb set".into(),
        cited_spec_clause: "specs/concepts/recon_gate.md".into(),
    }
}

#[test]
fn rework_root_cause_citation_resolves() {
    let dir = workspace_with_known_file(10);
    let decision = ReworkDecision {
        entries: vec![root_cause_entry(
            0,
            "the API changed at this span",
            "known.rs",
            1,
            5,
            "use new API",
        )],
    };
    let failures = verify_rework_citations(&decision, dir.path());
    assert!(
        failures.is_empty(),
        "resolving root-cause citation must yield no failures; got {failures:?}"
    );
}

#[test]
fn rework_conflict_entry_skipped() {
    // Conflict entries carry no source span — they must be silently skipped.
    let dir = workspace_with_known_file(10);
    let decision = ReworkDecision {
        entries: vec![conflict_entry(0)],
    };
    let failures = verify_rework_citations(&decision, dir.path());
    assert!(
        failures.is_empty(),
        "conflict entries must be skipped; got {failures:?}"
    );
}

#[test]
fn rework_root_cause_unresolved_span_yields_one_blocker() {
    let dir = workspace_with_known_file(10);
    let decision = ReworkDecision {
        entries: vec![root_cause_entry(
            0,
            "the root cause is at this nonexistent file",
            "ghost.rs",
            1,
            3,
            "approach A",
        )],
    };
    let failures = verify_rework_citations(&decision, dir.path());
    assert_eq!(
        failures.len(),
        1,
        "one unresolved root-cause citation yields one failure; got {failures:?}"
    );
    assert_eq!(
        failures[0].claim,
        "the root cause is at this nonexistent file"
    );
    assert_eq!(failures[0].reason, "file not found");
}

#[test]
fn rework_unresolved_citation_alongside_recon_failures() {
    // Partition-and-aggregate: a ReworkDecision with an unresolved root-cause
    // citation produces failures independently of ReconDecision failures.
    // Both are verified with the same machinery and can be combined by the
    // caller into a single pass.
    let dir = workspace_with_known_file(10);

    let recon = ReconDecision {
        citations: vec![citation("missing recon cite", "ghost_recon.rs", 1, 2)],
    };
    let recon_failures = verify_recon_citations(&recon, dir.path());

    let rework = ReworkDecision {
        entries: vec![root_cause_entry(
            0,
            "missing rework cite",
            "ghost_rework.rs",
            1,
            2,
            "new approach",
        )],
    };
    let rework_failures = verify_rework_citations(&rework, dir.path());

    assert_eq!(recon_failures.len(), 1, "recon failure reported");
    assert_eq!(
        rework_failures.len(),
        1,
        "rework failure reported independently"
    );
    // Combined set represents the full partition-and-aggregate pass.
    let all: Vec<&CitationFailure> = recon_failures
        .iter()
        .chain(rework_failures.iter())
        .collect();
    assert_eq!(all.len(), 2, "both failures must be independently reported");
}

#[test]
fn rework_multiple_entries_partition_and_aggregate() {
    // Multiple entries: one good root-cause, one conflict (skipped), one bad
    // root-cause. Only the bad root-cause yields a failure.
    let dir = workspace_with_known_file(10);
    let decision = ReworkDecision {
        entries: vec![
            root_cause_entry(0, "good citation", "known.rs", 1, 5, "approach A"),
            conflict_entry(1),
            root_cause_entry(2, "bad citation", "missing.rs", 1, 3, "approach C"),
        ],
    };
    let failures = verify_rework_citations(&decision, dir.path());
    assert_eq!(
        failures.len(),
        1,
        "only the bad root-cause citation should fail; conflict is skipped; got {failures:?}"
    );
    assert_eq!(failures[0].claim, "bad citation");
    assert_eq!(failures[0].reason, "file not found");
}

#[test]
fn rework_empty_decision_yields_empty_vec() {
    let dir = workspace_with_known_file(10);
    let decision = ReworkDecision { entries: vec![] };
    let failures = verify_rework_citations(&decision, dir.path());
    assert!(
        failures.is_empty(),
        "empty ReworkDecision must yield no failures; got {failures:?}"
    );
}
