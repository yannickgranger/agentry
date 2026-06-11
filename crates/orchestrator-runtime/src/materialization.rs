//! Repo materialization — the write side of the content-addressed snapshot
//! cache (`specs/concepts/repo_materialization.md`).
//!
//! [`materialize`] produces and caches a local snapshot of a target repo at a
//! resolved [`CommitSha`], keyed by `(slug, commit_sha)` under a config-driven
//! `cache_root`: it materializes a repo at a SHA. cfdb (`<root>/cfdb`) and
//! specs (`<root>/specs`) are co-derived from the same SHA-pinned tree,
//! realizing the spec invariant *"cfdb and specs are co-derived from the same
//! SHA-pinned tree"*.
//!
//! [`CommitSha`]: orchestrator_types::CommitSha

use crate::intake_validation::{self, copy_dir_recursive, count_keyspace_items};
use orchestrator_types::{Brief, CommitSha, TargetRepo};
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
    /// The canonical slug derived from `TargetRepo::slug()` — the cfdb keyspace
    /// name and the path component under `cache_root`. Exposed here so callers
    /// never need to independently re-derive it and risk divergence.
    pub slug: String,
}

/// Outcome of [`materialize`].
///
/// Rich signalling that carries the [`Materialization`] handle on the success
/// arms so the caller gets the resolved snapshot root without recomputing it.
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
/// SHA pinning: the `--depth 1 --branch <base_branch>` clone lands on the
/// branch *tip*, which is not guaranteed to equal `commit_sha`, so the function
/// then `git fetch --depth 1 origin <commit_sha>`, checks out that SHA, and
/// verifies `git rev-parse HEAD == commit_sha` before deriving or caching any
/// content — a mismatch returns [`MaterializeOutcome::Failed`] rather than
/// caching drifted content under a SHA it does not match. cfdb and specs are
/// thus co-derived from the SHA-pinned tree. The cache is keyed by the resolved
/// [`CommitSha`] marker: a new SHA misses and re-materializes, so the cache is
/// self-invalidating. The layout is per-SHA: each `(slug, commit_sha)` gets its
/// own directory rather than sharing one keyspace dir keyed by a marker file.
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

    if let Some(cached) = check_cached(&marker_path, commit_sha, &root, &slug) {
        return cached;
    }

    let clone_dir = match tempfile::TempDir::new() {
        Ok(d) => d,
        Err(e) => {
            return MaterializeOutcome::Failed {
                reason: format!("tempdir creation failed: {e}"),
            };
        }
    };
    let clone_path = clone_dir.path().display().to_string();

    if let Err(f) = clone_and_pin(clone_url, base_branch, &clone_path, commit_sha) {
        return f;
    }

    let db_path = root.join("cfdb");
    if let Err(e) = std::fs::create_dir_all(&db_path) {
        return MaterializeOutcome::Failed {
            reason: format!("cfdb db dir create failed at {}: {e}", db_path.display()),
        };
    }

    if let Err(f) = run_cmd_or_fail(
        "cfdb",
        &[
            "extract",
            "--workspace",
            &clone_path,
            "--db",
            &db_path.display().to_string(),
            "--keyspace",
            &slug,
        ],
        "cfdb extract",
    ) {
        return f;
    }

    if let Err(f) = copy_specs_if_present(clone_dir.path(), &root) {
        return f;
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
            slug,
        },
        items,
    }
}

/// Clone `clone_url` at `base_branch`, fetch + check out the exact `commit_sha`,
/// and verify `git rev-parse HEAD` matches before returning. The `--branch`
/// clone lands on the branch tip, which is not guaranteed to equal
/// `commit_sha`; the fetch + checkout + verify sequence ensures cfdb and specs
/// are co-derived from the SHA-pinned tree rather than a drifted tip.
fn clone_and_pin(
    clone_url: &str,
    base_branch: &str,
    clone_path: &str,
    commit_sha: &CommitSha,
) -> Result<(), MaterializeOutcome> {
    run_cmd_or_fail(
        "git",
        &[
            "clone",
            "--depth",
            "1",
            "--branch",
            base_branch,
            clone_url,
            clone_path,
        ],
        "git clone",
    )?;
    run_cmd_or_fail(
        "git",
        &[
            "-C",
            clone_path,
            "fetch",
            "--depth",
            "1",
            "origin",
            commit_sha.as_str(),
        ],
        &format!("git fetch {}", commit_sha.as_str()),
    )?;
    run_cmd_or_fail(
        "git",
        &["-C", clone_path, "checkout", commit_sha.as_str()],
        &format!("git checkout {}", commit_sha.as_str()),
    )?;
    verify_head_sha(clone_path, commit_sha)?;
    Ok(())
}

/// Run an external command, mapping spawn failures and non-zero exits to a
/// [`MaterializeOutcome::Failed`]. Returns the [`std::process::Output`] on
/// success so callers that need stdout (e.g. `git rev-parse HEAD`) can read
/// it.
///
/// `op_label` is the human-readable operation name embedded in error messages
/// (e.g. `"git clone"`, `"cfdb extract"`).
fn run_cmd_or_fail(
    cmd: &str,
    args: &[&str],
    op_label: &str,
) -> Result<std::process::Output, MaterializeOutcome> {
    match Command::new(cmd).args(args).output() {
        Err(e) => Err(MaterializeOutcome::Failed {
            reason: format!("{op_label} spawn failed: {e}"),
        }),
        Ok(out) if !out.status.success() => {
            let stderr = String::from_utf8_lossy(&out.stderr);
            Err(MaterializeOutcome::Failed {
                reason: format!("{op_label} failed: {}", stderr.trim()),
            })
        }
        Ok(out) => Ok(out),
    }
}

/// Return [`MaterializeOutcome::Cached`] if the `done` marker at `marker_path`
/// already holds `commit_sha`. Returns `None` if the marker is absent or holds
/// a different SHA — caller proceeds with a fresh materialization.
fn check_cached(
    marker_path: &Path,
    commit_sha: &CommitSha,
    root: &Path,
    slug: &str,
) -> Option<MaterializeOutcome> {
    let existing = std::fs::read_to_string(marker_path).ok()?;
    (existing.trim_end_matches('\n') == commit_sha.as_str()).then(|| MaterializeOutcome::Cached {
        materialization: Materialization {
            commit_sha: commit_sha.clone(),
            root: root.to_path_buf(),
            slug: slug.to_string(),
        },
    })
}

/// Verify that `git rev-parse HEAD` in `clone_path` matches `commit_sha`. A
/// mismatch means the clone drifted from the requested SHA; fail loudly so
/// the caller never caches drifted content under a SHA it does not match.
fn verify_head_sha(clone_path: &str, commit_sha: &CommitSha) -> Result<(), MaterializeOutcome> {
    let out = run_cmd_or_fail(
        "git",
        &["-C", clone_path, "rev-parse", "HEAD"],
        "git rev-parse HEAD",
    )?;
    let head_sha = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if head_sha == commit_sha.as_str() {
        Ok(())
    } else {
        Err(MaterializeOutcome::Failed {
            reason: format!(
                "materialized HEAD {head_sha} does not match requested commit_sha {}",
                commit_sha.as_str()
            ),
        })
    }
}

/// Copy `<clone_dir>/specs/concepts` to `<root>/specs/concepts` if present.
/// The directory is optional — repos without a `specs/concepts/` tree skip
/// silently.
fn copy_specs_if_present(clone_dir: &Path, root: &Path) -> Result<(), MaterializeOutcome> {
    let specs_src = clone_dir.join("specs/concepts");
    if !specs_src.is_dir() {
        return Ok(());
    }
    let specs_dst = root.join("specs").join("concepts");
    copy_dir_recursive(&specs_src, &specs_dst).map_err(|e| MaterializeOutcome::Failed {
        reason: format!(
            "specs copy failed from {} to {}: {e}",
            specs_src.display(),
            specs_dst.display()
        ),
    })
}

/// Materialize the per-`(slug, sha)` workspace snapshot a brief's contract
/// resolution depends on.
///
/// Derives `workspace_root` from `cfg`, resolves the cache root, picks the
/// forge host (brief payload first, `cfg.forge.default_host` fallback —
/// substrate gap #588), then runs `intake_validation::resolve_commit_sha`
/// and `crate::materialization::materialize` inside a single
/// `tokio::task::spawn_blocking` so the network and git subprocess work
/// stays off the async executor.
///
/// Returns `None` on every degraded path (no forge host configured,
/// `resolve_commit_sha` failure, `materialize` failure, join failure).
/// `None` is non-fatal: anchor resolution downstream degrades to `NotFound`
/// and the existing intake-reject path handles it. All failures are logged
/// via `tracing::warn!` with byte-identical messages to the pre-extraction
/// inline block.
///
/// Crate-private so the in-crate carve-out tests can drive the helper
/// directly; `pub(crate)` matches the W11A/W11B/W12A precedent for daemon
/// phase extractions per #968 §1.
pub(crate) async fn materialize_for_brief(
    brief: &Brief,
    cfg: &orchestrator_infra::Config,
    target_repo: &TargetRepo,
) -> Option<Materialization> {
    let workspace_root = crate::daemon::default_work_root(cfg);
    let cache_root = cfg.materialization.resolve_cache_root(&workspace_root);
    // Materialize the per-(slug, sha) snapshot before resolution.
    // materialize() is idempotent (cache hit on the (slug, commit_sha)
    // `done` marker). A cache miss clones target_repo at the resolved
    // SHA + runs cfdb extract + copies specs into the snapshot root.
    // Failure to materialize is logged but does NOT abort intake:
    // materialization stays None and anchor resolution degrades to the
    // intake-reject path below.
    let target_repo_str = target_repo.to_string();
    // Substrate gap #588: prefer brief.payload.forge_host,
    // fall back to cfg.forge.default_host. No placeholder —
    // when neither is set we skip the extract step entirely
    // (still non-fatal; anchor resolution will degrade to
    // NotFound and the existing intake-reject path handles
    // it) rather than constructing a clone URL against a
    // non-routable sentinel host.
    let forge_host_opt = brief
        .payload
        .get("forge_host")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| cfg.forge.default_host.clone());
    if let Some(forge_host) = forge_host_opt {
        let clone_url = target_repo.clone_url(&forge_host);
        // F1/F3 — resolve base_branch to a concrete CommitSha
        // via `git ls-remote` (no clone) so the cache key is
        // an immutable SHA, not the mutable branch name.
        // base_branch stays the ref string used to pin the
        // clone (`git clone --branch`). Both `git ls-remote`
        // and the clone block on a subprocess + network, so
        // resolve + extract run together inside a single
        // spawn_blocking closure, off the async executor.
        let base_branch = brief
            .payload
            .get("base_branch")
            .and_then(|v| v.as_str())
            .unwrap_or("develop")
            .to_string();
        let materialize_outcome = tokio::task::spawn_blocking({
            let target_repo = target_repo_str.clone();
            let base_branch = base_branch.clone();
            let cache_root = cache_root.clone();
            move || -> std::result::Result<Materialization, String> {
                let commit_sha = intake_validation::resolve_commit_sha(&clone_url, &base_branch)?;
                match materialize(
                    &target_repo,
                    &base_branch,
                    &clone_url,
                    &commit_sha,
                    &cache_root,
                ) {
                    MaterializeOutcome::Cached { materialization }
                    | MaterializeOutcome::Materialized {
                        materialization, ..
                    } => Ok(materialization),
                    MaterializeOutcome::Failed { reason } => Err(reason),
                }
            }
        })
        .await;
        match materialize_outcome {
            Ok(Ok(m)) => {
                tracing::info!(brief = %brief.id, target_repo = %target_repo_str, commit_sha = %m.commit_sha.as_str(), "materialize: ok");
                Some(m)
            }
            Ok(Err(reason)) => {
                tracing::warn!(brief = %brief.id, target_repo = %target_repo_str, reason = %reason, "materialize: failed (degraded; resolution may NotFound)");
                None
            }
            Err(e) => {
                tracing::warn!(brief = %brief.id, error = %e, "materialize join failed");
                None
            }
        }
    } else {
        tracing::warn!(
            brief = %brief.id,
            target_repo = %target_repo_str,
            "materialize skipped: forge_host unset on brief and in cfg (degraded; resolution may NotFound)"
        );
        None
    }
}
