//! Repo materialization — the write side of the content-addressed snapshot
//! cache (`specs/concepts/repo_materialization.md`).
//!
//! [`materialize`] produces and caches a local snapshot of a target repo at a
//! resolved [`CommitSha`], keyed by `(slug, commit_sha)` under a config-driven
//! `cache_root`. It says, by name, what the logic buried in
//! [`intake_validation::ensure_target_extracted`] actually does: *materialize a
//! repo at a SHA*. cfdb (`<root>/cfdb`) and specs (`<root>/specs`) are
//! co-derived from the same SHA-pinned tree, realizing the spec invariant
//! *"cfdb and specs are co-derived from the same SHA-pinned tree"*.
//!
//! This is the S2 scaffold (part 1/2 of #737): the module is additive and
//! exercised by its peer test; no caller in the daemon uses it yet. The
//! switch-over from `ensure_target_extracted` is part 2/2.
//!
//! [`CommitSha`]: orchestrator_types::CommitSha
//! [`intake_validation::ensure_target_extracted`]: crate::intake_validation::ensure_target_extracted

use crate::intake_validation::{copy_dir_recursive, count_keyspace_items};
use orchestrator_types::{CommitSha, TargetRepo};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::str::FromStr;

/// The content-addressed local snapshot of a target repo at a resolved commit
/// SHA; `root` is the per-(slug, sha) directory under which cfdb
/// (`<root>/cfdb`) and specs (`<root>/specs`) are co-derived.
#[derive(Debug, Clone)]
pub struct Materialization {
    pub commit_sha: CommitSha,
    pub root: PathBuf,
}

/// Outcome of [`materialize`].
///
/// Rich signalling that mirrors the [`EnsureExtractedOutcome`] shape, but
/// carries the [`Materialization`] handle on the success arms so the caller
/// gets the resolved snapshot root without recomputing it.
///
/// [`EnsureExtractedOutcome`]: crate::intake_validation::EnsureExtractedOutcome
#[derive(Debug)]
pub enum MaterializeOutcome {
    Cached {
        materialization: Materialization,
    },
    Materialized {
        materialization: Materialization,
        items: usize,
    },
    Failed {
        reason: String,
    },
}

/// Compute the per-(slug, sha) snapshot root: `<cache_root>/<slug>/<commit_sha>`.
///
/// Split out so the path identity is unit-testable without a live clone.
#[must_use]
pub fn snapshot_root(cache_root: &Path, slug: &str, commit_sha: &CommitSha) -> PathBuf {
    cache_root.join(slug).join(commit_sha.as_str())
}

/// Materialize `target_repo@base_branch` (pinned to `commit_sha`) under
/// `cache_root`, returning a [`Materialization`] handle.
///
/// Idempotent — keyed by `(slug, commit_sha)` via a `done` marker file. The
/// function is synchronous; a future daemon caller wraps it in
/// `tokio::task::spawn_blocking`.
///
/// Layout under `cache_root` after a successful materialization (`root` is
/// [`snapshot_root`]):
///   - `<root>/cfdb/<slug>.json` — cfdb keyspace
///   - `<root>/cfdb/...` — cfdb db files
///   - `<root>/specs/concepts/` — copy of the tree's `specs/concepts/` (skipped if absent)
///   - `<root>/done` — cache marker holding the resolved `commit_sha`
///
/// The clone pins the ref via `git clone --depth 1 --branch <base_branch>`, and
/// the cache is keyed by the resolved [`CommitSha`] marker: a new SHA misses and
/// re-materializes, so the cache is self-invalidating. Adapted from
/// [`intake_validation::ensure_target_extracted`] but per-SHA: each
/// `(slug, commit_sha)` gets its own directory rather than sharing one keyspace
/// dir keyed by a marker file.
///
/// [`intake_validation::ensure_target_extracted`]: crate::intake_validation::ensure_target_extracted
pub fn materialize(
    target_repo: &str,
    base_branch: &str,
    clone_url: &str,
    commit_sha: &CommitSha,
    cache_root: &Path,
) -> MaterializeOutcome {
    let slug = match TargetRepo::from_str(target_repo) {
        Ok(parsed) => parsed.slug(),
        Err(e) => {
            return MaterializeOutcome::Failed {
                reason: format!("target_repo {target_repo:?} failed strict validation: {e}"),
            };
        }
    };
    let root = snapshot_root(cache_root, &slug, commit_sha);
    let marker_path = root.join("done");

    if let Ok(existing) = std::fs::read_to_string(&marker_path) {
        if existing.trim_end_matches('\n') == commit_sha.as_str() {
            return MaterializeOutcome::Cached {
                materialization: Materialization {
                    commit_sha: commit_sha.clone(),
                    root,
                },
            };
        }
    }

    let clone_dir = match tempfile::TempDir::new() {
        Ok(d) => d,
        Err(e) => {
            return MaterializeOutcome::Failed {
                reason: format!("tempdir creation failed: {e}"),
            };
        }
    };

    let clone_status = Command::new("git")
        .args([
            "clone",
            "--depth",
            "1",
            "--branch",
            base_branch,
            clone_url,
            &clone_dir.path().display().to_string(),
        ])
        .output();
    match clone_status {
        Err(e) => {
            return MaterializeOutcome::Failed {
                reason: format!("git clone spawn failed: {e}"),
            };
        }
        Ok(out) if !out.status.success() => {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return MaterializeOutcome::Failed {
                reason: format!("git clone failed: {}", stderr.trim()),
            };
        }
        Ok(_) => {}
    }

    let db_path = root.join("cfdb");
    if let Err(e) = std::fs::create_dir_all(&db_path) {
        return MaterializeOutcome::Failed {
            reason: format!("cfdb db dir create failed at {}: {e}", db_path.display()),
        };
    }

    let extract_status = Command::new("cfdb")
        .args([
            "extract",
            "--workspace",
            &clone_dir.path().display().to_string(),
            "--db",
            &db_path.display().to_string(),
            "--keyspace",
            &slug,
        ])
        .output();
    match extract_status {
        Err(e) => {
            return MaterializeOutcome::Failed {
                reason: format!("cfdb spawn failed: {e}"),
            };
        }
        Ok(out) if !out.status.success() => {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return MaterializeOutcome::Failed {
                reason: format!("cfdb extract failed: {}", stderr.trim()),
            };
        }
        Ok(_) => {}
    }

    let specs_src = clone_dir.path().join("specs/concepts");
    if specs_src.is_dir() {
        let specs_dst = root.join("specs").join("concepts");
        if let Err(e) = copy_dir_recursive(&specs_src, &specs_dst) {
            return MaterializeOutcome::Failed {
                reason: format!(
                    "specs copy failed from {} to {}: {e}",
                    specs_src.display(),
                    specs_dst.display()
                ),
            };
        }
    }

    if let Err(e) = std::fs::write(&marker_path, commit_sha.as_str()) {
        return MaterializeOutcome::Failed {
            reason: format!("marker write failed at {}: {e}", marker_path.display()),
        };
    }

    let items = count_keyspace_items(&db_path.join(format!("{slug}.json")));
    MaterializeOutcome::Materialized {
        materialization: Materialization {
            commit_sha: commit_sha.clone(),
            root,
        },
        items,
    }
}
