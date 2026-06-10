//! Library half of `quality-fast`: pure planning/derivation helpers
//! exposed for unit testing. The binary in `src/main.rs` re-imports
//! these and wires them to the actual `cargo` / `cfdb` / `ra-query`
//! / `bash` runners. Side-effecting code stays in the binary so the
//! library remains test-friendly with no process spawning.

use serde::Serialize;

pub mod checks;
pub mod refactor_envelope;
pub mod rev_deps;
pub mod workspace;

pub use checks::{cargo_check_targets_with, derive_changed_crates, run, strip_cargo_progress};
pub use refactor_envelope::{
    certify_relocation, CfdbDiff, EnvelopeBreach, EnvelopeVerdict, RelocationManifest,
};
pub use rev_deps::{compute_rev_deps_closure, rev_deps_closure_from_metadata};
pub use workspace::{workspace_member_names, workspace_member_names_from_metadata};

#[derive(Serialize)]
pub struct Check {
    pub name: String,
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
}

impl Check {
    pub fn skipped(name: &str, reason: &str) -> Self {
        Self {
            name: name.to_string(),
            ok: true,
            stdout: String::new(),
            stderr: reason.to_string(),
        }
    }

    /// Replace `stdout`/`stderr` with their [`strip_cargo_progress`]ed form,
    /// preserving `name` and `ok`. Used by `quality-mech` before serializing
    /// a failed report so the embedded diagnostics survive the reviewer's
    /// downstream byte-cap (see [`strip_cargo_progress`]).
    pub fn with_progress_stripped(self) -> Self {
        Self {
            stdout: strip_cargo_progress(&self.stdout),
            stderr: strip_cargo_progress(&self.stderr),
            ..self
        }
    }

    /// Tail-trim `stdout` and `stderr` to at most `cap` bytes each, snapping
    /// to a valid UTF-8 char boundary. Applied AFTER [`with_progress_stripped`]
    /// so cargo-progress lines are dropped first and the diagnostic lines that
    /// cargo writes at the end of its output survive the cap. Bounds the
    /// per-check fields in the serialized JSON report so the reviewer's parse
    /// window is not exhausted by a single large test run.
    pub fn with_output_capped(self, cap: usize) -> Self {
        Self {
            stdout: tail_cap(&self.stdout, cap),
            stderr: tail_cap(&self.stderr, cap),
            ..self
        }
    }
}

/// Tail-trim `s` to at most `cap` bytes, snapping forward to the next valid
/// UTF-8 char boundary so multi-byte sequences are never split.
fn tail_cap(s: &str, cap: usize) -> String {
    if s.len() <= cap {
        return s.to_string();
    }
    let start = s.len() - cap;
    let mut snap = start;
    while snap < s.len() && !s.is_char_boundary(snap) {
        snap += 1;
    }
    s[snap..].to_string()
}
