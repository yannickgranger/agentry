//! Regression test for #715: the coder's pre-commit self-review must diff the
//! staged INDEX against the merge-base with `origin/<base>`, NOT the committed
//! `origin/<base>...HEAD` range.
//!
//! #639 v2 switched the self-review diff source to `origin/<base>...HEAD`
//! (committed-vs-base). But the coder's self-review runs BEFORE its `git
//! commit`, so on a first attempt the work is staged-but-uncommitted and the
//! committed range is empty — the review then false-flags every verb as
//! unapplied and the brief parks on `self_review_disagreed`. This blocked the
//! whole fleet once #639 v2 was deployed.
//!
//! The fix (`git_diff_cached_against_base`) runs `git diff --cached
//! --merge-base origin/<base>`. These tests pin the git-level invariant that
//! the chosen invocation captures staged-uncommitted work and stays anchored
//! to the branch-point even when `origin/<base>` advances. The coder runner's
//! helper is a private `bin` fn, so the contract is pinned at the git level it
//! shells out to.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn unique_tempdir(tag: &str) -> PathBuf {
    tempfile::Builder::new()
        .prefix(&format!("agentry-715-test-{tag}-"))
        .tempdir()
        .expect("mkdir")
        .keep()
}

fn run(cmd: &mut Command) {
    let out = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("spawn");
    assert!(
        out.status.success(),
        "{:?} failed: {}",
        cmd,
        String::from_utf8_lossy(&out.stderr)
    );
}

fn git(dir: &Path, args: &[&str]) {
    run(Command::new("git").args(args).current_dir(dir));
}

fn git_stdout(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .expect("spawn");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Synthetic repo: a `develop` branch pushed to a bare origin, then a `feature`
/// branch checked out off it. Returns the working-tree path.
fn init_repo() -> PathBuf {
    let bare = unique_tempdir("bare");
    run(Command::new("git").args(["init", "--bare"]).arg(&bare));

    let work = unique_tempdir("work");
    git(&work, &["init", "-b", "develop"]);
    git(&work, &["config", "user.email", "test@example.com"]);
    git(&work, &["config", "user.name", "Test"]);
    let bare_url = bare.to_string_lossy().into_owned();
    git(&work, &["remote", "add", "origin", &bare_url]);

    std::fs::write(work.join("base.txt"), "base\n").expect("write base");
    git(&work, &["add", "."]);
    git(&work, &["commit", "-m", "base"]);
    git(&work, &["push", "-u", "origin", "develop"]);

    git(&work, &["checkout", "-b", "feature"]);
    work
}

#[test]
fn cached_merge_base_sees_staged_uncommitted_work_that_committed_range_misses() {
    let work = init_repo();

    // Stage a new file WITHOUT committing — mirrors the coder at self-review
    // time (work is `git add`ed but the `git commit` hasn't run yet).
    std::fs::write(work.join("new.rs"), "fn added() {}\n").expect("write new");
    git(&work, &["add", "new.rs"]);

    // The #639 v2 form (committed range) is EMPTY — this is the bug.
    let committed = git_stdout(&work, &["diff", "origin/develop...HEAD"]);
    assert!(
        committed.trim().is_empty(),
        "committed range should be empty pre-commit; got:\n{committed}"
    );

    // The fix form (staged index vs merge-base) SEES the staged work.
    let staged = git_stdout(
        &work,
        &["diff", "--cached", "--merge-base", "origin/develop"],
    );
    assert!(
        staged.contains("new.rs") && staged.contains("fn added()"),
        "staged-vs-merge-base must surface the staged file; got:\n{staged}"
    );
}

#[test]
fn cached_merge_base_stays_anchored_when_origin_base_advances() {
    let work = init_repo();

    // Stage feature work without committing.
    std::fs::write(work.join("feature.rs"), "fn feature() {}\n").expect("write feature");
    git(&work, &["add", "feature.rs"]);

    // origin/develop advances independently (another PR merged) while this
    // brief is mid-flight.
    let other = unique_tempdir("other");
    let origin_url = git_stdout(&work, &["remote", "get-url", "origin"])
        .trim()
        .to_string();
    run(Command::new("git").args(["clone", &origin_url]).arg(&other));
    let other_repo = other.join(
        PathBuf::from(&origin_url)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
    );
    let clone_dir = if other_repo.join(".git").is_dir() {
        other_repo
    } else {
        // `git clone <bare> <dir>` clones INTO <dir> directly.
        other
    };
    git(&clone_dir, &["config", "user.email", "o@o.o"]);
    git(&clone_dir, &["config", "user.name", "Other"]);
    git(&clone_dir, &["checkout", "develop"]);
    std::fs::write(clone_dir.join("unrelated.txt"), "unrelated\n").expect("write unrelated");
    git(&clone_dir, &["add", "."]);
    git(&clone_dir, &["commit", "-m", "develop advances"]);
    git(&clone_dir, &["push", "origin", "develop"]);

    // Feature worktree fetches the advanced origin/develop.
    git(&work, &["fetch", "origin"]);

    // The merge-base form must still show ONLY the feature's staged work — no
    // spurious deletion of `unrelated.txt` (which a two-dot `--cached
    // origin/develop` would inject).
    let staged = git_stdout(
        &work,
        &["diff", "--cached", "--merge-base", "origin/develop"],
    );
    assert!(
        staged.contains("feature.rs"),
        "must surface the feature's staged work; got:\n{staged}"
    );
    assert!(
        !staged.contains("unrelated.txt"),
        "merge-base anchoring must NOT inject the advanced base's files; got:\n{staged}"
    );
}
