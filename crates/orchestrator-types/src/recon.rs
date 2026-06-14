//! The coder recon decision — the read-and-reuse proof emitted to `/recon`.
//!
//! The recon pass of the coder two-pass lifecycle writes a [`ReconDecision`]
//! to `/recon/decision.json` (host path `BriefWorkspace::scratch_path`). The
//! decision is a set of [`Citation`]s: for every API the coder will call and
//! every ownership / borrow obligation it leans on, a citation pins that claim
//! to the SOURCE SPAN the coder read it from. Between the recon pass and the
//! write pass the executor runs a presence / non-empty gate over this artifact;
//! the mechanical verifier (slice 1503) later checks every span RESOLVES to
//! real source.
//!
//! On REWORK attempts the recon pass additionally emits a [`ReworkDecision`]
//! to `REWORK_DECISION_FILENAME` (a sibling of `decision.json` on the shared
//! scratch dir). The write-pass gate requires this artifact to exist, parse,
//! and address every prior blocker finding before the write pass may run.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// The filename (relative to the recon scratch dir) of the [`ReconDecision`]
/// artifact. Single source of truth shared by the write-pass gate in
/// `orchestrator-runtime` (`LocalPodmanExecutor::dispatch`), the mechanical
/// verifier, and the write-boot warm-start read in `agentry-role-runtime`
/// (#2065) — no side hardcodes this literal independently.
pub const RECON_DECISION_FILENAME: &str = "decision.json";

/// The filename (relative to the recon scratch dir) of the [`ReworkDecision`]
/// artifact. Single source of truth shared by the gate in `orchestrator-runtime`
/// and the runner in `agentry-role-runtime` — neither side hardcodes this
/// literal independently.
pub const REWORK_DECISION_FILENAME: &str = "rework_decision.json";

/// The filename (relative to the recon scratch dir) of the prior-round
/// [`ReworkDecision`] archive. The staleness rotation writes the prior round's
/// artifact here before deleting [`REWORK_DECISION_FILENAME`], so the
/// write-pass gate (which checks only [`REWORK_DECISION_FILENAME`]) cannot
/// confuse the archive for a fresh emission, while the divergence-identity
/// backstop in the write pass can read it for round-to-round comparison.
pub const REWORK_DECISION_PRIOR_FILENAME: &str = "rework_decision_prior.json";

/// The read-and-reuse proof emitted by the recon pass to `/recon/decision.json`.
///
/// A `ReconDecision` is the set of [`Citation`]s the coder produced while
/// reading the workspace in the read-only recon pass. The write-pass gate in
/// `LocalPodmanExecutor::dispatch` unlocks the write pass ONLY when this
/// artifact exists, parses, and carries at least one citation — no citation
/// means recon is incomplete and the write pass is blocked.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReconDecision {
    /// Every API-call and ownership / borrow claim the coder leans on, each
    /// pinned to the source span it was read from. Non-empty is the gate's
    /// unlock condition.
    pub citations: Vec<Citation>,
}

/// One citation: an API-call or ownership / borrow claim pinned to the source
/// span the recon pass read it from.
///
/// `file` is workspace-relative; the span is the inclusive line range
/// `line_start..=line_end`. The mechanical verifier (slice 1503) checks that
/// every citation's span resolves to real source.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Citation {
    /// The API-call or ownership / borrow obligation the coder leans on,
    /// stated as a claim the cited span substantiates.
    pub claim: String,
    /// Workspace-relative path to the source file the claim was read from.
    pub file: PathBuf,
    /// First line of the cited span (inclusive).
    pub line_start: u32,
    /// Last line of the cited span (inclusive); `line_start..=line_end`.
    pub line_end: u32,
}

/// The root-cause proof emitted by the recon pass of a REWORK attempt, written
/// alongside [`ReconDecision`] to [`REWORK_DECISION_FILENAME`] on the shared
/// scratch dir. Where `ReconDecision` proves the coder read the workspace,
/// `ReworkDecision` proves the rework coder diagnosed the prior failure before
/// re-attempting.
///
/// Carries one [`ReworkEntry`] per prior blocker finding (`PriorFinding` in the
/// role-runtime crate). The write-pass gate requires this artifact to exist,
/// parse, and carry an entry for every finding — missing or incomplete blocks
/// the write pass with the same Blocker surface as the citation gate.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReworkDecision {
    /// One entry per prior blocker finding, in the same order as the findings
    /// the recon pass received. The write-pass gate checks that every
    /// `finding_ordinal` in `0..finding_count` is covered.
    pub entries: Vec<ReworkEntry>,
}

/// One entry in a [`ReworkDecision`] — either a span-cited root cause plus
/// divergence declaration, or a typed conflict that parks the brief.
///
/// `finding_ordinal` is the 0-based index of the `PriorFinding` this entry
/// addresses (set by the recon pass; used by the write-pass gate and by the
/// R2 verifier-tier honesty check to match entries to findings).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ReworkEntry {
    /// Span-cited diagnosis of the root cause: WHY the prior attempt failed,
    /// pinned to the source span the recon pass read the evidence from. Plus a
    /// divergence: what this round's approach changes versus the prior round's.
    /// A symptom restatement is not a root cause; a divergence identical to the
    /// prior round's is invalid by construction.
    RootCause {
        /// 0-based index of the `PriorFinding` this entry addresses.
        finding_ordinal: usize,
        /// Human-readable diagnosis of the root cause, stated as a claim the
        /// cited source span substantiates.
        cause: String,
        /// Workspace-relative path to the source span that evidences the cause.
        file: PathBuf,
        /// First line of the cited span (inclusive, 1-based).
        line_start: u32,
        /// Last line of the cited span (inclusive); `line_start..=line_end`.
        line_end: u32,
        /// What this round's approach changes versus the prior round's — the
        /// gate's identity backstop: an identical divergence means round N+1
        /// would repeat round N's failure.
        divergence: String,
    },
    /// Typed out-of-reach declaration: the finding cannot be resolved without
    /// violating a brief boundary or a governing spec clause. Routes the brief
    /// to the `CoderDisagreed → operator_decision` park, budget-neutral.
    Conflict {
        /// 0-based index of the `PriorFinding` this entry addresses.
        finding_ordinal: usize,
        /// Why the finding cannot be resolved.
        reason: String,
        /// The brief boundary the resolution would violate (e.g. "out of scope
        /// per the verb set").
        cited_boundary: String,
        /// The governing spec clause the resolution would violate (e.g.
        /// "specs/concepts/recon_gate.md ## ReconDecision").
        cited_spec_clause: String,
    },
}

impl ReworkEntry {
    /// The 0-based index of the `PriorFinding` this entry addresses.
    /// Used by the write-pass gate and the R2 verifier-tier honesty check to
    /// verify complete finding coverage without re-parsing the enum variant.
    #[must_use]
    pub fn finding_ordinal(&self) -> usize {
        match self {
            ReworkEntry::RootCause {
                finding_ordinal, ..
            } => *finding_ordinal,
            ReworkEntry::Conflict {
                finding_ordinal, ..
            } => *finding_ordinal,
        }
    }
}
