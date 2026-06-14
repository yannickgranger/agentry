//! Write-boot warm-start — carry the recon pass's [`ReconDecision`] forward (#2065).
//!
//! The two-pass recon lifecycle already does full discovery in the read-only
//! recon boot and emits a gate-verified [`ReconDecision`]: every API the coder
//! will call and every ownership / borrow obligation it leans on, each pinned to
//! the source span it read. Pre-#2065 the write boot started cold and
//! re-discovered all of it. This module reads that decision back so the write
//! boot starts from its OWN verified findings instead of repeating the search.
//!
//! [`read_recon_decision`] is the only function: read `decision.json` from the
//! shared recon scratch dir and deserialize it. Missing, unreadable, or
//! unparseable => `None` => `build_coder_prompt` renders nothing and the write
//! boot runs BYTE-IDENTICAL to the pre-#2065 path. A brief whose coder role does
//! not run the recon pass has no `decision.json`, so the warm-start is inert by
//! construction — never a hard dependency on the recon phase.
//!
//! The rendering of the citations into the prompt lives in
//! [`crate::prompt::build_coder_prompt`] (a pure, no-I/O `String`-builder); this
//! module owns only the read.

use std::path::Path;

use orchestrator_types::{ReconDecision, RECON_DECISION_FILENAME};

/// Read the recon pass's [`ReconDecision`] from `scratch_dir` for the
/// write-boot warm-start.
///
/// Returns `None` when the artifact is absent, unreadable, or does not parse —
/// every one of those degrades to the unchanged pre-#2065 prompt. On a
/// `recon_phase` coder role the write-pass gate
/// (`recon_decision_gate` in `orchestrator-runtime`) has already proven the
/// artifact exists, parses, and carries at least one citation BEFORE the write
/// boot runs, so this returns `Some` with a non-empty citation set in that case.
#[must_use]
pub fn read_recon_decision(scratch_dir: &Path) -> Option<ReconDecision> {
    let raw = std::fs::read_to_string(scratch_dir.join(RECON_DECISION_FILENAME)).ok()?;
    serde_json::from_str(&raw).ok()
}
