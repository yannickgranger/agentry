//! #1392 slice 1 — git-remote-as-bus coder publish.
//!
//! Proves `git_diff::commit_and_push_v1` publishes the coder's working-tree
//! edits to `origin/auto/<brief_id>` at the git level, against a deterministic
//! local bare origin + clone (no containers). This is the RED→GREEN reproducer
//! for the v1+ empty-diff defect: on develop the v1+ coder path skips
//! commit/push entirely, so origin/<auto-branch> never receives the edits and
//! downstream roles read an empty diff.

use agentry_role_runtime::git_diff::{commit_and_push_v1, CommitAndPushOutcome};
use orchestrator_types::brief::auto_branch;
use std::path::Path;
use std::process::Command;

fn git(args: &[&str], dir: &Path) {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap_or_else(|e| panic!("spawn git {args:?}: {e}"));
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Bare `origin.git` + a `workspace` clone with a base commit pushed to `main`
/// — the shared-nothing shape each ephemeral role container starts from.
fn setup(tmp: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let origin = tmp.join("origin.git");
    let work = tmp.join("workspace");
    git(
        &[
            "init",
            "--bare",
            "-b",
            "main",
            origin.to_str().expect("test setup"),
        ],
        tmp,
    );
    git(
        &[
            "clone",
            origin.to_str().expect("test setup"),
            work.to_str().expect("test setup"),
        ],
        tmp,
    );
    git(&["config", "user.email", "coder@test"], &work);
    git(&["config", "user.name", "coder"], &work);
    std::fs::write(work.join("README.md"), "base\n").expect("test setup");
    git(&["add", "-A"], &work);
    git(&["commit", "-m", "base"], &work);
    git(&["push", "origin", "main"], &work);
    (origin, work)
}

#[test]
fn commit_and_push_v1_publishes_coder_edits_to_origin_auto_branch() {
    let tmp = tempfile::tempdir().expect("tmpdir");
    let (origin, work) = setup(tmp.path());

    // The coder edits a file in its workspace — the change downstream must see.
    std::fs::write(work.join("added.rs"), "fn added() {}\n").expect("test setup");

    let outcome = commit_and_push_v1("brf_bus_1392", "auto(brf_bus_1392): slice1", &work)
        .expect("commit_and_push_v1");
    assert_eq!(outcome, CommitAndPushOutcome::Pushed);

    // The bus (origin) now carries the coder's edit on auto/<brief_id>, so a
    // downstream clone born at origin/<base> can fetch+reset onto it.
    let branch = auto_branch("brf_bus_1392");
    let show = Command::new("git")
        .args(["show", &format!("{branch}:added.rs")])
        .current_dir(&origin)
        .output()
        .expect("git show");
    assert!(
        show.status.success(),
        "origin must carry auto branch {branch} with the coder's file: {}",
        String::from_utf8_lossy(&show.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&show.stdout), "fn added() {}\n");
}

#[test]
fn commit_and_push_v1_reports_nothing_to_commit_on_clean_tree() {
    let tmp = tempfile::tempdir().expect("tmpdir");
    let (_origin, work) = setup(tmp.path());

    // No edits after the base push — a clean tree must surface as a distinct
    // outcome, not a silent "pushed".
    let outcome =
        commit_and_push_v1("brf_clean", "auto(brf_clean): noop", &work).expect("call succeeds");
    assert_eq!(outcome, CommitAndPushOutcome::NothingToCommit);
}

#[test]
fn commit_and_push_v1_rework_re_push_force_with_leases_over_prior() {
    // The rework scenario --force-with-lease exists for (#1356/#1357): the coder
    // publishes once, then a later container re-runs the brief and publishes a
    // *sibling* commit to the same auto branch. A plain push would be
    // non-fast-forward rejected; the safe push must succeed and the branch must
    // carry the second commit.
    let tmp = tempfile::tempdir().expect("tmpdir");
    let (origin, work) = setup(tmp.path());

    std::fs::write(work.join("added.rs"), "fn v1() {}\n").expect("write v1");
    assert_eq!(
        commit_and_push_v1("brf_rework", "auto(brf_rework): v1", &work).expect("first push"),
        CommitAndPushOutcome::Pushed
    );

    // Simulate a fresh rework attempt: a new clone of origin's base, a different
    // edit, then a second publish of the same brief.
    let work2 = tmp.path().join("workspace2");
    git(
        &[
            "clone",
            origin.to_str().expect("p"),
            work2.to_str().expect("p"),
        ],
        tmp.path(),
    );
    git(&["config", "user.email", "coder@test"], &work2);
    git(&["config", "user.name", "coder"], &work2);
    std::fs::write(work2.join("added.rs"), "fn v2() {}\n").expect("write v2");
    assert_eq!(
        commit_and_push_v1("brf_rework", "auto(brf_rework): v2", &work2).expect("rework push"),
        CommitAndPushOutcome::Pushed
    );

    // The auto branch now carries the SECOND attempt's content.
    let branch = auto_branch("brf_rework");
    let show = Command::new("git")
        .args(["show", &format!("{branch}:added.rs")])
        .current_dir(&origin)
        .output()
        .expect("git show");
    assert!(
        show.status.success(),
        "rework re-push must update the auto branch: {}",
        String::from_utf8_lossy(&show.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&show.stdout), "fn v2() {}\n");
}
