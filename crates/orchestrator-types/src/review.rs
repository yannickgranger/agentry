//! Review findings — structured output from any role acting as a quality gate.
//!
//! A `ReviewFinding` is the unit the rework loop consumes. The daemon does not
//! interpret `category` or `message`; it only routes findings back to the
//! upstream worker named in the team's `message_graph`. Producers (reviewer
//! roles, coder exitpoints, ci-watcher) emit findings; consumers (coder
//! workers on re-fire) read them out of `TeamContext.messages`.

use serde::{Deserialize, Serialize};

/// How consequential a finding is. Daemon only acts on `Blocker`; `Warn` is
/// informational and does not trigger rework.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Blocker,
    Warn,
}

/// Where the finding came from. Downstream tooling (dashboards, chain
/// triggers) can attribute blame without parsing `message`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FindingOrigin {
    /// A deterministic tool produced the finding (cargo fmt, cargo clippy,
    /// cargo test, scripts/arch-check.sh). `tool` names the binary; `rule`
    /// names the specific lint/rule when available.
    Mechanical {
        tool: String,
        #[serde(default)]
        rule: Option<String>,
    },
    /// An LLM-driven reviewer produced the finding.
    Model { reviewer_agent_id: String },
}

/// One actionable issue against a candidate change.
///
/// Round-trips through serde so the daemon can ship it to downstream roles
/// inside a `RoutedMessage.payload`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewFinding {
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub line: Option<u32>,
    pub severity: Severity,
    pub origin: FindingOrigin,
    pub category: String,
    pub message: String,
    #[serde(default)]
    pub suggested_fix: Option<String>,
    /// Constraints on the next coder iteration: things it MUST NOT do.
    /// Populated by Blocker findings to anchor rework; empty for Warns.
    #[serde(default)]
    pub prohibitions: Vec<String>,
    /// Constraints on the next coder iteration: things it MUST do.
    /// Populated by Blocker findings to anchor rework; empty for Warns.
    #[serde(default)]
    pub requirements: Vec<String>,
}

/// The `FindingOrigin::Mechanical` rule name a reviewer-side fence stamps when
/// `ra-query` itself could not run (spawn / non-zero exit / parse failure) —
/// the substrate is broken, NOT the diff under review. The canonical, and
/// today only, member of [`SUBSTRATE_BLOCKER_RULES`].
pub const RA_QUERY_UNAVAILABLE_RULE: &str = "ra_query_unavailable";

/// The registry of `FindingOrigin::Mechanical` rule names that mark a
/// **substrate** failure (the reviewer's own fence tooling broke, not the diff).
/// Single source of truth shared by the emit side (`agentry-role-runtime`'s
/// `fence_fail_closed`) and the daemon's classify side
/// (`rework_dispatch::is_compile_class_blocker`, `outcome_processing`).
///
/// A registry, NOT a single literal, so the marker catches the *class* of
/// fence fail-closed signals: a future substrate signal (e.g. a `cfdb`-fence
/// fail-closed) is added here in one place and every consumer of
/// [`ReviewFinding::is_substrate_blocker`] catches it by construction — closing
/// the #1985 false-terminal class for the whole family, not just the one rule
/// that produced the original scar. Membership, not a suffix heuristic: a
/// code-quality rule is never substrate by accident.
pub const SUBSTRATE_BLOCKER_RULES: &[&str] = &[RA_QUERY_UNAVAILABLE_RULE];

impl ReviewFinding {
    /// True iff this finding is a *substrate* failure — the reviewer's own fence
    /// tooling broke (a rule in [`SUBSTRATE_BLOCKER_RULES`]), not a defect in
    /// the diff.
    ///
    /// A substrate blocker has no diff-attributable cause: the coder has no
    /// actionable change, so it MUST NOT consume a rework round and MUST NOT be
    /// classified compile-class or engagement-gated (`review.md ## ReviewFinding`
    /// #### Substrate blockers; `brief_retry_budget.md INV-InfraBlockerNoBump`,
    /// #1985). Distinct from a coder-actionable Mechanical blocker
    /// (`callers_zero`, `pub_surface_unresolved`, cargo compile errors), which
    /// IS the diff's own defect.
    #[must_use]
    pub fn is_substrate_blocker(&self) -> bool {
        matches!(
            &self.origin,
            FindingOrigin::Mechanical { rule: Some(rule), .. }
                if SUBSTRATE_BLOCKER_RULES.contains(&rule.as_str())
        )
    }
}
