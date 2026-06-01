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

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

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
