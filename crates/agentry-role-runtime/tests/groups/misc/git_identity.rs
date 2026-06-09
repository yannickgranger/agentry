//! Regression test for the formatter git-identity bug (#1598).
//!
//! The `formatter-agentry` (`rust:1.96`) container set no git
//! `user.email`/`user.name`, so `commit_and_push_v1` staged the `cargo fmt`
//! reformat with `git add -A` but the `git commit` aborted on "Author identity
//! unknown", leaving a dirty index that stranded the shipper's `git rebase`.
//! The shared `ensure_git_identity` helper configures a local author identity
//! so a commit can never again fail on missing identity.

use agentry_role_runtime::git_diff::ensure_git_identity;

fn git(dir: &std::path::Path, args: &[&str]) -> std::process::Output {
    std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("spawn git")
}

#[test]
fn ensure_git_identity_sets_local_author() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let work = temp.path().join("work");
    std::fs::create_dir_all(&work).expect("mkdir work");
    assert!(
        git(&work, &["init", "-b", "main"]).status.success(),
        "git init must succeed"
    );

    ensure_git_identity(&work).expect("ensure_git_identity must set the identity");

    let email = git(&work, &["config", "user.email"]);
    let name = git(&work, &["config", "user.name"]);
    assert_eq!(
        String::from_utf8_lossy(&email.stdout).trim(),
        "agentry@agentry.lab",
        "ensure_git_identity must set local user.email"
    );
    assert_eq!(
        String::from_utf8_lossy(&name.stdout).trim(),
        "agentry",
        "ensure_git_identity must set local user.name"
    );
}
