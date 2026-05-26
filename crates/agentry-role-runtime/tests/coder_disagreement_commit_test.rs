//! Tests for `commit_disagreement_work` (brief work #614).
//!
//! Self-review disagreement path must commit staged work before the
//! coder runner emits `done failed cause=self_review_disagreed`, so
//! captain decide accept hands downstream roles a HEAD diff and not
//! an empty index. See lib.rs `commit_disagreement_work` doc.

use agentry_role_runtime::git_diff::{commit_disagreement_work, CommitDisagreementOutcome};

fn git(dir: &std::path::Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("spawn git");
    assert!(
        out.status.success(),
        "git {args:?} failed in {dir:?}: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

fn init_repo_with_head(temp: &std::path::Path) -> std::path::PathBuf {
    let work = temp.join("work");
    std::fs::create_dir_all(&work).expect("mkdir work");
    git(&work, &["init", "-b", "main"]);
    git(&work, &["config", "user.email", "t@t"]);
    git(&work, &["config", "user.name", "t"]);
    git(&work, &["config", "commit.gpgsign", "false"]);
    std::fs::write(work.join("README.md"), "init\n").expect("write README");
    git(&work, &["add", "README.md"]);
    git(&work, &["commit", "-m", "init"]);
    work
}

fn head_sha(work: &std::path::Path) -> String {
    let out = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(work)
        .output()
        .expect("spawn git rev-parse");
    assert!(out.status.success(), "rev-parse failed");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[test]
fn commit_disagreement_work_advances_head_when_staged() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let work = init_repo_with_head(temp.path());
    let initial = head_sha(&work);

    git(&work, &["checkout", "-b", "feature"]);
    std::fs::write(work.join("new.txt"), "added by coder\n").expect("write new file");
    git(&work, &["add", "new.txt"]);

    let outcome = commit_disagreement_work("brf_test", "Test brief", &work)
        .expect("commit_disagreement_work should succeed when index has staged work");

    let sha = match outcome {
        CommitDisagreementOutcome::Committed(s) => s,
        CommitDisagreementOutcome::NothingStaged => {
            panic!("expected Committed outcome with staged work, got NothingStaged")
        }
    };

    let after = head_sha(&work);
    assert_eq!(sha, after, "returned sha should match new HEAD");
    assert_ne!(
        after, initial,
        "HEAD should have advanced past the initial commit"
    );
}

#[test]
fn commit_disagreement_work_returns_nothing_staged_when_empty_index() {
    // Empty-index is the benign no-op disagreement case: the
    // classification fired but the model did not stage anything. The
    // helper must report this distinctly (not as an Err) so the caller
    // can emit a calm event instead of a warn — and so HEAD is left
    // untouched (no --allow-empty pollution).
    let temp = tempfile::TempDir::new().expect("tempdir");
    let work = init_repo_with_head(temp.path());
    let before = head_sha(&work);

    let outcome = commit_disagreement_work("brf_test", "Test brief", &work)
        .expect("commit_disagreement_work should return Ok(NothingStaged) when index is empty");

    assert!(
        matches!(outcome, CommitDisagreementOutcome::NothingStaged),
        "expected NothingStaged outcome on empty index, got: {outcome:?}"
    );
    assert_eq!(
        head_sha(&work),
        before,
        "HEAD must not advance when nothing is staged (no --allow-empty)"
    );
}

#[test]
fn commit_disagreement_work_errs_when_workspace_is_not_a_repo() {
    // Genuine git failure must surface as Err so the caller can emit
    // the warn event. A plain directory with no .git fits that case:
    // the `git diff --cached --quiet` probe itself fails (exit code
    // 128), which is neither "0 → empty" nor "1 → staged".
    let temp = tempfile::TempDir::new().expect("tempdir");
    let plain = temp.path().join("plain");
    std::fs::create_dir_all(&plain).expect("mkdir plain");

    let err = commit_disagreement_work("brf_test", "Test brief", &plain)
        .expect_err("non-repo workspace should produce a genuine Err, not NothingStaged");

    assert!(
        !err.is_empty(),
        "error detail should be non-empty so the warn event has content"
    );
}

#[test]
fn push_disagreement_branch_pushes_to_local_bare_origin() {
    use agentry_role_runtime::git_diff::push_disagreement_branch;

    let bare_temp = tempfile::TempDir::new().expect("bare tempdir");
    let bare = bare_temp.path();
    let bare_init = std::process::Command::new("git")
        .arg("init")
        .arg("--bare")
        .arg(bare)
        .output()
        .expect("git init --bare");
    assert!(bare_init.status.success());

    let work_temp = tempfile::TempDir::new().expect("work tempdir");
    let work = init_repo_with_head(work_temp.path());
    git(
        &work,
        &[
            "remote",
            "add",
            "origin",
            bare.to_str().expect("bare path is valid UTF-8"),
        ],
    );
    git(&work, &["checkout", "-b", "auto/brf_test"]);
    std::fs::write(work.join("new.txt"), "data\n").expect("write");
    git(&work, &["add", "new.txt"]);
    let _ = commit_disagreement_work("brf_test", "Test", &work).expect("commit");

    let result = push_disagreement_branch("brf_test", &work);
    assert!(
        result.is_ok(),
        "push should succeed against local bare origin, got {result:?}"
    );

    // Verify the branch is now on the bare side.
    let ls = std::process::Command::new("git")
        .arg("--git-dir")
        .arg(bare)
        .arg("branch")
        .output()
        .expect("git branch on bare");
    assert!(String::from_utf8_lossy(&ls.stdout).contains("auto/brf_test"));
}
