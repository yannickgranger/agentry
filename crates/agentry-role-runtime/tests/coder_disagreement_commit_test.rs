//! Tests for `commit_disagreement_work` (brief work #614).
//!
//! Self-review disagreement path must commit staged work before the
//! coder runner emits `done failed cause=self_review_disagreed`, so
//! captain decide accept hands downstream roles a HEAD diff and not
//! an empty index. See lib.rs `commit_disagreement_work` doc.

use agentry_role_runtime::commit_disagreement_work;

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

    let sha = commit_disagreement_work("brf_test", "Test brief", &work)
        .expect("commit_disagreement_work should succeed when index has staged work");

    let after = head_sha(&work);
    assert_eq!(sha, after, "returned sha should match new HEAD");
    assert_ne!(
        after, initial,
        "HEAD should have advanced past the initial commit"
    );
}

#[test]
fn commit_disagreement_work_fails_with_empty_index() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let work = init_repo_with_head(temp.path());

    let err = commit_disagreement_work("brf_test", "Test brief", &work)
        .expect_err("commit_disagreement_work should fail when nothing is staged");

    let low = err.to_lowercase();
    assert!(
        low.contains("nothing to commit") || low.contains("no changes added"),
        "error should mention empty-index reason; got: {err}"
    );
}
