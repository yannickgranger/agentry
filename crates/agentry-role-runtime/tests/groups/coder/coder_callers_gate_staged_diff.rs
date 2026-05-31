//! Regression test for #717: the coder's pre-commit callers gate must diff the
//! staged INDEX against the merge-base with `origin/<base>`, NOT the committed
//! `origin/<base>...HEAD` range.
//!
//! The callers gate (`run_pre_commit_callers_gate`) runs at step 5b — BEFORE
//! the coder's `git commit` at step 6 — so on a first attempt the work is
//! staged-but-uncommitted and the committed range is empty. The gate then sees
//! an empty diff, finds no new pub items, and passes trivially (fails OPEN):
//! new pub items with zero callers — the split-brain signal this gate exists to
//! catch — sail through unchecked. This is the non-blocking sibling of the #715
//! self-review empty-diff bug already fixed at that call site by #716.
//!
//! The fix switches the gate's diff source to `git_diff_cached_against_base`,
//! which runs `git diff --cached --merge-base origin/<base>`. The coder
//! runner's helper is a private `bin` fn, so — following the #715/#716
//! precedent in `coder_self_review_staged_diff.rs` — the contract is pinned at
//! the git level the gate shells out to.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn unique_tempdir(tag: &str) -> PathBuf {
    tempfile::Builder::new()
        .prefix(&format!("agentry-717-test-{tag}-"))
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
fn callers_gate_sees_staged_new_pub_item_that_committed_range_misses() {
    let work = init_repo();

    // Stage a NEW file containing a `pub fn` WITHOUT committing — mirrors the
    // coder at callers-gate time (step 5b): the work is `git add`ed but the
    // `git commit` at step 6 hasn't run yet.
    std::fs::write(work.join("new.rs"), "pub fn added() {}\n").expect("write new");
    git(&work, &["add", "new.rs"]);

    // The old `git_diff_against_base` form (committed range) is EMPTY — so the
    // gate parsed zero new pub items and failed OPEN, missing the new pub fn.
    let committed = git_stdout(&work, &["diff", "origin/develop...HEAD"]);
    assert!(
        committed.trim().is_empty(),
        "committed range should be empty pre-commit; got:\n{committed}"
    );

    // The fix form (staged index vs merge-base) SEES the staged new pub item,
    // so the callers gate now inspects it.
    let staged = git_stdout(
        &work,
        &["diff", "--cached", "--merge-base", "origin/develop"],
    );
    assert!(
        !staged.trim().is_empty(),
        "staged-vs-merge-base diff must be non-empty pre-commit; got:\n{staged}"
    );
    assert!(
        staged.contains("new.rs") && staged.contains("pub fn added()"),
        "staged-vs-merge-base must surface the new pub fn; got:\n{staged}"
    );
}
