//! Brief-level intake validator built on top of [`anchor_resolver`].
//!
//! [`validate_brief_contract`] iterates a brief's contract assertions and
//! resolves each anchor against the local agentry workspace's cfdb keyspace
//! and `specs/concepts/` directory, returning a list of `(AssertionId,
//! reason)` pairs for any anchor that does not resolve.
//!
//! Brief-kind WARNs (`requires_contract && contract.is_none()`) are
//! intentionally OUT OF SCOPE here — that observation lives in `daemon.rs`
//! and remains log-only per B3.
//!
//! [`anchor_resolver`]: crate::anchor_resolver

use crate::anchor_resolver::{self, AnchorResolution, ResolverContext};
use orchestrator_types::contract::AssertionId;
use orchestrator_types::Brief;
use orchestrator_types::CommitSha;
use std::path::Path;
use std::process::Command;
use std::str::FromStr;

/// Typed intake-rejection error.
///
/// Brief 1b: the daemon admits a brief only when its `target_repo` parses
/// and the parsed owner is in `cfg.forge.allowed_owners`. The two pre-mint
/// gates raise these variants — there is no permissive fallback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IntakeError {
    /// `payload.target_repo` is absent, non-string, or fails
    /// [`TargetRepo::from_str`] charset/length validation.
    ///
    /// [`TargetRepo::from_str`]: orchestrator_types::TargetRepo::from_str
    MissingTargetRepo,
    /// `target_repo.owner()` is not in `cfg.forge.allowed_owners`.
    OwnerNotAllowed { owner: String },
    /// The brief's kind requires a behavior anchor AND the brief carries
    /// Behavior anchors, but the resolved topology has no
    /// behavior-anchor-verifier node — dispatching there would skip the
    /// Reality Gate (the vacuity that hid #748). The `String` names the
    /// offending topology (name + version).
    TopologyMissingVerifier { topology: String },
}

impl std::fmt::Display for IntakeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingTargetRepo => f.write_str(
                "brief intake rejected: payload.target_repo missing or fails strict validation",
            ),
            Self::OwnerNotAllowed { owner } => write!(
                f,
                "brief intake rejected: target_repo owner `{owner}` is not in [forge] allowed_owners",
            ),
            Self::TopologyMissingVerifier { topology } => write!(
                f,
                "brief intake rejected: topology `{topology}` has no behavior-anchor-verifier node, but the brief carries Behavior anchors — dispatching there would skip the Reality Gate (brief_contract.md)",
            ),
        }
    }
}

impl std::error::Error for IntakeError {}

/// Enforce the `brief_contract.md:154-160` invariant at intake: a brief whose
/// kind's `requires_behavior_anchor()` is true AND that carries Behavior
/// anchors MUST resolve a topology that includes a behavior-anchor-verifier
/// node. Otherwise the anchor is vacuous — the exact vacuity that hid #748,
/// where a verifier-less topology let two SHAs pass green->green, skipping the
/// Reality Gate.
///
/// The verifier is detected via the canonical `role_kind` classifier (#758) —
/// NOT a hardcoded `starts_with("behavior-anchor-verifier-")` prefix match,
/// which would split-brain with `role_kind`.
///
/// `pub fn` → no graph-specs entry (only `pub struct/enum/trait/type` are
/// gated, per specs/dialect.md — same rationale as `validate_brief_contract`).
pub fn topology_supports_behavior_anchor(
    kind: Option<orchestrator_types::TaskShape>,
    behavior_anchor_count: usize,
    team: &orchestrator_types::team::TeamTopology,
) -> Result<(), IntakeError> {
    let requires = kind.map(|k| k.requires_behavior_anchor()).unwrap_or(false);
    if requires && behavior_anchor_count > 0 {
        let has_verifier = team.roles.iter().any(|r| {
            orchestrator_types::lifecycle::role_kind(&r.name.0) == Some("behavior-anchor-verifier")
        });
        if !has_verifier {
            return Err(IntakeError::TopologyMissingVerifier {
                topology: format!("{} v{}", team.name, team.version),
            });
        }
    }
    Ok(())
}

/// Resolve every assertion anchor in `brief.contract` against `ctx`.
///
/// Returns `(AssertionId, reason)` pairs for anchors that did not resolve.
/// Empty vec means all anchors resolved, the brief carries no contract, or
/// the contract has no assertions.
pub fn validate_brief_contract(brief: &Brief, ctx: &ResolverContext) -> Vec<(AssertionId, String)> {
    let mut failures: Vec<(AssertionId, String)> = Vec::new();
    if let Some(contract) = brief.contract.as_ref() {
        for assertion in &contract.assertions {
            match anchor_resolver::resolve_assertion(&assertion.anchor, ctx) {
                AnchorResolution::Resolved => {}
                AnchorResolution::NotFound { reason } => {
                    failures.push((assertion.id.clone(), reason));
                }
            }
        }
    }
    failures
}

/// Brief-aware entry point: derive a per-target [`ResolverContext`] from
/// `brief.target_repo()` + a resolved [`Materialization`], then run the
/// contract validator.
///
/// Returns [`IntakeError::MissingTargetRepo`] when the brief lacks a
/// parseable `payload.target_repo` — there is no `_unknown` keyspace
/// fallback. The daemon caller treats this as a hard reject.
///
/// [`Materialization`]: crate::materialization::Materialization
pub fn validate_brief_contract_for_target(
    brief: &Brief,
    materialization: &crate::materialization::Materialization,
) -> Result<Vec<(AssertionId, String)>, IntakeError> {
    let target_repo = brief.target_repo().ok_or(IntakeError::MissingTargetRepo)?;
    let ctx = ResolverContext::for_target_repo(&target_repo.to_string(), materialization);
    Ok(validate_brief_contract(brief, &ctx))
}

/// Resolve `base_branch` to a concrete [`CommitSha`] WITHOUT cloning.
///
/// Shells out to `git ls-remote <clone_url> refs/heads/<base_branch>`, takes
/// the leading 40-character token of the first output line (`git ls-remote`
/// prints `<sha>\t<ref>`), and parses it via [`CommitSha::from_str`]. Any
/// failure — spawn error, non-zero exit, empty output, or parse error — maps
/// to `Err(reason)`. Resolving the ref this way (no clone) keeps the
/// cache-hit skip in [`materialize`] cheap.
///
/// [`materialize`]: crate::materialization::materialize
pub fn resolve_commit_sha(clone_url: &str, base_branch: &str) -> Result<CommitSha, String> {
    let output = Command::new("git")
        .args(["ls-remote", clone_url, &format!("refs/heads/{base_branch}")])
        .output()
        .map_err(|e| format!("git ls-remote spawn failed: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git ls-remote failed: {}", stderr.trim()));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_ls_remote_sha(&stdout)
}

/// Parse the resolved [`CommitSha`] out of a `git ls-remote` stdout blob.
///
/// `git ls-remote` prints `<sha>\t<ref>` per matching ref; the leading
/// whitespace-delimited token of the first line is the 40-character commit
/// SHA. Empty output or a token that fails [`CommitSha::from_str`] maps to
/// `Err(reason)`. Split out from [`resolve_commit_sha`] so the parse path is
/// unit-testable without a live remote.
pub fn parse_ls_remote_sha(stdout: &str) -> Result<CommitSha, String> {
    let token = stdout
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().next())
        .ok_or_else(|| "git ls-remote returned empty output".to_string())?;
    CommitSha::from_str(token)
        .map_err(|e| format!("git ls-remote token {token:?} is not a valid commit sha: {e}"))
}

pub(crate) fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else if file_type.is_file() {
            std::fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

pub(crate) fn count_keyspace_items(json_path: &Path) -> usize {
    let body = match std::fs::read_to_string(json_path) {
        Ok(s) => s,
        Err(_) => return 0,
    };
    let value: serde_json::Value = match serde_json::from_str(&body) {
        Ok(v) => v,
        Err(_) => return 0,
    };
    if let Some(nodes) = value.get("nodes").and_then(|n| n.as_array()) {
        return nodes.len();
    }
    if let Some(items) = value.get("items").and_then(|n| n.as_array()) {
        return items.len();
    }
    0
}
