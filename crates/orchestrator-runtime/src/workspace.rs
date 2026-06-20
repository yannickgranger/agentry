//! Per-brief host workspace — a scratch directory allocated at brief dispatch,
//! bind-mounted into each role that declares a `workspace_mount`, torn down
//! on `Shipped` (retained on failure for audit).
//!
//! When the brief names a `(repo_url, base_branch)`, the workspace is a
//! `git worktree` off a shared bare clone at `<root>/.clones/<org>/<repo>/`.
//! The first brief against a given repo creates the bare clone via
//! `git clone --bare`; subsequent briefs `git fetch --prune` it and add a
//! fresh worktree. When no repo is named (probe roles: echo, naughty, etc.),
//! the workspace falls back to an empty scratch dir — preserving legacy
//! semantics.
//!
//! The root defaults to the value of the `XDG_DATA_HOME` env var joined with
//! `/agentry/work`, falling back to `HOME` joined with `/.local/share/agentry/work`
//! when `XDG_DATA_HOME` is unset. The daemon initializes the process-wide root at
//! boot via `BriefWorkspace::init(cfg.workspace.workspace_root)`;
//! overridable at the operator level via `AGENTRY_WORKSPACE__WORKSPACE_ROOT`.

use orchestrator_infra::{Error, Result};
use orchestrator_types::BriefId;
// The `BriefWorkspace` data struct lives in the kernel (RFC-provisioning §11 P3)
// so the provisioning adapter can hold it without depending on this crate.
// Re-exported so `crate::workspace::BriefWorkspace` keeps resolving; the
// allocation logic + the `WORKSPACE_ROOT` static stay here as free functions.
pub use orchestrator_types::{BriefWorkspace, GitWorkspace};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex, OnceLock, RwLock};
use tokio::sync::Mutex as TokioMutex;

/// Default host root — used when WORKSPACE_ROOT static is uninitialised.
fn default_root() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        return PathBuf::from(xdg).join("agentry").join("work");
    }
    // Deliberate /tmp fallback: default_root() returns PathBuf, not Result,
    // and its callers (BriefWorkspace::root) have no Result in scope. The
    // /tmp path is the intended degraded-mode behaviour when neither
    // XDG_DATA_HOME nor HOME is set; the daemon always initialises
    // WORKSPACE_ROOT at boot via BriefWorkspace::init, so this path is only
    // reached in pathological environments.
    let home = std::env::var("HOME").unwrap_or_else(|_| {
        tracing::error!(
            fallback = "/tmp",
            "neither XDG_DATA_HOME nor HOME is set; workspace root defaults to /tmp/.local/share/agentry/work"
        );
        "/tmp".to_string()
    });
    PathBuf::from(home)
        .join(".local")
        .join("share")
        .join("agentry")
        .join("work")
}

static WORKSPACE_ROOT: RwLock<Option<PathBuf>> = RwLock::new(None);

/// Per-bare-clone async lock registry.
///
/// Concurrent `allocate` calls against the SAME bare clone race on
/// `git fetch --prune` and `git worktree add ... <base_branch>`: a fetch
/// can leave `refs/heads/<base>` transiently unborn while another worktree-add
/// resolves it, producing a worktree with unborn HEAD whose first commit is
/// orphaned (no parent). PRs from such worktrees are rejected by the forge
/// with "fatal: refusing to merge unrelated histories" — observed in A7v3
/// (PR #61) and A7v4 (PR #68).
///
/// The lock serializes the (fetch + worktree add) window per bare-clone path.
/// Allocations against DIFFERENT repos still run concurrently because each
/// has its own lock.
fn bare_clone_locks() -> &'static StdMutex<HashMap<PathBuf, Arc<TokioMutex<()>>>> {
    static LOCKS: OnceLock<StdMutex<HashMap<PathBuf, Arc<TokioMutex<()>>>>> = OnceLock::new();
    LOCKS.get_or_init(|| StdMutex::new(HashMap::new()))
}

fn lock_for_bare(bare: &Path) -> Arc<TokioMutex<()>> {
    let mut guard = bare_clone_locks().lock().unwrap_or_else(|poison| {
        tracing::warn!(lock = "bare_clone_locks", "recovering from poisoned mutex");
        poison.into_inner()
    });
    Arc::clone(
        guard
            .entry(bare.to_path_buf())
            .or_insert_with(|| Arc::new(TokioMutex::new(()))),
    )
}

/// Initialize the process-wide workspace root. Called by the daemon at
/// boot from `cfg.workspace.workspace_root`. Subsequent calls reset
/// the root (last write wins).
pub fn init(root: PathBuf) {
    *WORKSPACE_ROOT.write().unwrap_or_else(|poison| {
        tracing::warn!(
            lock = "WORKSPACE_ROOT",
            "recovering from poisoned workspace-root lock"
        );
        poison.into_inner()
    }) = Some(root);
}

/// Reset the process-wide workspace root. Test-only; NEVER call from
/// production code. Required as `pub` (not `#[cfg(test)]`) because the
/// peer tests/ integration-test crate cannot see test-gated items.
pub fn reset_for_test() {
    *WORKSPACE_ROOT.write().unwrap_or_else(|poison| {
        tracing::warn!(
            lock = "WORKSPACE_ROOT",
            "recovering from poisoned workspace-root lock"
        );
        poison.into_inner()
    }) = None;
}

/// Root under which all per-brief workspaces live for this process.
/// Reads the process-wide WORKSPACE_ROOT (set by `init`); falls back
/// to `default_root()` if uninitialized.
#[must_use]
pub fn root() -> PathBuf {
    WORKSPACE_ROOT
        .read()
        .unwrap_or_else(|poison| {
            tracing::warn!(
                lock = "WORKSPACE_ROOT",
                "recovering from poisoned workspace-root lock"
            );
            poison.into_inner()
        })
        .clone()
        .unwrap_or_else(default_root)
}

/// Whether the daemon should remove a brief's workspace on termination, or
/// preserve it on disk for forensics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminationDisposition {
    TearDown,
    Preserve,
}

/// Map a verdict string (the same form persisted to `agentry:verdicts`) onto
/// the host-side teardown disposition for the brief's workspace.
///
/// Default is `Preserve`: any verdict not recognized as cleanly shipped (or
/// review-blocked, where the diff already lives in the forge as a PR) keeps
/// the workspace on disk so an operator can inspect the failure with
/// `agentry-workspace path <brief_id>`.
#[must_use]
pub fn disposition_for(verdict_str: &str) -> TerminationDisposition {
    match verdict_str {
        "shipped" => TerminationDisposition::TearDown,
        v if v.starts_with("review-blocked") => TerminationDisposition::TearDown,
        _ => TerminationDisposition::Preserve,
    }
}

/// Derive `<org>/<repo>` from a repo URL: take the trailing two non-empty
/// path components and strip a `.git` suffix from the final one. Examples:
/// `https://forge.example/org/name.git` → `("org", "name")`,
/// `https://forge.example/yg/agentry`   → `("yg", "agentry")`.
fn derive_org_repo(repo_url: &str) -> Result<(String, String)> {
    // Strip query/fragment if present.
    let trimmed = repo_url
        .split(['?', '#'])
        .next()
        .unwrap_or(repo_url)
        .trim_end_matches('/');
    let parts: Vec<&str> = trimmed.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() < 2 {
        return Err(Error::Config(format!(
            "cannot derive org/repo from repo_url {repo_url}"
        )));
    }
    let org = parts[parts.len() - 2].to_string();
    let mut repo = parts[parts.len() - 1].to_string();
    if let Some(stripped) = repo.strip_suffix(".git") {
        repo = stripped.to_string();
    }
    if org.is_empty() || repo.is_empty() {
        return Err(Error::Config(format!(
            "cannot derive org/repo from repo_url {repo_url}"
        )));
    }
    Ok((org, repo))
}

/// Ensure a bare clone exists for `repo_url` at `<root>/.clones/<org>/<repo>/`.
/// If the bare clone is missing, `git clone --bare` creates it. If it exists,
/// `git fetch --prune` refreshes it. Returns the bare-clone path.
///
/// Derives `<org>/<repo>` from the URL's trailing two path components,
/// stripping a trailing `.git` if present. Example: a `repo_url` of
/// `https://.../yg/agentry.git` yields `<root>/.clones/yg/agentry/`.
pub async fn ensure_bare_clone(repo_url: &str, root: &Path) -> Result<PathBuf> {
    let (org, repo) = derive_org_repo(repo_url)?;
    let bare = root.join(".clones").join(&org).join(&repo);

    // Bare-clone marker: `HEAD` exists in any populated bare repo.
    let already_cloned = tokio::fs::metadata(bare.join("HEAD")).await.is_ok();

    if already_cloned {
        git_fetch_bare(&bare).await?;
    } else {
        git_clone_bare_init(repo_url, &bare).await?;
    }

    Ok(bare)
}

/// Refresh an existing bare clone via `git fetch` (no `--prune`).
///
/// CRITICAL: do NOT pass `--prune`. The fetch refspec set on
/// `git clone --bare` is `+refs/heads/*:refs/heads/*` (mirror).
/// With `--prune`, git deletes any local `refs/heads/*` not present
/// on upstream — including the per-brief `auto/<brief_id>` branches
/// that prior allocations created via `git worktree add -b`. That
/// leaves their worktrees with unborn HEAD → coder produces an
/// orphan commit → forge merge fails with "refusing to merge
/// unrelated histories" (observed A7v3 PR #61, A7v4 PR #68).
///
/// Without `--prune`, locally-created auto/* refs survive across
/// fetches. Stale upstream-deleted branches accumulate harmlessly
/// (they take space but don't affect correctness).
async fn git_fetch_bare(bare: &Path) -> Result<()> {
    let out = tokio::process::Command::new("git")
        .arg("-c")
        .arg("http.sslVerify=false")
        .arg("-C")
        .arg(bare)
        .arg("fetch")
        .output()
        .await
        .map_err(|e| Error::Config(format!("git fetch: {e}")))?;
    if !out.status.success() {
        return Err(Error::Config(format!(
            "git fetch failed for {}: {}",
            bare.display(),
            String::from_utf8_lossy(&out.stderr)
        )));
    }
    Ok(())
}

/// Create a fresh bare clone at `bare` and set the standard fetch refspec.
///
/// `git clone --bare` in modern git does NOT add a fetch refspec.
/// Without it, subsequent `git fetch --prune` updates only FETCH_HEAD —
/// local refs/heads/* stay frozen, and every brief's
/// `git worktree add -b auto/X <path> develop` forks from stale develop.
/// Set the standard refspec explicitly so fetches keep refs fresh.
async fn git_clone_bare_init(repo_url: &str, bare: &Path) -> Result<()> {
    if let Some(parent) = bare.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(|e| {
            Error::Config(format!(
                "create bare-clone parent {}: {e}",
                parent.display()
            ))
        })?;
    }
    let out = tokio::process::Command::new("git")
        .arg("-c")
        .arg("http.sslVerify=false")
        .arg("clone")
        .arg("--bare")
        .arg(repo_url)
        .arg(bare)
        .output()
        .await
        .map_err(|e| Error::Config(format!("git clone --bare: {e}")))?;
    if !out.status.success() {
        return Err(Error::Config(format!(
            "git clone --bare failed: {}",
            String::from_utf8_lossy(&out.stderr)
        )));
    }
    let out = tokio::process::Command::new("git")
        .arg("-C")
        .arg(bare)
        .arg("config")
        .arg("--add")
        .arg("remote.origin.fetch")
        .arg("+refs/heads/*:refs/heads/*")
        .output()
        .await
        .map_err(|e| Error::Config(format!("git config remote.origin.fetch: {e}")))?;
    if !out.status.success() {
        return Err(Error::Config(format!(
            "git config --add remote.origin.fetch failed: {}",
            String::from_utf8_lossy(&out.stderr)
        )));
    }
    Ok(())
}

/// The deterministic host path for a brief's workspace under `root`. Projects
/// the `<root>/briefs/<brief_id>` host path from the kernel's single source of
/// truth ([`BriefWorkspace::for_brief_in`]) so this crate never re-spells the
/// formula.
fn brief_host_path(root: &Path, brief_id: &BriefId) -> PathBuf {
    BriefWorkspace::for_brief_in(root, brief_id).host_path
}

/// The deterministic recon-scratch host path for a brief under `root`: a
/// sibling of [`brief_host_path`] at `<root>/briefs/<brief_id>.recon`. Projects
/// the scratch path from the kernel's single source of truth
/// ([`BriefWorkspace::for_brief_in`]); re-derives identically for the same
/// brief id. `pub(crate)` so `lifecycle_driver::cleanup_brief_at` reuses the
/// one formula instead of inlining it — a divergent copy would point the recon
/// and write passes at different scratch dirs.
pub(crate) fn brief_scratch_path(root: &Path, brief_id: &BriefId) -> PathBuf {
    BriefWorkspace::for_brief_in(root, brief_id).scratch_path
}

/// The deterministic [`BriefWorkspace`] for `brief_id` under the process root,
/// computed WITHOUT touching the filesystem or running git — no dir is
/// allocated and no clone is performed. Lets a caller (e.g. the LocalPodman
/// executor adapter) reference an already-allocated workspace by brief id
/// without re-cloning it. Use [`allocate`] / [`allocate_at`] to actually
/// create the workspace on disk.
#[must_use]
pub fn for_brief(brief_id: &BriefId) -> BriefWorkspace {
    BriefWorkspace::for_brief_in(&root(), brief_id)
}

/// Allocate a fresh workspace for this brief under the default root.
/// When `repo` is `Some((url, base))`, the workspace is a git worktree
/// off a shared bare clone, checked out on branch `auto/<brief_id>`.
/// When `repo` is `None`, the legacy empty-scratch-dir path is used.
pub async fn allocate(brief_id: &BriefId, repo: Option<(&str, &str)>) -> Result<BriefWorkspace> {
    allocate_at(brief_id, repo, &root()).await
}

/// `git clone --local --no-hardlinks <bare> <host_path>` with `http.sslVerify=false`.
/// Gives the brief its own independent .git database (no shared object files,
/// no worktree linkage).
async fn git_local_clone(bare: &Path, host_path: &Path) -> Result<()> {
    let clone = tokio::process::Command::new("git")
        .arg("-c")
        .arg("http.sslVerify=false")
        .arg("clone")
        .arg("--local")
        .arg("--no-hardlinks")
        .arg(bare)
        .arg(host_path)
        .output()
        .await
        .map_err(|e| Error::Config(format!("git clone --local: {e}")))?;
    if !clone.status.success() {
        return Err(Error::Config(format!(
            "git clone --local failed: {}",
            String::from_utf8_lossy(&clone.stderr)
        )));
    }
    Ok(())
}

/// `git -C <host_path> remote set-url origin <repo_url>`. Repoints origin from
/// the local bare to the actual forge URL so push goes to the forge, not back
/// to the host bare.
async fn git_set_origin_url(host_path: &Path, repo_url: &str) -> Result<()> {
    let set_url = tokio::process::Command::new("git")
        .arg("-C")
        .arg(host_path)
        .args(["remote", "set-url", "origin", repo_url])
        .output()
        .await
        .map_err(|e| Error::Config(format!("git remote set-url: {e}")))?;
    if !set_url.status.success() {
        return Err(Error::Config(format!(
            "git remote set-url failed: {}",
            String::from_utf8_lossy(&set_url.stderr)
        )));
    }
    Ok(())
}

/// `git -C <host_path> checkout -b <branch> origin/<base_branch>`. The
/// full base ref string is constructed inside the helper.
async fn git_checkout_branch(host_path: &Path, branch: &str, base_branch: &str) -> Result<()> {
    let checkout = tokio::process::Command::new("git")
        .arg("-C")
        .arg(host_path)
        .args(["checkout", "-b", branch, &format!("origin/{base_branch}")])
        .output()
        .await
        .map_err(|e| Error::Config(format!("git checkout -b: {e}")))?;
    if !checkout.status.success() {
        return Err(Error::Config(format!(
            "git checkout -b {branch} from origin/{base_branch} failed: {}",
            String::from_utf8_lossy(&checkout.stderr)
        )));
    }
    Ok(())
}

/// Defense-in-depth: verify HEAD points at a real commit. If the checkout
/// silently produced an unborn HEAD (base_branch misspelled or unreachable
/// in the cloned base), reject the allocation here rather than letting the
/// coder commit an orphan that fails to merge later. On failure, removes
/// the cloned `host_path` before returning.
async fn git_verify_born_head(host_path: &Path, bare: &Path, base_branch: &str) -> Result<()> {
    let head_check = tokio::process::Command::new("git")
        .arg("-C")
        .arg(host_path)
        .arg("rev-parse")
        .arg("--verify")
        .arg("HEAD")
        .output()
        .await
        .map_err(|e| Error::Config(format!("git rev-parse HEAD: {e}")))?;
    if !head_check.status.success()
        || String::from_utf8_lossy(&head_check.stdout)
            .trim()
            .is_empty()
    {
        // No worktree linkage to clean up — just remove the cloned dir.
        let _ = tokio::fs::remove_dir_all(host_path).await;
        return Err(Error::Config(format!(
            "HEAD is unborn after checkout (base_branch={base_branch} \
             likely unreachable in bare clone {}); refusing to allocate",
            bare.display()
        )));
    }
    Ok(())
}

/// Allocate under an explicit root. Useful for tests that must not share the
/// process-wide env var.
pub async fn allocate_at(
    brief_id: &BriefId,
    repo: Option<(&str, &str)>,
    root: &Path,
) -> Result<BriefWorkspace> {
    let host_path = brief_host_path(root, brief_id);
    let scratch_path = brief_scratch_path(root, brief_id);
    // Per-brief recon scratch (#1501): a sibling of host_path, bound `:rw`
    // into both coder passes at `/recon`. Allocated alongside the workspace
    // so the recon pass can write its ReconDecision before the write pass.
    allocate_recon_scratch(&scratch_path).await?;
    let Some((repo_url, base_branch)) = repo else {
        allocate_scratch_workspace(&host_path).await?;
        return Ok(BriefWorkspace {
            brief_id: brief_id.clone(),
            host_path,
            scratch_path,
            // A probe-role scratch dir names no repo — declared `HostBind`
            // (podman-local), never a `GitClone`.
            git: None,
        });
    };
    allocate_repo_workspace(
        brief_id,
        repo_url,
        base_branch,
        root,
        &host_path,
        &scratch_path,
    )
    .await
}

/// Legacy probe-role workspace: an empty scratch dir at `host_path` for briefs
/// that don't name a repo (echo, naughty, etc.).
async fn allocate_scratch_workspace(host_path: &Path) -> Result<()> {
    tokio::fs::create_dir_all(host_path)
        .await
        .map_err(|e| Error::Config(format!("workspace allocate {}: {e}", host_path.display())))?;
    Ok(())
}

/// Per-brief recon scratch dir (#1501): create the writable `/recon` host dir
/// alongside the workspace. Idempotent via `create_dir_all` — re-allocation on
/// a brief resume reuses the same host dir, so the recon pass's ReconDecision
/// survives into the write pass on the same dispatch.
async fn allocate_recon_scratch(scratch_path: &Path) -> Result<()> {
    tokio::fs::create_dir_all(scratch_path).await.map_err(|e| {
        Error::Config(format!(
            "recon scratch allocate {}: {e}",
            scratch_path.display()
        ))
    })?;
    Ok(())
}

/// Allocate a git-backed workspace for a brief naming `(repo_url, base_branch)`.
///
/// Returns `Some(ws)` when the existing worktree is REUSED (resume path with
/// in-progress commits, #710). Returns `None` when the workspace was freshly
/// cloned in place at `host_path`; the caller assembles the `BriefWorkspace`
/// from `host_path` and the brief id in that case.
async fn allocate_repo_workspace(
    brief_id: &BriefId,
    repo_url: &str,
    base_branch: &str,
    root: &Path,
    host_path: &Path,
    scratch_path: &Path,
) -> Result<BriefWorkspace> {
    let (org, repo_name) = derive_org_repo(repo_url)?;
    let bare_path = root.join(".clones").join(&org).join(&repo_name);

    // Fast-path resume check runs BEFORE the per-bare-clone lock. The check
    // examines per-brief host_path (derived from brief_id), so concurrent
    // briefs on the same bare clone operate on disjoint host_paths — no race
    // is possible here. Holding the lock during this check would unnecessarily
    // serialise concurrent briefs while git ops are pending.
    //
    // #710: if the worktree already exists AND carries in-progress commits
    // (on `auto/<brief>` with HEAD ahead of `origin/<base>`), REUSE it
    // instead of remove+reclone. A coder's disagreement-park commit
    // (`commit_disagreement_work`) is local to this worktree and unpushed
    // until the shipper runs post-accept; the daemon re-allocates on the
    // operator-decision resume, and a remove+reclone here would discard
    // that commit, leaving reviewer-claude downstream reading an empty
    // `origin/<base>...HEAD` and aborting `cause: empty_diff`. Reuse also
    // covers the `daemon_resume::reattach_brief` path after a daemon
    // restart mid-park.
    if host_path.exists() && worktree_has_unpushed_work(host_path, brief_id, base_branch).await {
        tracing::info!(
            path = %host_path.display(),
            "reusing brief worktree with in-progress commits (resume) — not re-cloning"
        );
        return build_repo_workspace(brief_id, host_path, scratch_path, repo_url, base_branch)
            .await;
    }

    // The per-bare-clone lock guards only bare-repo-mutating ops
    // (ensure_bare_clone) and worktree-creation (clone_and_checkout_brief).
    // This serialises concurrent `git fetch` + `git worktree add` against the
    // same bare repo, eliminating the orphan-commit race observed in A7v3/A7v4.
    // The A7v3/A7v4 race fix is fully preserved: fetch+worktree-add remain
    // serialised inside this critical section. Different repos still run
    // concurrently (lock is keyed on bare_path).
    let lock = lock_for_bare(&bare_path);
    let _guard = lock.lock().await;

    let bare = ensure_bare_clone(repo_url, root).await?;
    debug_assert_eq!(bare, bare_path, "ensure_bare_clone path drift");
    clone_and_checkout_brief(brief_id, repo_url, base_branch, &bare, host_path).await?;
    build_repo_workspace(brief_id, host_path, scratch_path, repo_url, base_branch).await
}

/// Assemble a repo-backed [`BriefWorkspace`], capturing the worktree's checked-out
/// commit as the declared [`GitWorkspace`] `sha`. Shared by the fresh-clone and
/// resume (worktree-reuse) paths so both carry the same git identity the daemon
/// composition root declares as a portable `VolumeSource::GitClone`.
async fn build_repo_workspace(
    brief_id: &BriefId,
    host_path: &Path,
    scratch_path: &Path,
    repo_url: &str,
    base_branch: &str,
) -> Result<BriefWorkspace> {
    let sha = capture_worktree_head(host_path).await?;
    Ok(BriefWorkspace {
        brief_id: brief_id.clone(),
        host_path: host_path.to_path_buf(),
        scratch_path: scratch_path.to_path_buf(),
        git: Some(GitWorkspace {
            target_repo: repo_url.to_string(),
            branch: base_branch.to_string(),
            sha,
        }),
    })
}

/// Capture the worktree's checked-out commit (`git rev-parse HEAD`) — the `sha`
/// of the declared `GitClone` workspace source. A populated worktree always has
/// a born HEAD (the fresh path verifies it via `git_verify_born_head`), so a
/// missing one is corruption and surfaces loudly.
async fn capture_worktree_head(host_path: &Path) -> Result<String> {
    git_capture(host_path, &["rev-parse", "HEAD"])
        .await
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            Error::Config(format!(
                "git rev-parse HEAD in {} produced no commit",
                host_path.display()
            ))
        })
}

/// Fresh-clone path: remove any stale leftover dir, ensure parent exists, then
/// `git clone --local`, repoint origin to the forge URL, check out
/// `auto/<brief_id>` from `origin/<base_branch>`, and verify HEAD is born.
async fn clone_and_checkout_brief(
    brief_id: &BriefId,
    repo_url: &str,
    base_branch: &str,
    bare: &Path,
    host_path: &Path,
) -> Result<()> {
    // Existing dir WITHOUT resumable work (stale leftover from a crashed
    // brief, a never-committed worktree, or a foreign-branch checkout):
    // remove it first so the fresh clone doesn't conflict.
    if host_path.exists() {
        tokio::fs::remove_dir_all(host_path).await.map_err(|e| {
            Error::Config(format!("workspace pre-clean {}: {e}", host_path.display()))
        })?;
    }
    if let Some(parent) = host_path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| Error::Config(format!("workspace parent {}: {e}", parent.display())))?;
    }
    git_local_clone(bare, host_path).await?;
    git_set_origin_url(host_path, repo_url).await?;
    let branch = orchestrator_types::brief::auto_branch(&brief_id.0);
    git_checkout_branch(host_path, &branch, base_branch).await?;
    git_verify_born_head(host_path, bare, base_branch).await?;
    Ok(())
}

/// True when `host_path` is a brief worktree to RESUME rather than recreate:
/// a git repo on branch `auto/<brief_id>` whose HEAD carries at least one
/// commit beyond `origin/<base_branch>`. That commit is the coder's
/// disagreement-park work (`commit_disagreement_work`), local and unpushed —
/// recreating the worktree would discard it (#710).
///
/// Returns false (→ recreate) for a non-repo dir, a detached or foreign-branch
/// checkout, or a worktree with nothing ahead of base. None of those carry
/// work worth preserving, and a clean reclone is the right base for a fresh
/// attempt.
async fn worktree_has_unpushed_work(
    host_path: &Path,
    brief_id: &BriefId,
    base_branch: &str,
) -> bool {
    if !host_path.join(".git").exists() {
        return false;
    }
    let expected_branch = orchestrator_types::brief::auto_branch(&brief_id.0);
    let on_expected_branch = git_capture(host_path, &["rev-parse", "--abbrev-ref", "HEAD"])
        .await
        .is_some_and(|b| b.trim() == expected_branch);
    if !on_expected_branch {
        return false;
    }
    git_capture(
        host_path,
        &[
            "rev-list",
            "--count",
            &format!("origin/{base_branch}..HEAD"),
        ],
    )
    .await
    .and_then(|s| s.trim().parse::<u64>().ok())
    .is_some_and(|ahead| ahead > 0)
}

/// Reset the brief workspace to the last committed state by discarding all
/// uncommitted changes (INV-CoderDeathConsumesRetry,
/// `specs/concepts/brief_retry_budget.md ## RetryBudget`). Runs
/// `git checkout -- .` (discard staged + unstaged tracked changes) then
/// `git clean -fd` (remove untracked files/dirs). Probe-role workspaces have
/// no `.git` dir — checked first and returned early. Callers log WARN on
/// error and proceed to retry without propagating.
pub async fn reset_uncommitted(ws: &BriefWorkspace) -> Result<()> {
    let host_path = &ws.host_path;
    if !host_path.join(".git").exists() {
        return Ok(());
    }
    let checkout = tokio::process::Command::new("git")
        .arg("-C")
        .arg(host_path)
        .args(["checkout", "--", "."])
        .output()
        .await
        .map_err(|e| Error::Config(format!("workspace reset: git checkout -- . spawn: {e}")))?;
    if !checkout.status.success() {
        return Err(Error::Config(format!(
            "workspace reset: git checkout -- . failed in {}: {}",
            host_path.display(),
            String::from_utf8_lossy(&checkout.stderr)
        )));
    }
    let clean = tokio::process::Command::new("git")
        .arg("-C")
        .arg(host_path)
        .args(["clean", "-fd"])
        .output()
        .await
        .map_err(|e| Error::Config(format!("workspace reset: git clean -fd spawn: {e}")))?;
    if !clean.status.success() {
        return Err(Error::Config(format!(
            "workspace reset: git clean -fd failed in {}: {}",
            host_path.display(),
            String::from_utf8_lossy(&clean.stderr)
        )));
    }
    Ok(())
}

/// `git -C <host_path> <args>` → trimmed-on-read stdout when the command
/// exits 0, `None` on spawn error or non-zero exit. Read-only probe helper for
/// [`worktree_has_unpushed_work`].
async fn git_capture(host_path: &Path, args: &[&str]) -> Option<String> {
    let out = tokio::process::Command::new("git")
        .arg("-C")
        .arg(host_path)
        .args(args)
        .output()
        .await
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Destroy a workspace (and its recon scratch dir, #1501) iff `disposition`
/// is `TearDown`; on `Preserve`, log the retained path and return `Ok(())`
/// without touching either dir — the recon scratch is preserved alongside
/// the workspace for forensics, mirroring `host_path`. The daemon derives the
/// disposition from the brief's verdict string via [`disposition_for`].
pub async fn destroy_with_disposition(
    ws: &BriefWorkspace,
    disposition: TerminationDisposition,
) -> Result<()> {
    match disposition {
        TerminationDisposition::TearDown => destroy(ws).await,
        TerminationDisposition::Preserve => {
            detach_worktree_branch(ws).await.unwrap_or_else(|e| {
                tracing::warn!(
                    workspace = %ws.host_path.display(),
                    error = %e,
                    "failed to detach worktree branch — subsequent fetches may collide"
                );
            });
            tracing::info!(
                "workspace preserved for forensics (worktree branch detached): {}",
                ws.host_path.display()
            );
            Ok(())
        }
    }
}

/// On `Preserve`, detach the worktree from its branch ref so subsequent
/// `git fetch` operations into the bare clone don't collide with
/// `refs/heads/auto/<brief_id>` checked out in the preserved worktree.
async fn detach_worktree_branch(ws: &BriefWorkspace) -> Result<()> {
    let out = tokio::process::Command::new("git")
        .arg("-C")
        .arg(&ws.host_path)
        .args(["checkout", "--detach", "HEAD"])
        .output()
        .await
        .map_err(|e| Error::Config(format!("git checkout --detach HEAD spawn: {e}")))?;
    if !out.status.success() {
        return Err(Error::Config(format!(
            "git checkout --detach HEAD in {} failed: {}",
            ws.host_path.display(),
            String::from_utf8_lossy(&out.stderr)
        )));
    }
    Ok(())
}

/// Filesystem record for one preserved per-brief workspace dir.
///
/// Produced by [`scan_workspaces`] and consumed by `agentry-workspace list/gc`.
#[derive(Debug, Clone)]
pub struct WorkspaceEntry {
    pub brief_id: String,
    pub path: PathBuf,
    pub age: std::time::Duration,
    pub disk_usage_bytes: u64,
    pub branch: Option<String>,
}

/// Walk `<root>/briefs/` and return one [`WorkspaceEntry`] per immediate
/// subdir, skipping `<brief_id>.recon` scratch siblings (#1501). Errors
/// reading any individual entry are skipped (the operator can re-run if a
/// transient ENOENT bites a single dir). Returns an empty Vec if the briefs
/// dir does not exist.
pub fn scan_workspaces(root: &Path) -> Vec<WorkspaceEntry> {
    let briefs_dir = root.join("briefs");
    let Ok(read) = std::fs::read_dir(&briefs_dir) else {
        return Vec::new();
    };
    let now = std::time::SystemTime::now();
    let mut out = Vec::new();
    for entry in read.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_dir() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        // Skip per-brief recon scratch siblings (#1501): `<brief_id>.recon`
        // is the writable `/recon` mount, not a workspace. It's torn down
        // together with its workspace via `destroy`; the operator-facing
        // list/gc surface must not treat it as a standalone brief workspace.
        if name.ends_with(".recon") {
            continue;
        }
        let age = meta
            .modified()
            .ok()
            .and_then(|m| now.duration_since(m).ok())
            .unwrap_or(std::time::Duration::ZERO);
        out.push(WorkspaceEntry {
            brief_id: name.to_string(),
            path: path.clone(),
            age,
            disk_usage_bytes: dir_size(&path),
            branch: read_worktree_branch(&path),
        });
    }
    out.sort_by(|a, b| a.brief_id.cmp(&b.brief_id));
    out
}

/// Classify one directory entry for the `dir_size` traversal.
///
/// Returns `(bytes_to_add, subdir_to_push)` — the file size to add to the
/// running total (0 for non-regular files and on metadata error), and the
/// subdirectory path to push onto the traversal stack (if any). Symlinks are
/// skipped so the byte-count reflects only real storage.
fn dir_size_entry(entry: &std::fs::DirEntry) -> (u64, Option<PathBuf>) {
    let Ok(ft) = entry.file_type() else {
        return (0, None);
    };
    if ft.is_symlink() {
        return (0, None);
    }
    if ft.is_dir() {
        return (0, Some(entry.path()));
    }
    if ft.is_file() {
        let bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
        return (bytes, None);
    }
    (0, None)
}

/// Recursive byte-sum of every regular file under `dir`. Returns 0 on missing
/// dir or permission denied — the operator-facing column is best-effort.
fn dir_size(dir: &Path) -> u64 {
    let mut total: u64 = 0;
    let mut stack: Vec<PathBuf> = vec![dir.to_path_buf()];
    while let Some(p) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&p) else {
            continue;
        };
        for entry in read.flatten() {
            let (bytes, subdir) = dir_size_entry(&entry);
            total = total.saturating_add(bytes);
            if let Some(d) = subdir {
                stack.push(d);
            }
        }
    }
    total
}

/// Worktree's `.git` is a file containing `gitdir: <bare>/worktrees/<branch>`;
/// returns the trailing component as the branch hint, or None if absent.
fn read_worktree_branch(workspace: &Path) -> Option<String> {
    let head = workspace.join(".git");
    let raw = std::fs::read_to_string(&head).ok()?;
    let line = raw.lines().next()?;
    let suffix = line.strip_prefix("gitdir:")?.trim();
    let p = Path::new(suffix);
    p.file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.to_string())
}

/// One target of a GC run: a workspace dir plus its scan metadata.
#[derive(Debug, Clone)]
pub struct GcTarget {
    pub entry: WorkspaceEntry,
    pub removed: bool,
}

/// Run a GC pass: scan, filter to entries older than `threshold`, optionally
/// remove. Returns one [`GcTarget`] per matched entry. With `dry_run = true`
/// no dir is touched and `removed` is false on every entry.
pub fn gc_run(root: &Path, threshold: std::time::Duration, dry_run: bool) -> Vec<GcTarget> {
    let mut out = Vec::new();
    for entry in scan_workspaces(root) {
        if entry.age < threshold {
            continue;
        }
        let removed = if dry_run {
            false
        } else {
            let workspace_removed = std::fs::remove_dir_all(&entry.path).is_ok();
            // Also remove the recon scratch sibling (`<path>.recon`, #1501) so
            // an operator GC pass doesn't orphan it. Best-effort; `removed`
            // tracks the workspace dir, matching the disposition-teardown path.
            let mut scratch = entry.path.clone().into_os_string();
            scratch.push(".recon");
            let _ = std::fs::remove_dir_all(PathBuf::from(scratch));
            workspace_removed
        };
        out.push(GcTarget { entry, removed });
    }
    out
}

/// Destroy a workspace AND its recon scratch dir. Safe on nonexistent paths
/// (no-op per path).
///
/// Direct callers tear the workspace down unconditionally. The daemon should
/// route through [`destroy_with_disposition`] so a non-shipping verdict
/// preserves both dirs for audit. The recon scratch (#1501) is torn down
/// together with `host_path` so the brief's terminal cleanup leaves no
/// orphan `<brief_id>.recon` sibling behind.
pub async fn destroy(ws: &BriefWorkspace) -> Result<()> {
    if ws.scratch_path.exists() {
        tokio::fs::remove_dir_all(&ws.scratch_path)
            .await
            .map_err(|e| {
                Error::Config(format!(
                    "recon scratch destroy {}: {e}",
                    ws.scratch_path.display()
                ))
            })?;
    }
    if !ws.host_path.exists() {
        return Ok(()); // idempotent — already gone
    }
    tokio::fs::remove_dir_all(&ws.host_path)
        .await
        .map_err(|e| Error::Config(format!("workspace destroy {}: {e}", ws.host_path.display())))
}

/// Sweep all bare clones within one org directory.
///
/// Iterates the repo subdirs of `org_path`, skips non-dirs and directories
/// that lack a `HEAD` file (not a populated bare clone), and delegates each
/// valid bare clone to [`sweep_one_bare`]. Returns the total deletion count.
/// Errors reading individual entries are skipped, mirroring the per-branch
/// error tolerance in [`sweep_one_bare`].
async fn sweep_org_dir(
    org_path: &Path,
    briefs_dir: &Path,
    open_pr_heads: Option<&HashSet<String>>,
) -> usize {
    let Ok(mut repo_iter) = tokio::fs::read_dir(org_path).await else {
        return 0;
    };
    let mut total = 0;
    while let Ok(Some(repo_entry)) = repo_iter.next_entry().await {
        let bare = repo_entry.path();
        let Ok(meta) = repo_entry.metadata().await else {
            continue;
        };
        if !meta.is_dir() {
            continue;
        }
        // Confirm it's a populated bare clone (has HEAD).
        if tokio::fs::metadata(bare.join("HEAD")).await.is_err() {
            continue;
        }
        total += sweep_one_bare(&bare, briefs_dir, open_pr_heads).await;
    }
    total
}

/// Sweep orphan `auto/*` branches from every bare clone under `<root>/.clones/`.
///
/// A branch is "orphan" iff its corresponding `<root>/briefs/<brief_id>` dir
/// no longer exists on disk AND it does not head an open pull request on the
/// forge. Branches whose worktree IS still present are left alone — a brief
/// may be in flight, or in `Preserve` disposition for forensics.
///
/// `open_pr_heads` is the set of `auto/*` branch names that head an open PR,
/// queried from the forge before the sweep runs
/// (`INV-brief_workspace-orphan-sweep-open-pr-guard`).
/// - `Some(set)` — use the set: branches in it are skipped (they head an open
///   PR and are therefore not orphans regardless of workspace state).
/// - `None` — forge status is unknown (query failed / no credentials); skip
///   ALL remote and local deletes for this sweep run (fail-safe-on-unknown).
///   Deferring costs nothing — the sweep re-runs on every daemon boot.
///
/// Idempotent and safe to run on every daemon boot. Returns the count of
/// branches deleted across all bare clones.
pub async fn sweep_orphan_branches(
    root: &Path,
    open_pr_heads: Option<&HashSet<String>>,
) -> Result<usize> {
    let clones_dir = root.join(".clones");
    let briefs_dir = root.join("briefs");
    let mut total: usize = 0;

    let Ok(mut org_iter) = tokio::fs::read_dir(&clones_dir).await else {
        // No .clones dir yet (fresh root). Nothing to sweep.
        tracing::info!(swept = 0usize, "sweep_orphan_branches: no .clones dir");
        return Ok(0);
    };
    while let Ok(Some(org_entry)) = org_iter.next_entry().await {
        let org_path = org_entry.path();
        let Ok(meta) = org_entry.metadata().await else {
            continue;
        };
        if !meta.is_dir() {
            continue;
        }
        total += sweep_org_dir(&org_path, &briefs_dir, open_pr_heads).await;
    }
    tracing::info!(
        swept = total,
        "sweep_orphan_branches: deleted N orphan auto/* branches"
    );
    Ok(total)
}

/// Decide whether `branch` should be remote-deleted during a sweep.
///
/// Returns `Some(branch)` iff ALL of the following hold:
/// - `branch` starts with `"auto/"` (a fleet-managed branch, per the
///   `auto_branch()` constructor contract in `orchestrator_types::brief`)
/// - `branch` is not a protected base branch (`develop`, `main`, `master`)
///
/// Returns `None` for anything else — protected branches, malformed names,
/// empty strings. The guard is belt-and-suspenders: the sweep only iterates
/// `refs/heads/auto/*` via `for-each-ref`, so callers already see only fleet
/// branches. This function is pure for unit-testability without spawning git.
///
/// The return value is the branch name to pass to `git push origin --delete`.
#[must_use]
pub fn remote_delete_target(branch: &str) -> Option<&str> {
    if branch.is_empty() {
        return None;
    }
    // Protected base branches are never remote-deleteable, regardless of prefix.
    if matches!(branch, "develop" | "main" | "master") {
        return None;
    }
    // Only fleet branches (auto/*) may be swept from the remote.
    if !branch.starts_with("auto/") {
        return None;
    }
    // Reject "auto/" with no brief_id suffix.
    let brief_id = &branch["auto/".len()..];
    if brief_id.is_empty() {
        return None;
    }
    Some(branch)
}

/// Attempt to delete `branch` on the remote named `origin` in `bare`.
///
/// Best-effort: a failed remote delete is logged as `warn` and the sweep
/// continues. The deletion is never retried; the next sweep invocation will
/// retry naturally if the branch persists. A failure here does NOT decrement
/// the local-delete count — the local ref is already gone, so the branch is
/// orphan-clean locally regardless of the remote outcome.
///
/// Uses `tracing::warn!` — never `eprintln!` (banned by the no-eprintln fence).
async fn push_remote_delete(bare: &Path, branch: &str) {
    let result = tokio::process::Command::new("git")
        .arg("-c")
        .arg("http.sslVerify=false")
        .arg("-C")
        .arg(bare)
        .arg("push")
        .arg("origin")
        .arg("--delete")
        .arg(branch)
        .output()
        .await;
    match result {
        Ok(out) if out.status.success() => {
            tracing::info!(
                bare = %bare.display(),
                branch = %branch,
                "remote-deleted orphan auto/* branch from origin"
            );
        }
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr);
            // "remote ref does not exist" is not an error — another sweep
            // instance already deleted it, or the branch was never pushed.
            if stderr.contains("remote ref does not exist") {
                tracing::debug!(
                    bare = %bare.display(),
                    branch = %branch,
                    "remote branch already absent — no remote delete needed"
                );
            } else {
                tracing::warn!(
                    bare = %bare.display(),
                    branch = %branch,
                    stderr = %stderr,
                    "git push origin --delete failed during sweep (best-effort; continuing)"
                );
            }
        }
        Err(e) => {
            tracing::warn!(
                bare = %bare.display(),
                branch = %branch,
                error = %e,
                "git push origin --delete spawn failed during sweep (best-effort; continuing)"
            );
        }
    }
}

/// List all `auto/*` branch names in `bare` via `git for-each-ref`.
///
/// Returns the raw stdout (one branch name per line) on success, or `None`
/// when the command fails to spawn or exits non-zero (both cases are logged as
/// `warn`). The caller iterates the returned string's lines.
async fn list_auto_branches(bare: &Path) -> Option<String> {
    let listing = tokio::process::Command::new("git")
        .arg("-C")
        .arg(bare)
        .arg("for-each-ref")
        .arg("--format=%(refname:short)")
        .arg("refs/heads/auto/")
        .output()
        .await;
    match listing {
        Ok(o) if o.status.success() => Some(String::from_utf8_lossy(&o.stdout).into_owned()),
        Ok(o) => {
            tracing::warn!(
                bare = %bare.display(),
                stderr = %String::from_utf8_lossy(&o.stderr),
                "for-each-ref failed; skipping bare"
            );
            None
        }
        Err(e) => {
            tracing::warn!(
                bare = %bare.display(),
                error = %e,
                "for-each-ref spawn failed; skipping bare"
            );
            None
        }
    }
}

/// Attempt to delete one orphan `auto/*` branch from `bare`, both locally
/// and on the remote (remote delete is best-effort via [`push_remote_delete`]).
///
/// Returns 1 if the local branch was deleted successfully, 0 otherwise.
/// A failed local delete is logged as `warn` (except "not found" / "not a
/// valid object", which are benign races with concurrent sweeps).
async fn delete_orphan_branch(bare: &Path, branch: &str) -> usize {
    let del = tokio::process::Command::new("git")
        .arg("-C")
        .arg(bare)
        .arg("branch")
        .arg("-D")
        .arg(branch)
        .output()
        .await;
    match del {
        Ok(out) if out.status.success() => {
            tracing::debug!(
                bare = %bare.display(),
                branch = %branch,
                "swept orphan auto/* branch"
            );
            // Also delete the remote branch (best-effort). Gate strictly on
            // the `auto/` prefix and protected-branch guard via
            // `remote_delete_target` — belt-and-suspenders even though
            // for-each-ref only yields auto/* refs.
            if let Some(target) = remote_delete_target(branch) {
                push_remote_delete(bare, target).await;
            }
            1
        }
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr);
            if !(stderr.contains("not found") || stderr.contains("not a valid object")) {
                tracing::warn!(
                    bare = %bare.display(),
                    branch = %branch,
                    stderr = %stderr,
                    "branch -D failed during sweep"
                );
            }
            0
        }
        Err(e) => {
            tracing::warn!(
                bare = %bare.display(),
                branch = %branch,
                error = %e,
                "branch -D spawn failed during sweep"
            );
            0
        }
    }
}

/// Worker: sweep one bare clone. Returns the deletion count; per-branch
/// errors are logged and skipped so one bad branch can't abort the sweep.
///
/// `open_pr_heads`: see [`sweep_orphan_branches`] — `None` means defer all
/// deletes (fail-safe-on-unknown); `Some(set)` means skip branches in the set.
async fn sweep_one_bare(
    bare: &Path,
    briefs_dir: &Path,
    open_pr_heads: Option<&HashSet<String>>,
) -> usize {
    // Prune worktree admin entries whose worktree dir is gone (e.g. a legacy
    // brief whose dir was removed by hand). Without this, `git branch -D`
    // refuses to delete a branch still associated with a prunable worktree.
    let _ = tokio::process::Command::new("git")
        .arg("-C")
        .arg(bare)
        .arg("worktree")
        .arg("prune")
        .output()
        .await;

    let Some(stdout) = list_auto_branches(bare).await else {
        return 0;
    };

    let mut deleted: usize = 0;
    for line in stdout.lines() {
        let branch = line.trim();
        let Some(brief_id) = branch.strip_prefix("auto/") else {
            continue;
        };
        if brief_id.is_empty() {
            continue;
        }
        // Worktree still present → in-flight or Preserve disposition. Leave.
        if briefs_dir.join(brief_id).exists() {
            continue;
        }
        // Open-PR guard (INV-brief_workspace-orphan-sweep-open-pr-guard):
        // the terminal-workspace-absent predicate above is necessary but not
        // sufficient. A branch heading an open PR is not an orphan even when
        // its workspace dir is gone — deleting it closes the PR as a side
        // effect.
        // - None  → forge status unknown (query failed); defer this delete.
        // - Some(heads) containing branch → open PR found; defer.
        // Deferring costs nothing: the sweep re-runs every daemon boot.
        match open_pr_heads {
            None => {
                tracing::debug!(
                    branch = %branch,
                    "orphan-sweep: forge status unknown; deferring delete (fail-safe)"
                );
                continue;
            }
            Some(heads) if heads.contains(branch) => {
                tracing::debug!(
                    branch = %branch,
                    "orphan-sweep: branch heads an open PR; skipping"
                );
                continue;
            }
            Some(_) => {}
        }
        deleted += delete_orphan_branch(bare, branch).await;
    }
    deleted
}

/// Test-only hook on the private `bare_clone_locks` static. The lock
/// registry is otherwise process-private; the integration test for the
/// `unwrap_or_else(|poison| poison.into_inner())` recovery pattern
/// (mirroring PR #522 on `runtime_registry`) needs to poison the lock
/// from a panicking thread and then assert `lock_for_bare` survives.
/// Inline `#[cfg(test)] mod tests` in src/ is banned by
/// `arch-ban-inline-cfg-test-in-src`.
#[doc(hidden)]
pub fn __bare_clone_locks_for_test() -> &'static StdMutex<HashMap<PathBuf, Arc<TokioMutex<()>>>> {
    bare_clone_locks()
}

/// Test-only hook on the private `lock_for_bare` helper. See
/// [`__bare_clone_locks_for_test`] for rationale.
#[doc(hidden)]
pub fn __lock_for_bare_for_test(bare: &Path) -> Arc<TokioMutex<()>> {
    lock_for_bare(bare)
}

/// Test-only hook on the process-wide `WORKSPACE_ROOT` static `RwLock`. The
/// lock is otherwise module-private; the integration test for the
/// `unwrap_or_else(|poison| poison.into_inner())` recovery pattern on
/// `init` / `root` / `reset_for_test` needs to poison it from a panicking
/// thread and then assert recovery. Inline `#[cfg(test)] mod tests` in src/
/// is banned by `arch-ban-inline-cfg-test-in-src`.
#[doc(hidden)]
pub fn __workspace_root_for_test() -> &'static RwLock<Option<PathBuf>> {
    &WORKSPACE_ROOT
}
