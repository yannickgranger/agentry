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
use std::path::{Path, PathBuf};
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
        }
    }
}

impl std::error::Error for IntakeError {}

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

impl ResolverContext {
    /// Build a [`ResolverContext`] from environment variables.
    ///
    /// - `AGENTRY_CFDB_DB` — cfdb database path; defaults to a computed temp
    ///   path (`std::env::temp_dir()` joined with `agentry-cfdb-db-local`) so
    ///   no absolute compile-time literal is baked in.
    /// - `AGENTRY_CFDB_KEYSPACE` — cfdb keyspace; defaults to `agentry`.
    /// - `AGENTRY_SPECS_DIR` — `specs/concepts/` root; defaults to
    ///   `specs/concepts`.
    #[must_use]
    pub fn from_env() -> Self {
        let cfdb_db = std::env::var("AGENTRY_CFDB_DB")
            .map(PathBuf::from)
            .unwrap_or_else(|_| std::env::temp_dir().join("agentry-cfdb-db-local"));
        let cfdb_keyspace =
            std::env::var("AGENTRY_CFDB_KEYSPACE").unwrap_or_else(|_| "agentry".to_string());
        let specs_dir = std::env::var("AGENTRY_SPECS_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("specs/concepts"));
        Self {
            cfdb_db,
            cfdb_keyspace,
            specs_dir,
        }
    }
}
