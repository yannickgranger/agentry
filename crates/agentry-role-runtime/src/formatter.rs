//! Formatter role — deterministic post-coder auto-format.
//!
//! The bounded context that owns the *fmt auto-fix step* of the
//! `agentry-self-host-v0` pipeline: a toolchain container that runs
//! `cargo fmt` over the coder's published branch and re-publishes the result
//! so formatting is never a coder rework reason. The coder ships no Rust
//! toolchain by design (`#1494`, `#1576`); fmt is deterministic (one correct
//! answer) so it is **auto-fixed here, never gated** — gating-and-reworking an
//! actor that cannot format is a guaranteed loop (the failure mode #1581 fixes).
//!
//! Distinct from `validation.md` — Validation owns deterministic *gates* that
//! produce a verdict against a candidate diff; the formatter *mutates* the
//! candidate (it commits a reformat) and never verdicts. Distinct from
//! `review.md` — the formatter emits no `ReviewFinding`. Its only outward
//! signal is the [`FormatOutcome`] reported on the trace stream.

use crate::git_diff::CommitAndPushOutcome;

/// The fmt-level result of the formatter's `cargo fmt` pass over the coder's
/// branch.
///
/// Distinct from [`CommitAndPushOutcome`], which is the git-level fact (was a
/// commit pushed). `FormatOutcome` is the fmt-level meaning the role reports on
/// its trace stream: did formatting actually change anything. Both terminal
/// states are success — the formatter degrades open, so neither is a verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatOutcome {
    /// `cargo fmt` changed files; the reformat was committed and pushed to
    /// `origin/auto/<brief_id>` on top of the coder's commit.
    Reformatted,
    /// The tree was already formatted; `git add -A` staged nothing, so there
    /// was nothing to commit.
    AlreadyClean,
}

impl FormatOutcome {
    /// Map the git-level [`CommitAndPushOutcome`] of committing the fmt delta to
    /// the fmt-level [`FormatOutcome`] the role reports.
    #[must_use]
    pub fn from_commit(outcome: &CommitAndPushOutcome) -> Self {
        match outcome {
            CommitAndPushOutcome::Pushed => FormatOutcome::Reformatted,
            CommitAndPushOutcome::NothingToCommit => FormatOutcome::AlreadyClean,
        }
    }

    /// Stable lower-snake label for the trace-stream `format` field.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            FormatOutcome::Reformatted => "reformatted",
            FormatOutcome::AlreadyClean => "already_clean",
        }
    }
}
