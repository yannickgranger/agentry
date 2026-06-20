//! Public-surface tests for the per-brief workspace allocator.
//!
//! The prior inline tests for the private `derive_org_repo` helper and the
//! private `bare_clone_path_for_worktree` helper are dropped: the migration
//! recipe forbids promoting their visibility, and both helpers are
//! exercised through `allocate_at` / `destroy` end-to-end below. Tests
//! that need the bare-clone path on disk recompute it from the test's
//! known upstream layout (URL is always `file://<tmp>/upstream.git`,
//! so the bare lands at `<tmp>/.clones/<tmp_basename>/upstream`).

use orchestrator_runtime::workspace::{
    allocate_at, destroy, destroy_with_disposition, ensure_bare_clone, for_brief,
    remote_delete_target, sweep_orphan_branches, BriefWorkspace, TerminationDisposition,
};
use orchestrator_types::BriefId;
use provisioning_model::VolumeSource;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

fn brief(id: &str) -> BriefId {
    BriefId(id.into())
}

/// Mirror of the production `derive_org_repo` layout, specialized for the
/// `setup_upstream` helper below: `file://<tmp>/upstream.git` resolves to
/// `<root>/.clones/<tmp_basename>/upstream`.
fn bare_clone_path_for(root: &Path) -> PathBuf {
    let parent = root
        .file_name()
        .expect("tmp dir has a name")
        .to_string_lossy()
        .into_owned();
    root.join(".clones").join(parent).join("upstream")
}

#[tokio::test]
async fn allocate_creates_dir() {
    let tmp = tempfile::tempdir().expect("tmp");
    let ws = allocate_at(&brief("brf_alloc_test"), None, tmp.path())
        .await
        .expect("alloc");
    assert!(ws.host_path.exists());
    assert!(ws.host_path.is_dir());
    assert!(ws.host_path.ends_with("briefs/brf_alloc_test"));
}

/// A scratch (no-repo) workspace carries no git identity and declares a
/// podman-local `HostBind` — never a `GitClone` (brief_workspace.md
/// ## GitWorkspace).
#[tokio::test]
async fn scratch_workspace_has_no_git_identity_declares_hostbind() {
    let tmp = tempfile::tempdir().expect("tmp");
    let ws = allocate_at(&brief("brf_scratch_src"), None, tmp.path())
        .await
        .expect("alloc");
    assert!(ws.git.is_none(), "a no-repo workspace has no git identity");
    match ws.declared_source() {
        VolumeSource::HostBind { host_path } => {
            assert_eq!(host_path, ws.host_path.display().to_string());
        }
        other => panic!("expected HostBind for a scratch workspace, got {other:?}"),
    }
}

/// A repo-backed clone captures its git identity at clone time and declares a
/// portable `GitClone` (the `target_repo`/`branch`/`sha` a cluster backend
/// clones natively) — the host path is never leaked into the declaration.
#[tokio::test]
async fn repo_workspace_captures_git_identity_declares_gitclone() {
    let tmp = tempfile::tempdir().expect("tmp");
    let url = setup_upstream(tmp.path()).await;
    let ws = allocate_at(
        &brief("brf_gitclone_src"),
        Some((url.as_str(), "main")),
        tmp.path(),
    )
    .await
    .expect("alloc clone");

    let git = ws
        .git
        .as_ref()
        .expect("repo-backed workspace captures git identity");
    assert_eq!(git.target_repo, url);
    assert_eq!(git.branch, "main");
    assert!(!git.sha.is_empty(), "captured sha is the worktree HEAD");

    match ws.declared_source() {
        VolumeSource::GitClone {
            target_repo,
            branch,
            sha,
        } => {
            assert_eq!(target_repo, url);
            assert_eq!(branch, "main");
            assert_eq!(sha, git.sha, "declared sha matches the captured identity");
        }
        other => panic!("expected GitClone for a repo-backed workspace, got {other:?}"),
    }
}

#[tokio::test]
async fn destroy_removes_dir() {
    let tmp = tempfile::tempdir().expect("tmp");
    let ws = allocate_at(&brief("brf_destroy_test"), None, tmp.path())
        .await
        .expect("alloc");
    tokio::fs::write(ws.host_path.join("hello"), b"hi")
        .await
        .expect("write");
    destroy(&ws).await.expect("destroy");
    assert!(!ws.host_path.exists());
}

#[tokio::test]
async fn destroy_nonexistent_is_noop() {
    let tmp = tempfile::tempdir().expect("tmp");
    let ws = BriefWorkspace {
        brief_id: brief("brf_missing"),
        host_path: tmp.path().join("briefs/brf_missing_never_created"),
        scratch_path: tmp.path().join("briefs/brf_missing_never_created.recon"),
        git: None,
    };
    destroy(&ws).await.expect("destroy noop");
}

#[test]
fn root_defaults_when_env_absent() {
    orchestrator_runtime::workspace::reset_for_test();
    let path = orchestrator_runtime::workspace::root();
    assert!(path.is_absolute(), "root should be absolute");
}

async fn run_git(cwd: &Path, args: &[&str]) {
    let out = tokio::process::Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .await
        .expect("git spawn");
    assert!(
        out.status.success(),
        "git {args:?} in {} failed: {}",
        cwd.display(),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Set up an empty bare upstream repo with one commit on `main` so that
/// `git worktree add <path> main` has something to check out. Returns the
/// upstream URL (file://...) usable as `repo_url`.
async fn setup_upstream(dir: &Path) -> String {
    let upstream = dir.join("upstream.git");
    tokio::fs::create_dir_all(&upstream)
        .await
        .expect("mk upstream dir");
    // Initialize a non-bare seed repo, make one commit on `main`, then
    // clone --bare from it. The bare clone is what `ensure_bare_clone`
    // will fetch from, simulating a real forge upstream.
    let seed = dir.join("seed");
    tokio::fs::create_dir_all(&seed).await.expect("mk seed dir");
    run_git(&seed, &["init", "-q", "-b", "main"]).await;
    run_git(&seed, &["config", "user.email", "test@example.com"]).await;
    run_git(&seed, &["config", "user.name", "test"]).await;
    tokio::fs::write(seed.join("README"), b"hello\n")
        .await
        .expect("write README");
    run_git(&seed, &["add", "README"]).await;
    run_git(&seed, &["commit", "-q", "-m", "initial"]).await;
    // Now make `upstream.git` a bare clone of the seed.
    let out = tokio::process::Command::new("git")
        .args(["clone", "--bare", "-q"])
        .arg(&seed)
        .arg(&upstream)
        .output()
        .await
        .expect("git clone --bare upstream");
    assert!(
        out.status.success(),
        "git clone --bare upstream failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    format!("file://{}", upstream.display())
}

#[tokio::test]
async fn ensure_bare_clone_creates_on_first_call_fetches_on_second() {
    let tmp = tempfile::tempdir().expect("tmp");
    let url = setup_upstream(tmp.path()).await;
    let bare1 = ensure_bare_clone(&url, tmp.path()).await.expect("first");
    assert!(bare1.join("HEAD").exists(), "bare clone HEAD must exist");
    // Second call should be a no-op fetch — same path.
    let bare2 = ensure_bare_clone(&url, tmp.path()).await.expect("second");
    assert_eq!(bare1, bare2);
    assert!(bare2.join("HEAD").exists());
}

#[tokio::test]
async fn allocate_with_repo_creates_per_brief_clone_on_branch() {
    let tmp = tempfile::tempdir().expect("tmp");
    let url = setup_upstream(tmp.path()).await;
    let bid = brief("brf_wt_test");
    let ws = allocate_at(&bid, Some((url.as_str(), "main")), tmp.path())
        .await
        .expect("alloc clone");
    let dotgit = ws.host_path.join(".git");
    let meta = tokio::fs::metadata(&dotgit).await.expect("dotgit meta");
    assert!(
        meta.is_dir(),
        ".git in a per-brief clone is a directory, not a worktree pointer file"
    );

    // HEAD points at a real commit.
    let head = tokio::process::Command::new("git")
        .args(["rev-parse", "--verify", "HEAD"])
        .current_dir(&ws.host_path)
        .output()
        .await
        .expect("rev-parse HEAD");
    assert!(head.status.success(), "rev-parse --verify HEAD failed");
    assert!(
        !String::from_utf8_lossy(&head.stdout).trim().is_empty(),
        "HEAD must resolve to a non-empty SHA"
    );

    // Confirm the checkout is on `auto/<brief_id>`.
    let out = tokio::process::Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(&ws.host_path)
        .output()
        .await
        .expect("rev-parse");
    assert!(out.status.success(), "rev-parse failed");
    let branch = String::from_utf8_lossy(&out.stdout).trim().to_string();
    assert_eq!(branch, format!("auto/{}", bid.0));

    // origin URL was repointed from the local bare to the forge URL.
    let origin = tokio::process::Command::new("git")
        .args(["remote", "get-url", "origin"])
        .current_dir(&ws.host_path)
        .output()
        .await
        .expect("remote get-url origin");
    assert!(origin.status.success(), "remote get-url origin failed");
    let origin_url = String::from_utf8_lossy(&origin.stdout).trim().to_string();
    assert_eq!(
        origin_url, url,
        "origin must point at the forge URL, not the local bare path"
    );

    // The bare clone has no per-brief worktree linkage — `git worktree list`
    // from the bare returns ONLY the bare itself.
    let bare = bare_clone_path_for(tmp.path());
    let wt_list = tokio::process::Command::new("git")
        .arg("-C")
        .arg(&bare)
        .args(["worktree", "list", "--porcelain"])
        .output()
        .await
        .expect("git worktree list");
    assert!(wt_list.status.success(), "git worktree list failed");
    let listing = String::from_utf8_lossy(&wt_list.stdout);
    let worktree_lines: Vec<&str> = listing
        .lines()
        .filter(|l| l.starts_with("worktree "))
        .collect();
    assert_eq!(
        worktree_lines.len(),
        1,
        "bare must show exactly itself in worktree list, got: {listing}"
    );
}

#[tokio::test]
async fn destroy_per_brief_clone_leaves_bare_clone_intact() {
    let tmp = tempfile::tempdir().expect("tmp");
    let url = setup_upstream(tmp.path()).await;
    let bid = brief("brf_destroy_wt");
    let ws = allocate_at(&bid, Some((url.as_str(), "main")), tmp.path())
        .await
        .expect("alloc");
    tokio::fs::write(ws.host_path.join("scratch"), b"x")
        .await
        .expect("write scratch");
    let bare_dir = bare_clone_path_for(tmp.path());
    assert!(
        bare_dir.join("HEAD").exists(),
        "bare clone HEAD missing pre-destroy at {}",
        bare_dir.display()
    );
    destroy(&ws).await.expect("destroy");
    assert!(
        !ws.host_path.exists(),
        "per-brief clone dir survived destroy"
    );
    assert!(
        bare_dir.join("HEAD").exists(),
        "destroy nuked the bare clone (must survive)"
    );
}

#[tokio::test]
async fn ensure_bare_clone_sets_fetch_refspec() {
    let seed = tempfile::tempdir().expect("seed tmpdir");
    // Minimal upstream: a bare repo we can clone from via file:// URL.
    let seed_repo = seed.path().join("upstream.git");
    tokio::process::Command::new("git")
        .arg("init")
        .arg("--bare")
        .arg(&seed_repo)
        .output()
        .await
        .expect("git init --bare upstream");

    let root = tempfile::tempdir().expect("root tmpdir");
    let url = format!("file://{}", seed_repo.display());
    let bare = ensure_bare_clone(&url, root.path())
        .await
        .expect("ensure_bare_clone");

    // Read the refspec via `git config --get-all`. Must contain the
    // standard `+refs/heads/*:refs/heads/*` entry, otherwise `git fetch`
    // will not refresh local refs.
    let out = tokio::process::Command::new("git")
        .arg("-C")
        .arg(&bare)
        .arg("config")
        .arg("--get-all")
        .arg("remote.origin.fetch")
        .output()
        .await
        .expect("git config --get-all");
    assert!(
        out.status.success(),
        "git config --get-all failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let refspecs = String::from_utf8(out.stdout).expect("utf8");
    assert!(
        refspecs
            .lines()
            .any(|l| l.trim() == "+refs/heads/*:refs/heads/*"),
        "expected +refs/heads/*:refs/heads/* in remote.origin.fetch, got: {refspecs:?}"
    );
}

/// Regression for the orphan-commit race that bit A7v3 (PR #61) and A7v4
/// (PR #68): when N concurrent allocations target the same bare clone,
/// a `git fetch --prune` on one task could leave `refs/heads/<base>`
/// transiently unborn while another task's `git worktree add ... <base>`
/// resolved it, producing a worktree with unborn HEAD. The coder's commit
/// in such a worktree had no parent — the forge later rejected the merge
/// with "fatal: refusing to merge unrelated histories".
///
/// With the per-bare-clone async lock, every concurrent allocation lands
/// a worktree whose HEAD points at a real commit on the base branch.
#[tokio::test]
async fn concurrent_allocate_against_same_repo_no_orphan_heads() {
    let tmp = tempfile::tempdir().expect("tmp");
    let url = setup_upstream(tmp.path()).await;
    let root = tmp.path().to_path_buf();

    // Spawn 5 concurrent allocations against the same bare clone.
    let mut handles = Vec::new();
    for i in 0..5 {
        let url = url.clone();
        let root = root.clone();
        handles.push(tokio::spawn(async move {
            let bid = brief(&format!("brf_concur_{i}"));
            allocate_at(&bid, Some((url.as_str(), "main")), &root).await
        }));
    }

    let mut workspaces = Vec::new();
    for h in handles {
        let ws = h.await.expect("join").expect("alloc must succeed");
        workspaces.push(ws);
    }
    assert_eq!(workspaces.len(), 5, "all concurrent allocations succeed");

    // Every worktree's HEAD must point at a real commit (no unborn HEAD).
    for ws in &workspaces {
        let out = tokio::process::Command::new("git")
            .arg("-C")
            .arg(&ws.host_path)
            .arg("rev-parse")
            .arg("--verify")
            .arg("HEAD")
            .output()
            .await
            .expect("git rev-parse HEAD");
        assert!(
            out.status.success(),
            "rev-parse HEAD failed for {}: {}",
            ws.host_path.display(),
            String::from_utf8_lossy(&out.stderr)
        );
        let sha = String::from_utf8_lossy(&out.stdout).trim().to_string();
        assert!(
            !sha.is_empty(),
            "worktree {} has empty HEAD — orphan-prone state",
            ws.host_path.display()
        );
        // And HEAD's commit must have NO empty parent line. We test this
        // by reading the commit object: a normal commit has at least one
        // `parent <sha>` line OR is a root commit reachable from main.
        // Stronger assertion: the commit equals or is reachable from main.
        // The bare clone uses the `+refs/heads/*:refs/heads/*` refspec, so
        // `main` (not `origin/main`) is the canonical local ref.
        let merge_base = tokio::process::Command::new("git")
            .arg("-C")
            .arg(&ws.host_path)
            .arg("merge-base")
            .arg("HEAD")
            .arg("main")
            .output()
            .await
            .expect("git merge-base");
        assert!(
            merge_base.status.success(),
            "no merge-base between worktree HEAD and main for {} — \
                 worktree was created from an unborn ref (orphan-commit race): {}",
            ws.host_path.display(),
            String::from_utf8_lossy(&merge_base.stderr)
        );
        let mb_sha = String::from_utf8_lossy(&merge_base.stdout)
            .trim()
            .to_string();
        assert!(
            !mb_sha.is_empty(),
            "merge-base returned empty SHA for {}",
            ws.host_path.display()
        );
    }
}

/// Returns true iff `refs/heads/<branch>` exists in the bare clone at `bare`.
async fn branch_exists(bare: &Path, branch: &str) -> bool {
    let out = tokio::process::Command::new("git")
        .arg("-C")
        .arg(bare)
        .arg("show-ref")
        .arg("--verify")
        .arg("--quiet")
        .arg(format!("refs/heads/{branch}"))
        .output()
        .await
        .expect("git show-ref spawn");
    out.status.success()
}

/// Pin: under the per-brief-clone model, the `auto/<brief_id>` branch
/// never exists on the host bare clone — it only exists in the brief's
/// independent `.git` database. The bare can therefore never accumulate
/// stale per-brief refs, eliminating the "branch already exists"
/// dispatch-failure class structurally.
#[tokio::test]
async fn allocate_does_not_create_branch_in_bare() {
    let tmp = tempfile::tempdir().expect("tmp");
    let url = setup_upstream(tmp.path()).await;
    let bid = brief("test-brief-1");
    let ws = allocate_at(&bid, Some((url.as_str(), "main")), tmp.path())
        .await
        .expect("alloc");

    let bare = bare_clone_path_for(tmp.path());
    assert!(
        !branch_exists(&bare, "auto/test-brief-1").await,
        "auto/<brief_id> must NEVER appear in the bare clone"
    );

    destroy(&ws).await.expect("destroy");

    assert!(
        !branch_exists(&bare, "auto/test-brief-1").await,
        "auto/<brief_id> must remain absent from the bare clone after destroy"
    );
}

/// `sweep_orphan_branches` MUST delete only bare-clone branches whose
/// corresponding `briefs/<brief_id>` dir is missing, leaving branches
/// for in-flight briefs alone.
///
/// Under the per-brief-clone model `allocate_at` never creates auto/*
/// refs on the bare — this test seeds them manually to exercise the
/// legacy-cleanup contract that `sweep_orphan_branches` still upholds
/// for refs left behind by pre-migration deployments.
#[tokio::test]
async fn sweep_orphan_branches_removes_only_orphans() {
    let tmp = tempfile::tempdir().expect("tmp");
    let url = setup_upstream(tmp.path()).await;

    // Seed the bare clone via a no-op allocate so the bare exists.
    let keeper = brief("keeper");
    let _keeper_ws = allocate_at(&keeper, Some((url.as_str(), "main")), tmp.path())
        .await
        .expect("alloc keeper");

    let bare = bare_clone_path_for(tmp.path());

    // Manually plant legacy auto/* refs in the bare to simulate the
    // pre-migration state the sweep was designed to clean up. We point
    // both refs at HEAD so they're valid objects.
    let head_sha = tokio::process::Command::new("git")
        .arg("-C")
        .arg(&bare)
        .args(["rev-parse", "HEAD"])
        .output()
        .await
        .expect("rev-parse HEAD in bare");
    assert!(head_sha.status.success());
    let sha = String::from_utf8_lossy(&head_sha.stdout).trim().to_string();
    for branch in ["auto/keeper", "auto/orphan"] {
        let out = tokio::process::Command::new("git")
            .arg("-C")
            .arg(&bare)
            .args(["update-ref", &format!("refs/heads/{branch}"), &sha])
            .output()
            .await
            .expect("update-ref");
        assert!(out.status.success(), "update-ref {branch} failed");
    }

    // Keep the keeper's briefs dir on disk; remove no orphan dir
    // (the "orphan" brief never had a workspace). Sweep must delete
    // auto/orphan and leave auto/keeper alone.
    assert!(branch_exists(&bare, "auto/keeper").await);
    assert!(branch_exists(&bare, "auto/orphan").await);

    let count = sweep_orphan_branches(tmp.path(), Some(&HashSet::new()))
        .await
        .expect("sweep");
    assert_eq!(count, 1, "exactly one orphan branch deleted");

    assert!(
        branch_exists(&bare, "auto/keeper").await,
        "keeper branch must survive (its briefs dir is still on disk)"
    );
    assert!(
        !branch_exists(&bare, "auto/orphan").await,
        "orphan branch must be gone"
    );
}

/// Sweep must be a no-op (and not error) when the root has no `.clones`
/// dir yet — relevant on a freshly-deployed daemon's first boot.
#[tokio::test]
async fn sweep_orphan_branches_handles_missing_clones_dir() {
    let tmp = tempfile::tempdir().expect("tmp");
    let count = sweep_orphan_branches(tmp.path(), Some(&HashSet::new()))
        .await
        .expect("sweep on empty root");
    assert_eq!(count, 0);
}

/// Under the per-brief-clone model the brief's `auto/<brief_id>`
/// branch only exists in the brief's own `.git` database — never on
/// the host bare. The bare can therefore continue to `git fetch`
/// regardless of any preserved per-brief workspace, eliminating the
/// "refusing to fetch into branch ... checked out at <path>" failure
/// mode structurally.
#[tokio::test]
async fn preserve_keeps_clone_and_bare_can_still_fetch() {
    let tmp = tempfile::tempdir().expect("tmp");
    let url = setup_upstream(tmp.path()).await;
    let bid = brief("brf_preserve_no_collision");
    let ws = allocate_at(&bid, Some((url.as_str(), "main")), tmp.path())
        .await
        .expect("alloc");

    let bare = bare_clone_path_for(tmp.path());

    // Preserve must keep the dir on disk.
    destroy_with_disposition(&ws, TerminationDisposition::Preserve)
        .await
        .expect("destroy_with_disposition Preserve");
    assert!(
        ws.host_path.exists(),
        "per-brief clone dir must survive Preserve disposition"
    );

    // The bare's fetch is unaffected by the preserved per-brief clone:
    // there's no shared branch state, no worktree linkage.
    let fetch = tokio::process::Command::new("git")
        .arg("-C")
        .arg(&bare)
        .arg("fetch")
        .output()
        .await
        .expect("fetch spawn");
    assert!(
        fetch.status.success(),
        "bare fetch must succeed regardless of preserved per-brief clones: {}",
        String::from_utf8_lossy(&fetch.stderr)
    );
}

/// Preserve disposition on a missing dir must not propagate an error —
/// the daemon must continue to record the retain.
#[tokio::test]
async fn preserve_no_error_on_missing_dir() {
    let tmp = tempfile::tempdir().expect("tmp");
    let ws = BriefWorkspace {
        brief_id: brief("brf_preserve_no_dir"),
        host_path: tmp.path().join("does_not_exist"),
        scratch_path: tmp.path().join("does_not_exist.recon"),
        git: None,
    };
    destroy_with_disposition(&ws, TerminationDisposition::Preserve)
        .await
        .expect("Preserve must return Ok even when detach fails");
}

/// Regression guard for the extract-git-helpers refactor (brf_debt_008):
/// the four inline git steps (clone --local, remote set-url, checkout -b,
/// rev-parse HEAD) were pulled into private helpers, leaving only the
/// two `fs` ops (pre-clean + parent mkdir) plus the legacy-path mkdir
/// using the inline `.await.map_err(` shape. If someone re-inlines a
/// git step in the compact one-line form, the count climbs above 3 and
/// this test fires.
#[test]
fn allocate_at_complexity_under_15() {
    let src = std::fs::read_to_string("src/workspace.rs").expect("read workspace.rs");
    let marker = "pub async fn allocate_at";
    let start = src.find(marker).expect("allocate_at signature present");
    let after = &src[start..];
    // Body ends at the first column-0 `}`/`pub `/`fn `/`async fn ` AFTER the
    // signature line — the function's own closing brace (or, defensively,
    // the next sibling item).
    let mut offset: usize = 0;
    let mut end: Option<usize> = None;
    for (i, line) in after.split_inclusive('\n').enumerate() {
        if i > 0
            && (line.starts_with('}')
                || line.starts_with("pub ")
                || line.starts_with("fn ")
                || line.starts_with("async fn "))
        {
            end = Some(offset + line.len());
            break;
        }
        offset += line.len();
    }
    let body = &after[..end.expect("allocate_at body has a closing brace")];
    let count = body.matches(".await.map_err(").count();
    assert!(
        count <= 3,
        "allocate_at body must contain at most 3 `.await.map_err(` occurrences \
         (the two repo-path fs ops + the legacy-path mkdir); found {count}. \
         A re-inlined git step is the most likely cause."
    );
}

/// Capture `git -C <cwd> rev-parse HEAD`, trimmed.
async fn git_head(cwd: &Path) -> String {
    let out = tokio::process::Command::new("git")
        .arg("-C")
        .arg(cwd)
        .args(["rev-parse", "HEAD"])
        .output()
        .await
        .expect("git rev-parse HEAD");
    assert!(out.status.success(), "git rev-parse HEAD failed");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// #710 regression: re-allocating the SAME brief whose worktree carries an
/// unpushed commit (the coder's disagreement-park work) must REUSE the
/// worktree and preserve the commit — NOT remove+reclone it. Before the fix,
/// the operator-decision resume re-allocated, deleting the commit, so
/// reviewer-claude downstream saw an empty `origin/<base>...HEAD` and aborted
/// `cause: empty_diff`.
#[tokio::test]
async fn allocate_reuses_worktree_with_unpushed_commit_on_resume() {
    let tmp = tempfile::tempdir().expect("tmp");
    let url = setup_upstream(tmp.path()).await;
    let bid = brief("brf_resume_preserve");

    // First allocation — the coder's worktree.
    let ws1 = allocate_at(&bid, Some((url.as_str(), "main")), tmp.path())
        .await
        .expect("first alloc");

    // Simulate `commit_disagreement_work`: a local, unpushed commit on
    // auto/<brief>.
    run_git(&ws1.host_path, &["config", "user.email", "c@c.c"]).await;
    run_git(&ws1.host_path, &["config", "user.name", "coder"]).await;
    tokio::fs::write(ws1.host_path.join("work.rs"), b"fn added() {}\n")
        .await
        .expect("write work");
    run_git(&ws1.host_path, &["add", "work.rs"]).await;
    run_git(
        &ws1.host_path,
        &["commit", "-q", "-m", "coder work pre-park"],
    )
    .await;
    let head_before = git_head(&ws1.host_path).await;

    // Second allocation for the SAME brief — the operator-decision resume.
    let ws2 = allocate_at(&bid, Some((url.as_str(), "main")), tmp.path())
        .await
        .expect("second alloc (resume)");
    assert_eq!(ws1.host_path, ws2.host_path, "same brief → same path");

    // HEAD must be unchanged — the worktree was reused, not recreated.
    let head_after = git_head(&ws2.host_path).await;
    assert_eq!(
        head_before, head_after,
        "resume must preserve the coder's commit (HEAD unchanged); \
         a remove+reclone would reset HEAD to origin/main"
    );

    // The commit must still surface in `origin/main...HEAD` — exactly what
    // reviewer-claude reads to decide empty_diff.
    let diff = tokio::process::Command::new("git")
        .args(["diff", "origin/main...HEAD", "--name-only"])
        .current_dir(&ws2.host_path)
        .output()
        .await
        .expect("git diff");
    let names = String::from_utf8_lossy(&diff.stdout);
    assert!(
        names.contains("work.rs"),
        "origin/main...HEAD must surface the coder's file after resume; got: {names:?}"
    );
}

/// Contrast: a worktree with NO commits ahead of base (fresh, or a stale
/// leftover) must still be recreated on re-allocation — reuse is gated on
/// carrying real work, so stale dirs don't get silently inherited.
#[tokio::test]
async fn allocate_recreates_worktree_without_unpushed_commits() {
    let tmp = tempfile::tempdir().expect("tmp");
    let url = setup_upstream(tmp.path()).await;
    let bid = brief("brf_resume_fresh");

    let ws1 = allocate_at(&bid, Some((url.as_str(), "main")), tmp.path())
        .await
        .expect("first alloc");
    // Leave an untracked marker file but make NO commit (HEAD == origin/main).
    tokio::fs::write(ws1.host_path.join("stale-marker"), b"x")
        .await
        .expect("write marker");

    let ws2 = allocate_at(&bid, Some((url.as_str(), "main")), tmp.path())
        .await
        .expect("second alloc");
    assert_eq!(ws1.host_path, ws2.host_path);
    // No commits ahead of base → not resumable → recreated from a clean clone,
    // so the untracked marker is gone.
    assert!(
        !ws2.host_path.join("stale-marker").exists(),
        "a worktree with no unpushed commits must be recreated, dropping stale files"
    );
}

// ── remote_delete_target pure-function tests ─────────────────────────────────
//
// These tests exercise the branch-selection predicate introduced in #1358
// without spawning git. They pin: (a) fleet branches (auto/*) are targets,
// (b) protected branches (develop/main/master) are never targets, (c) non-
// auto/* branches are never targets, (d) empty / bare-prefix strings are
// rejected.

#[test]
fn remote_delete_target_returns_fleet_branch() {
    let branch = "auto/brf_abc123";
    assert_eq!(
        remote_delete_target(branch),
        Some("auto/brf_abc123"),
        "auto/<brief_id> must be a valid remote-delete target"
    );
}

#[test]
fn remote_delete_target_rejects_develop() {
    assert_eq!(
        remote_delete_target("develop"),
        None,
        "protected branch 'develop' must never be a remote-delete target"
    );
}

#[test]
fn remote_delete_target_rejects_main() {
    assert_eq!(
        remote_delete_target("main"),
        None,
        "protected branch 'main' must never be a remote-delete target"
    );
}

#[test]
fn remote_delete_target_rejects_master() {
    assert_eq!(
        remote_delete_target("master"),
        None,
        "protected branch 'master' must never be a remote-delete target"
    );
}

#[test]
fn remote_delete_target_rejects_non_fleet_branch() {
    assert_eq!(
        remote_delete_target("feature/some-work"),
        None,
        "non-auto/* branch must never be a remote-delete target"
    );
}

#[test]
fn remote_delete_target_rejects_bare_auto_prefix() {
    // "auto/" with no brief_id suffix is not a valid fleet branch.
    assert_eq!(
        remote_delete_target("auto/"),
        None,
        "bare 'auto/' prefix with no brief_id must be rejected"
    );
}

#[test]
fn remote_delete_target_rejects_empty_string() {
    assert_eq!(
        remote_delete_target(""),
        None,
        "empty string must be rejected"
    );
}

/// Pin: `sweep_orphan_branches` issues `git push origin --delete` for a terminal
/// brief's branch (workspace dir gone) but NOT for an in-flight brief (workspace
/// dir still on disk), and NOT for develop/main.
///
/// Uses a `file://` upstream as the "remote" so no network is needed.  After the
/// sweep we verify the branch no longer exists on the upstream.
///
/// NOTE: The existing-90-branch cleanup (the orphan backlog on the live Gitea
/// remote) is an operator-gated one-time action, out of scope for this test.
/// This test only pins the steady-state behaviour going forward.
#[tokio::test]
async fn sweep_deletes_remote_branch_for_terminal_brief_not_for_in_flight() {
    let tmp = tempfile::tempdir().expect("tmp");

    // Build an upstream repo and our local bare clone via `setup_upstream` +
    // `ensure_bare_clone`.  The upstream URL acts as the "remote origin" that
    // the sweep's `git push origin --delete` will target.
    let upstream_url = setup_upstream(tmp.path()).await;

    // Seed the bare clone (this sets remote.origin.url to upstream_url).
    let bare = ensure_bare_clone(&upstream_url, tmp.path())
        .await
        .expect("ensure_bare_clone");

    // Plant two auto/* refs in the bare pointing at HEAD.
    let head_sha = {
        let out = tokio::process::Command::new("git")
            .arg("-C")
            .arg(&bare)
            .args(["rev-parse", "HEAD"])
            .output()
            .await
            .expect("rev-parse HEAD in bare");
        assert!(out.status.success());
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };

    // Also push these refs to the upstream so the remote-delete has something
    // to delete.
    for branch in ["auto/brf_terminal_1358", "auto/brf_inflight_1358"] {
        // Create the ref in the bare.
        let out = tokio::process::Command::new("git")
            .arg("-C")
            .arg(&bare)
            .args(["update-ref", &format!("refs/heads/{branch}"), &head_sha])
            .output()
            .await
            .expect("update-ref");
        assert!(out.status.success(), "update-ref {branch} failed");

        // Push ref to upstream (the "remote").
        let push = tokio::process::Command::new("git")
            .arg("-c")
            .arg("http.sslVerify=false")
            .arg("-C")
            .arg(&bare)
            .args(["push", "origin", branch])
            .output()
            .await
            .expect("git push origin branch");
        assert!(
            push.status.success(),
            "push {branch} to upstream failed: {}",
            String::from_utf8_lossy(&push.stderr)
        );
    }

    // Confirm both branches exist on the upstream before sweep.
    let upstream_path = tmp.path().join("upstream.git");
    for branch in ["auto/brf_terminal_1358", "auto/brf_inflight_1358"] {
        assert!(
            branch_exists(&upstream_path, branch).await,
            "branch {branch} must exist on upstream before sweep"
        );
    }

    // Prepare briefs directory: in-flight brief has its workspace dir present;
    // terminal brief does NOT.
    let briefs_dir = tmp.path().join("briefs");
    tokio::fs::create_dir_all(&briefs_dir)
        .await
        .expect("create briefs dir");
    tokio::fs::create_dir_all(briefs_dir.join("brf_inflight_1358"))
        .await
        .expect("create in-flight workspace dir");
    // brf_terminal_1358 has no workspace dir — terminal, eligible for sweep.

    // Run the sweep (no open PRs — both candidate branches are eligible for
    // the workspace-absent check; the terminal one must be deleted and the
    // in-flight one must survive).
    let count = sweep_orphan_branches(tmp.path(), Some(&HashSet::new()))
        .await
        .expect("sweep_orphan_branches");
    assert_eq!(
        count, 1,
        "exactly one local branch deleted (the terminal one)"
    );

    // Terminal branch must be gone from the upstream (remote-deleted).
    assert!(
        !branch_exists(&upstream_path, "auto/brf_terminal_1358").await,
        "terminal brief's branch must be remote-deleted from origin"
    );

    // In-flight branch must still exist on the upstream.
    assert!(
        branch_exists(&upstream_path, "auto/brf_inflight_1358").await,
        "in-flight brief's branch must NOT be remote-deleted"
    );
}

/// Pin: `sweep_orphan_branches` NEVER deletes a branch that heads an open PR,
/// even when the brief's workspace dir is absent (terminal by the
/// workspace-absent predicate alone).
///
/// Regression for the destruction path documented in PR #1953 (2026-06-12):
/// the sweep deleted the branch of a shipped brief's open, CI-green,
/// mergeable PR as part of the orphan cleanup.
///
/// Invariant (INV-brief_workspace-orphan-sweep-open-pr-guard): the
/// terminal-workspace-absent predicate is necessary but not sufficient; the
/// open-PR guard is the second gate.
///
/// Fail-safe: the guard also pins that `None` (forge status unknown) causes
/// the sweep to defer ALL deletes — not just the open-PR branch.
#[tokio::test]
async fn sweep_open_pr_guard_skips_open_pr_branch_sweeps_terminal() {
    let tmp = tempfile::tempdir().expect("tmp");

    // Set up upstream and local bare clone so the remote-delete path is
    // exercisable (same pattern as `sweep_deletes_remote_branch_for_terminal_brief_not_for_in_flight`).
    let upstream_url = setup_upstream(tmp.path()).await;
    let bare = ensure_bare_clone(&upstream_url, tmp.path())
        .await
        .expect("ensure_bare_clone");
    let upstream_path = tmp.path().join("upstream.git");

    // Resolve HEAD SHA for seeding refs.
    let head_sha = {
        let out = tokio::process::Command::new("git")
            .arg("-C")
            .arg(&bare)
            .args(["rev-parse", "HEAD"])
            .output()
            .await
            .expect("rev-parse HEAD");
        assert!(out.status.success());
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };

    // Two terminal auto/* branches: one heads an open PR, one does not.
    // Neither has a workspace dir (both pass the workspace-absent predicate).
    for branch in ["auto/brf_oppr_1956", "auto/brf_term_1956"] {
        let out = tokio::process::Command::new("git")
            .arg("-C")
            .arg(&bare)
            .args(["update-ref", &format!("refs/heads/{branch}"), &head_sha])
            .output()
            .await
            .expect("update-ref");
        assert!(out.status.success(), "update-ref {branch} failed");

        let push = tokio::process::Command::new("git")
            .arg("-c")
            .arg("http.sslVerify=false")
            .arg("-C")
            .arg(&bare)
            .args(["push", "origin", branch])
            .output()
            .await
            .expect("git push origin branch");
        assert!(
            push.status.success(),
            "push {branch} to upstream failed: {}",
            String::from_utf8_lossy(&push.stderr)
        );
    }

    // Confirm both branches exist on the upstream before the sweep.
    for branch in ["auto/brf_oppr_1956", "auto/brf_term_1956"] {
        assert!(
            branch_exists(&upstream_path, branch).await,
            "branch {branch} must exist on upstream before sweep"
        );
    }

    // No workspace dirs for either brief (both terminal by workspace-absent).
    let briefs_dir = tmp.path().join("briefs");
    tokio::fs::create_dir_all(&briefs_dir)
        .await
        .expect("create briefs dir");

    // ── Case 1: open-PR guard active ─────────────────────────────────────────
    // `auto/brf_oppr_1956` heads an open PR → must NOT be swept.
    // `auto/brf_term_1956` has no open PR → must be swept.
    let open_pr_heads: HashSet<String> = ["auto/brf_oppr_1956".to_string()].into_iter().collect();

    let count = sweep_orphan_branches(tmp.path(), Some(&open_pr_heads))
        .await
        .expect("sweep (open-PR guard active)");
    assert_eq!(
        count, 1,
        "exactly one branch deleted: the terminal one with no open PR"
    );

    // The terminal-no-PR branch must be gone from the upstream.
    assert!(
        !branch_exists(&upstream_path, "auto/brf_term_1956").await,
        "terminal brief's branch (no open PR) must be remote-deleted"
    );

    // The open-PR branch must still exist on the upstream.
    assert!(
        branch_exists(&upstream_path, "auto/brf_oppr_1956").await,
        "branch heading an open PR must NOT be swept"
    );

    // ── Case 2: fail-safe-on-unknown (None) ──────────────────────────────────
    // When the forge status is unknown, the sweep defers ALL deletes.
    // `auto/brf_oppr_1956` is still on the upstream from Case 1.
    let count_deferred = sweep_orphan_branches(tmp.path(), None)
        .await
        .expect("sweep (forge unknown)");
    assert_eq!(
        count_deferred, 0,
        "None open_pr_heads → all deletes deferred (fail-safe-on-unknown)"
    );

    // The open-PR branch must still exist (deferred, not deleted).
    assert!(
        branch_exists(&upstream_path, "auto/brf_oppr_1956").await,
        "open-PR branch must survive even after a deferred sweep"
    );
}

// ── per-brief recon scratch (#1501) ──────────────────────────────────────────

/// `for_brief(id)` yields a deterministic recon `scratch_path` that is a
/// sibling of `host_path` (same parent dir, `<brief_id>.recon` basename) and
/// re-derives identically for the same brief id. Calling twice avoids mutating
/// the process-wide WORKSPACE_ROOT static, so this is race-free under cargo's
/// parallel scheduler.
#[test]
fn for_brief_scratch_path_is_deterministic_sibling_of_host_path() {
    let bid = brief("brf_recon_determinism");
    let ws1 = for_brief(&bid);
    let ws2 = for_brief(&bid);

    // Deterministic: same id → identical paths across calls.
    assert_eq!(
        ws1.scratch_path, ws2.scratch_path,
        "scratch_path must re-derive identically for the same brief id"
    );
    assert_eq!(ws1.host_path, ws2.host_path);

    // Sibling: same parent dir as host_path.
    assert_eq!(
        ws1.scratch_path.parent(),
        ws1.host_path.parent(),
        "scratch_path must be a sibling of host_path (same parent)"
    );

    // Basename is `<brief_id>.recon`, derived from the host basename.
    assert_eq!(
        ws1.scratch_path.file_name().and_then(|s| s.to_str()),
        Some("brf_recon_determinism.recon"),
        "scratch_path basename must be `<brief_id>.recon`"
    );

    // The two paths must differ — scratch is NOT the workspace dir.
    assert_ne!(
        ws1.scratch_path, ws1.host_path,
        "recon scratch must be a distinct dir from the workspace"
    );
}

/// `allocate_at` (legacy/no-repo path) creates the recon scratch dir on disk
/// as a sibling of the workspace dir.
#[tokio::test]
async fn allocate_creates_recon_scratch_dir() {
    let tmp = tempfile::tempdir().expect("tmp");
    let ws = allocate_at(&brief("brf_recon_alloc"), None, tmp.path())
        .await
        .expect("alloc");
    assert!(ws.host_path.exists(), "workspace dir must exist");
    assert!(
        ws.scratch_path.exists() && ws.scratch_path.is_dir(),
        "recon scratch dir must be created on allocate"
    );
    assert!(ws.scratch_path.ends_with("briefs/brf_recon_alloc.recon"));
}

/// TearDown disposition (ship / review-blocked) removes BOTH the workspace and
/// the recon scratch dir — no orphan `<brief_id>.recon` sibling survives.
#[tokio::test]
async fn destroy_teardown_removes_recon_scratch() {
    let tmp = tempfile::tempdir().expect("tmp");
    let ws = allocate_at(&brief("brf_recon_teardown"), None, tmp.path())
        .await
        .expect("alloc");
    // Write a ReconDecision-shaped marker into the scratch dir.
    tokio::fs::write(ws.scratch_path.join("recon-decision.json"), b"{}")
        .await
        .expect("write recon marker");
    assert!(ws.scratch_path.exists());

    destroy_with_disposition(&ws, TerminationDisposition::TearDown)
        .await
        .expect("teardown");

    assert!(
        !ws.host_path.exists(),
        "workspace dir must be removed on TearDown"
    );
    assert!(
        !ws.scratch_path.exists(),
        "recon scratch dir must be removed on TearDown (no orphan sibling)"
    );
}

/// Preserve disposition (non-ship) keeps the recon scratch dir on disk for
/// forensics, mirroring the workspace-dir preservation.
#[tokio::test]
async fn destroy_preserve_keeps_recon_scratch() {
    let tmp = tempfile::tempdir().expect("tmp");
    let ws = allocate_at(&brief("brf_recon_preserve"), None, tmp.path())
        .await
        .expect("alloc");
    tokio::fs::write(ws.scratch_path.join("recon-decision.json"), b"{}")
        .await
        .expect("write recon marker");

    destroy_with_disposition(&ws, TerminationDisposition::Preserve)
        .await
        .expect("preserve");

    assert!(
        ws.scratch_path.exists(),
        "recon scratch dir must survive Preserve disposition for forensics"
    );
    assert!(
        ws.scratch_path.join("recon-decision.json").exists(),
        "the recon pass's emitted artifact must survive Preserve"
    );
}

/// The recon scratch `<brief_id>.recon` sibling must NOT surface as a
/// standalone workspace entry in `scan_workspaces` — it's the writable
/// `/recon` mount, torn down with its workspace, not an independent brief.
#[tokio::test]
async fn scan_workspaces_skips_recon_scratch_siblings() {
    let tmp = tempfile::tempdir().expect("tmp");
    let ws = allocate_at(&brief("brf_recon_scan"), None, tmp.path())
        .await
        .expect("alloc");
    assert!(ws.scratch_path.exists());

    let entries = orchestrator_runtime::workspace::scan_workspaces(tmp.path());
    assert!(
        entries.iter().any(|e| e.brief_id == "brf_recon_scan"),
        "the workspace dir must appear in the scan"
    );
    assert!(
        !entries.iter().any(|e| e.brief_id.ends_with(".recon")),
        "the recon scratch sibling must NOT appear as a workspace entry"
    );
}

/// An operator GC pass (`gc_run`) must remove the recon scratch sibling
/// alongside the workspace dir — no orphaned `<brief_id>.recon` left behind
/// (#1501).
#[tokio::test]
async fn gc_run_removes_recon_scratch_sibling() {
    let tmp = tempfile::tempdir().expect("tmp");
    let ws = allocate_at(&brief("brf_recon_gc"), None, tmp.path())
        .await
        .expect("alloc");
    assert!(ws.host_path.exists());
    assert!(ws.scratch_path.exists());

    // threshold ZERO: a freshly-allocated workspace's age is >= 0, so it is
    // never skipped; dry_run=false performs the removal.
    let targets =
        orchestrator_runtime::workspace::gc_run(tmp.path(), std::time::Duration::ZERO, false);
    assert!(
        targets
            .iter()
            .any(|t| t.entry.brief_id == "brf_recon_gc" && t.removed),
        "gc_run must report the workspace removed"
    );
    assert!(!ws.host_path.exists(), "workspace dir removed by gc");
    assert!(
        !ws.scratch_path.exists(),
        "recon scratch sibling must be removed by gc_run (no orphan)"
    );
}
