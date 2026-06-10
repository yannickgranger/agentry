//! The mechanical half of the recon gate — citation RESOLUTION.
//!
//! Slice 1502 landed the write-pass gate: the recon pass must emit a
//! [`orchestrator_types::ReconDecision`] carrying at least one citation before
//! the write pass unlocks. That gate proves a decision EXISTS; it cannot prove
//! the citations point at real source. This module closes that loop on the
//! verifier tier: [`verify_recon_citations`] reads the decision back against
//! the workspace it claims to have read and checks every citation's span
//! RESOLVES — the file is present and readable, the span is well-formed, and
//! the span does not run past the end of the file.
//!
//! The recon pass cannot fabricate a citation: a claim pinned to a missing
//! file, an inverted/zero span, or a line past EOF is an UNRESOLVED claim and
//! the brief is reworked, not shipped.
//!
//! `reviewer-mechanical-runner` is the only consumer; it mounts the per-brief
//! recon scratch read-only at `/recon` (slice 1501) and the source read-only
//! at `/workspace`, so both the decision and the source are present when the
//! verifier runs.

use std::path::Path;

use orchestrator_types::{Citation, ReconDecision, ReworkDecision, ReworkEntry};

/// One citation that failed to resolve against the workspace it claims to have
/// been read from.
///
/// Carries the human-readable `claim`, the workspace-relative `file` the claim
/// cited, and a human-readable `reason` describing how the citation failed to
/// resolve. The reviewer-mechanical runner turns each failure into one Blocker
/// finding, so the coder gets the FULL list of unresolved citations in one
/// rework cycle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CitationFailure {
    /// The claim the unresolved citation made (verbatim from the decision).
    pub claim: String,
    /// The workspace-relative file path the citation pointed at (verbatim from
    /// the decision, rendered lossily for the Blocker message).
    pub file: String,
    /// Human-readable explanation of why the citation did not resolve —
    /// `file not found`, `invalid span`, or `span exceeds file length`.
    pub reason: String,
}

/// Verify that every citation in `decision` resolves to a real source span
/// under `workspace_root`.
///
/// PARTITION-AND-AGGREGATE: every unresolved citation is reported in one pass.
/// The loop NEVER short-circuits — the coder needs the complete list to fix all
/// citations in a single rework cycle, not one-at-a-time. An empty return Vec
/// means every citation resolved.
///
/// Each citation is checked in order; on the first failing check for a citation
/// a [`CitationFailure`] is collected and the loop moves to the next citation
/// (the checks for one citation are ordered cheapest-first, so a missing file
/// never triggers a span read):
///
/// 1. `workspace_root.join(&c.file)` must be a readable file — else
///    `file not found`.
/// 2. `line_start >= 1` and `line_start <= line_end` — else `invalid span`
///    (catches a zero start and an inverted span).
/// 3. `line_end` must not exceed the file's line count — else
///    `span exceeds file length (<n> lines)`.
pub fn verify_recon_citations(
    decision: &ReconDecision,
    workspace_root: &Path,
) -> Vec<CitationFailure> {
    let mut failures = Vec::new();
    for citation in &decision.citations {
        let file_display = citation.file.to_string_lossy().into_owned();
        let abs = workspace_root.join(&citation.file);

        // (a) file present + readable.
        let content = match std::fs::read_to_string(&abs) {
            Ok(c) => c,
            Err(_) => {
                failures.push(CitationFailure {
                    claim: citation.claim.clone(),
                    file: file_display,
                    reason: "file not found".to_string(),
                });
                continue;
            }
        };

        // (b) span well-formed: start at least 1, start no later than end.
        if citation.line_start < 1 || citation.line_start > citation.line_end {
            failures.push(CitationFailure {
                claim: citation.claim.clone(),
                file: file_display,
                reason: "invalid span".to_string(),
            });
            continue;
        }

        // (c) span within the file's line count.
        let line_count = content.lines().count() as u32;
        if citation.line_end > line_count {
            failures.push(CitationFailure {
                claim: citation.claim.clone(),
                file: file_display,
                reason: format!("span exceeds file length ({line_count} lines)"),
            });
            continue;
        }
    }
    failures
}

/// Verify that every `RootCause` entry in `decision` has a source span that
/// resolves to real source under `workspace_root`. Reuses [`verify_recon_citations`]
/// machinery verbatim — the same partition-and-aggregate discipline, the same
/// three checks, the same [`CitationFailure`] unit. `Conflict` entries carry no
/// source span and are silently skipped.
///
/// An empty return Vec means every root-cause citation resolved. One
/// [`CitationFailure`] per unresolved root-cause citation — never short-circuits.
pub fn verify_rework_citations(
    decision: &ReworkDecision,
    workspace_root: &Path,
) -> Vec<CitationFailure> {
    let citations: Vec<Citation> = decision
        .entries
        .iter()
        .filter_map(|entry| {
            if let ReworkEntry::RootCause {
                cause,
                file,
                line_start,
                line_end,
                ..
            } = entry
            {
                Some(Citation {
                    claim: cause.clone(),
                    file: file.clone(),
                    line_start: *line_start,
                    line_end: *line_end,
                })
            } else {
                None
            }
        })
        .collect();
    verify_recon_citations(&ReconDecision { citations }, workspace_root)
}
