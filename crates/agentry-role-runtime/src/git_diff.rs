//! Git working-tree and diff orchestration for runner pre-pass and
//! disagreement workflows.
//!
//! ## Pure-parser vs git-adapter distinction
//!
//! This module owns two families of helpers that must not be confused:
//!
//! - **Pure parsers** — functions that operate only on bytes / strings already
//!   in memory, performing no I/O. The canonical example is
//!   [`changed_rs_files`]: it scans `+++ b/<path>.rs` headers in a unified
//!   diff string and has no filesystem or subprocess dependency. These are
//!   directly unit-testable without any git installation.
//!
//! - **Git adapters** — functions that shell out to `git` and parse its
//!   output. The canonical example is [`changed_rs_files_via_git`]: it
//!   invokes `git diff --name-only origin/<base>...HEAD` and returns the
//!   filtered result. These require a git working tree and a live subprocess.
//!
//! This distinction is load-bearing for the DiffOnly filter work planned in
//! S3 (see `.audits/agentry-role-runtime/03-rfc.md ## D1 module map row
//! src/git_diff.rs` and `## D8 S1a acceptance criterion`): the DiffOnly
//! path needs to substitute a pure-parser call for the git-adapter call
//! without touching surrounding logic, which is only safe when the two
//! families live in the same module with clear naming.

use std::path::Path;
use std::process::{Command, Stdio};

/// True iff `<workspace>/.git` exists as a directory (full clone) or file
/// (worktree).
pub fn workspace_is_git_repo(workspace: &str) -> bool {
    let dot_git = std::path::Path::new(workspace).join(".git");
    dot_git.is_dir() || dot_git.is_file()
}

/// Extract the set of `*.rs` paths the diff touches by scanning the unified
/// diff's `+++ b/<path>.rs` headers. Mirrors bash:
///   `grep -E '^\+\+\+ b/.*\.rs$' /tmp/diff.patch | sed 's|^\+\+\+ b/||'`
pub fn changed_rs_files(diff_text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in diff_text.lines() {
        if let Some(rest) = line.strip_prefix("+++ b/") {
            if rest.ends_with(".rs") {
                out.push(rest.to_string());
            }
        }
    }
    out
}

pub(crate) fn changed_rs_files_via_git(
    workspace: &Path,
    base_branch: &str,
) -> Result<Vec<String>, String> {
    let out = Command::new("git")
        .arg("diff")
        .arg("--name-only")
        .arg(format!("origin/{base_branch}...HEAD"))
        .current_dir(workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("spawn git diff: {e}"))?;
    if !out.status.success() {
        return Err(format!("git diff exit {:?}", out.status.code()));
    }
    let s = String::from_utf8_lossy(&out.stdout);
    Ok(s.lines()
        .filter(|line| {
            line.ends_with(".rs") && !line.starts_with("tests/") && !line.contains("/tests/")
        })
        .map(|l| l.to_string())
        .collect())
}

/// Probe whether the working tree (including untracked files) has any
/// changes at all, across all file extensions. Used by the coder
/// exitpoint to detect a true no-op short-circuit before deciding
/// whether to run the brief's authoritative `acceptance` command.
///
/// Runs `git status --porcelain --untracked-files=all` from
/// `workspace`. Returns `Ok(true)` when at least one non-empty
/// trimmed line is present in stdout, `Ok(false)` when the working
/// tree is clean, and `Err(_)` on spawn failure or non-zero git exit
/// (caller falls back to the full gate path — fail safe, do not
/// bypass on probe error).
pub fn working_tree_has_any_changes_in(workspace: &std::path::Path) -> Result<bool, String> {
    let out = Command::new("git")
        .arg("status")
        .arg("--porcelain")
        .arg("--untracked-files=all")
        .current_dir(workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("spawn git status: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git status exit {:?}: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .any(|line| !line.trim().is_empty()))
}

/// List the working tree's changed `*.rs` paths (modified, added, or
/// untracked), via `git status --porcelain --untracked-files=all` from
/// `workspace`. Used by the coder exitpoint's standalone-`rustfmt`
/// fallback (when `cargo fmt` is unavailable in the container) to format
/// exactly the files the coder touched — including new and test files,
/// which `cargo fmt --all` would also reformat. Returns `Err(_)` on spawn
/// failure or non-zero git exit; the caller treats fmt as best-effort and
/// fails safe. The porcelain parse is delegated to the pure
/// [`parse_porcelain_rs_paths`] so it is unit-testable without git.
pub fn working_tree_changed_rs_files_in(workspace: &Path) -> Result<Vec<String>, String> {
    let out = Command::new("git")
        .arg("status")
        .arg("--porcelain")
        .arg("--untracked-files=all")
        .current_dir(workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("spawn git status: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git status exit {:?}: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(parse_porcelain_rs_paths(&String::from_utf8_lossy(
        &out.stdout,
    )))
}

/// Pure parser: extract `*.rs` paths from `git status --porcelain` output.
/// Each entry is `XY <path>` — a two-column status code plus a space;
/// rename/copy entries render as `XY <old> -> <new>` and the new path is
/// taken. Quoted paths (git's `core.quotepath` for non-ASCII) are
/// unwrapped of their surrounding quotes. Pure (no I/O) so it is
/// unit-testable without a git working tree — see the module's
/// pure-parser / git-adapter distinction.
pub fn parse_porcelain_rs_paths(porcelain: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in porcelain.lines() {
        if line.len() < 4 {
            continue;
        }
        // Strip the `XY ` status prefix (two status columns + a space).
        let rest = &line[3..];
        // Rename/copy entries render as `<old> -> <new>`; keep the new path.
        let path = match rest.rsplit_once(" -> ") {
            Some((_, new)) => new,
            None => rest,
        };
        let path = path.trim().trim_matches('"');
        if path.ends_with(".rs") {
            out.push(path.to_string());
        }
    }
    out
}

/// Outcome of [`commit_disagreement_work`]. The empty-index case is
/// expected and benign (the coder's self-review classified the unapplied
/// verbs as deliberate disagreement, but the model did not actually stage
/// any work to commit), so it is a distinct `Ok` variant rather than a
/// hard error — `Err` is reserved for genuine git failures the caller
/// should surface as a warn event.
#[derive(Debug)]
pub enum CommitDisagreementOutcome {
    /// New HEAD sha after the marker commit landed.
    Committed(String),
    /// `git diff --cached --quiet` reported zero staged changes, so no
    /// commit was attempted. Caller should emit a distinct event and
    /// continue the disagreement-park flow.
    NothingStaged,
}

/// Commit any staged work in `workspace` with a marker message describing
/// the brief and noting it is parked for captain decision. Returns
/// [`CommitDisagreementOutcome::Committed`] with the new HEAD sha on
/// success, [`CommitDisagreementOutcome::NothingStaged`] when the index
/// is empty (probed via `git diff --cached --quiet`), or `Err` only for
/// genuine git failures (spawn error, non-empty index that still failed
/// to commit, rev-parse failure).
///
/// Used by the coder runner's `self_review_disagreed` exit path: without
/// this commit the staged index is left dangling and captain decide accept
/// hands downstream roles a workspace whose `git diff origin/<base>...HEAD`
/// is empty, which trips reviewer-claude's `cause: empty_diff` abort.
///
/// The empty-index probe is doctrine-distinct from `--allow-empty`: an
/// empty commit would still produce an empty HEAD diff downstream, and
/// would pollute history with a marker commit that adds nothing. We skip
/// the commit entirely in that case and leave the caller to surface the
/// distinct event.
///
/// Error-handling shape for the actual commit step mirrors the private
/// `git_commit` in `coder_claude_runner.rs` — failure blends stderr with
/// stdout so unusual git output (locks, hook failures, etc.) still
/// surfaces in the returned detail.
pub fn commit_disagreement_work(
    brief_id: &str,
    issue_title: &str,
    workspace: &std::path::Path,
) -> Result<CommitDisagreementOutcome, String> {
    // Probe the index first. `git diff --cached --quiet` returns:
    //   0 → no staged differences (empty index, benign)
    //   1 → staged differences present (proceed with commit)
    //   >1 → genuine git error (surface to caller)
    let probe = Command::new("git")
        .arg("diff")
        .arg("--cached")
        .arg("--quiet")
        .current_dir(workspace)
        .output()
        .map_err(|e| format!("spawn git diff --cached --quiet: {e}"))?;
    match probe.status.code() {
        Some(0) => return Ok(CommitDisagreementOutcome::NothingStaged),
        Some(1) => {}
        Some(code) => {
            return Err(format!(
                "git diff --cached --quiet exit {code}: {}",
                String::from_utf8_lossy(&probe.stderr).trim()
            ));
        }
        None => {
            return Err(format!(
                "git diff --cached --quiet terminated by signal: {}",
                String::from_utf8_lossy(&probe.stderr).trim()
            ));
        }
    }

    let commit_msg = format!(
        "auto({brief_id}): {issue_title} [self_review_disagreed — awaiting captain decide]"
    );
    let out = Command::new("git")
        .arg("commit")
        .arg("-m")
        .arg(&commit_msg)
        .current_dir(workspace)
        .output()
        .map_err(|e| format!("spawn git commit: {e}"))?;
    if !out.status.success() {
        let mut combined = out.stderr;
        if !out.stdout.is_empty() {
            combined.extend_from_slice(b"\n---stdout---\n");
            combined.extend_from_slice(&out.stdout);
        }
        return Err(String::from_utf8_lossy(&combined).into_owned());
    }
    let sha = Command::new("git")
        .arg("rev-parse")
        .arg("HEAD")
        .current_dir(workspace)
        .output()
        .map_err(|e| format!("spawn git rev-parse HEAD: {e}"))?;
    if !sha.status.success() {
        return Err(String::from_utf8_lossy(&sha.stderr).into_owned());
    }
    Ok(CommitDisagreementOutcome::Committed(
        String::from_utf8_lossy(&sha.stdout).trim().to_string(),
    ))
}

/// Push the current HEAD branch to origin. Called by the daemon AFTER
/// commit_disagreement_work succeeds with Committed(_) outcome, so the
/// disagreement-park work survives even if the local worktree is GC'd.
/// Separated from commit_disagreement_work so tests that use local-only
/// tempdir repos continue to pass (push is only meaningful with a remote).
/// Returns Err if origin is not configured or push fails.
pub fn push_disagreement_branch(brief_id: &str, workspace: &std::path::Path) -> Result<(), String> {
    // #1365 S4 / #1391: the disagreement-park push targets the brief-owned
    // branch and shares the coder ship-path safe push. See
    // [`push_brief_auto_branch`].
    push_brief_auto_branch(brief_id, workspace)
}

/// Push the brief-owned `auto/<brief_id>` branch to origin with the safe push
/// the coder ship-path uses — `--force-with-lease` (a re-push is a
/// non-fast-forward sibling, #1356/#1357) and `http.sslVerify=false`
/// (agency.lab serves a self-signed cert absent from the container CA bundle,
/// #1341/#1344). A best-effort fetch first establishes the force-with-lease
/// baseline; it is ignored on the first push when the branch does not yet
/// exist remotely. The branch name goes through the `auto_branch` constructor
/// so the arch-ban-auto-branch-literal fence holds (#006c77d). Single source
/// of truth for both the v1+ ship handoff ([`commit_and_push_v1`], #1392) and
/// the disagreement-park push ([`push_disagreement_branch`], #1365 S4) — one
/// push path, no split-brain.
fn push_brief_auto_branch(brief_id: &str, workspace: &std::path::Path) -> Result<(), String> {
    let branch = orchestrator_types::brief::auto_branch(brief_id);
    let _ = Command::new("git")
        .args(["-c", "http.sslVerify=false", "fetch", "origin", &branch])
        .current_dir(workspace)
        .output();
    // Push the current commit to the remote auto branch via an explicit
    // `HEAD:<branch>` refspec, so the push does not require a *local* branch
    // named `auto/<brief_id>` — the coder commits on the base branch it was
    // cloned onto, not on the auto branch (the disagreement-park path is on
    // the auto branch, where `HEAD:<branch>` is equivalent).
    let head_refspec = format!("HEAD:{branch}");
    let args = crate::pr_rebaser::push_force_with_lease_args(&head_refspec);
    let argv: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = Command::new("git")
        .args(&argv)
        .current_dir(workspace)
        .output()
        .map_err(|e| format!("spawn git push for brief {brief_id}: {e}"))?;
    if !out.status.success() {
        let mut combined = out.stderr;
        if !out.stdout.is_empty() {
            combined.extend_from_slice(b"\n---stdout---\n");
            combined.extend_from_slice(&out.stdout);
        }
        return Err(String::from_utf8_lossy(&combined).into_owned());
    }
    Ok(())
}

/// Outcome of [`commit_and_push_v1`]. The clean-tree case is a distinct
/// variant, not an `Ok(())`: a v1+ coder that produced no edits would leave
/// downstream reading an empty diff, so the caller surfaces it rather than
/// reporting a successful publish.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitAndPushOutcome {
    /// A commit was created and pushed to `origin/auto/<brief_id>`.
    Pushed,
    /// `git add -A` left nothing staged — no edits to publish.
    NothingToCommit,
}

/// v1+ exitpoint of the git-remote-as-bus handoff (#1392): stage the coder's
/// working-tree edits, commit them, and push to the brief-owned
/// `auto/<brief_id>` branch on origin — the shared "bus" every downstream role
/// fetches from. Under the ephemeral container lifecycle each downstream role
/// is born at `origin/<base>` with none of the coder's edits, so if the coder
/// does not publish here the diff is empty and reviewer-claude aborts
/// `cause:empty_diff_after_retry`, blocking every v1+ brief. Returns
/// [`CommitAndPushOutcome::NothingToCommit`] on a clean tree (the caller
/// decides how to surface "coder produced no changes"); `Err` on git failure.
pub fn commit_and_push_v1(
    brief_id: &str,
    message: &str,
    workspace: &std::path::Path,
) -> Result<CommitAndPushOutcome, String> {
    let add = Command::new("git")
        .args(["add", "-A"])
        .current_dir(workspace)
        .output()
        .map_err(|e| format!("spawn git add for brief {brief_id}: {e}"))?;
    if !add.status.success() {
        return Err(format!(
            "git add -A failed for brief {brief_id}: {}",
            String::from_utf8_lossy(&add.stderr)
        ));
    }
    // `git diff --cached --quiet` exits 0 when nothing is staged, 1 when there
    // are staged changes — the inverse of "has edits to publish".
    let staged = Command::new("git")
        .args(["diff", "--cached", "--quiet"])
        .current_dir(workspace)
        .output()
        .map_err(|e| format!("spawn git diff --cached for brief {brief_id}: {e}"))?;
    if staged.status.success() {
        return Ok(CommitAndPushOutcome::NothingToCommit);
    }
    let commit = Command::new("git")
        .args(["commit", "-m", message])
        .current_dir(workspace)
        .output()
        .map_err(|e| format!("spawn git commit for brief {brief_id}: {e}"))?;
    if !commit.status.success() {
        let mut combined = commit.stderr;
        if !commit.stdout.is_empty() {
            combined.extend_from_slice(b"\n---stdout---\n");
            combined.extend_from_slice(&commit.stdout);
        }
        return Err(format!(
            "git commit failed for brief {brief_id}: {}",
            String::from_utf8_lossy(&combined)
        ));
    }
    push_brief_auto_branch(brief_id, workspace)?;
    Ok(CommitAndPushOutcome::Pushed)
}

/// Outcome of [`poll_diff_until_nonempty`].
#[derive(Debug, PartialEq, Eq)]
pub enum DiffPollOutcome {
    /// A non-empty diff was observed on attempt `attempts` (1-based).
    Found { bytes: usize, attempts: u32 },
    /// Every attempt returned an empty diff; the caller should treat this as a
    /// genuine no-op rather than a transient worktree-settling race.
    EmptyAfterRetries { attempts: u32 },
}

/// Poll a diff-producing closure until it returns a non-empty string or
/// `max_attempts` is exhausted, sleeping `interval` between attempts.
///
/// reviewer-claude reads its review diff within ~14s of container spawn,
/// sometimes before the shared brief worktree's HEAD has settled onto the
/// committed branch — the diff is momentarily empty while a parallel
/// reviewer-mechanical, reading later, sees it (#710). A single empty read is
/// therefore not proof of a no-op; poll until the worktree settles. Only a
/// diff that stays empty across every attempt is a genuine no-op
/// ([`DiffPollOutcome::EmptyAfterRetries`]). A `fetch` error short-circuits
/// (the caller surfaces it as `git_diff_failed`, distinct from empty).
pub fn poll_diff_until_nonempty<F>(
    mut fetch: F,
    max_attempts: u32,
    interval: std::time::Duration,
) -> Result<(String, DiffPollOutcome), String>
where
    F: FnMut() -> Result<String, String>,
{
    let mut attempts = 0;
    loop {
        attempts += 1;
        let diff = fetch()?;
        if !diff.is_empty() {
            let bytes = diff.len();
            return Ok((diff, DiffPollOutcome::Found { bytes, attempts }));
        }
        if attempts >= max_attempts {
            return Ok((
                String::new(),
                DiffPollOutcome::EmptyAfterRetries { attempts },
            ));
        }
        std::thread::sleep(interval);
    }
}

/// Probe whether the diff between `origin/<base_branch>` and `HEAD`
/// touches zero `.rs` files. Used by the coder exitpoint to skip the
/// .rs-specific cargo gates (fmt) on diffs that contain only docs,
/// config, or JSON. Acceptance still runs regardless of the probe.
///
/// Runs `git diff --name-only origin/<base>...HEAD -- *.rs` from
/// `workspace`. Returns `Ok(true)` when the output is empty after
/// trimming, `Ok(false)` when at least one `.rs` path is listed, and
/// `Err(_)` on spawn failure or non-zero git exit (caller falls back
/// to the full gate path — fail safe, do not bypass on probe error).
pub fn diff_has_no_rs_files_in(
    workspace: &std::path::Path,
    base_branch: &str,
) -> Result<bool, String> {
    // A .rs file counts as changed if EITHER:
    //   (a) the working tree / index has any .rs modification or new untracked
    //       file (`git status --porcelain -uall`), OR
    //   (b) HEAD already has committed .rs deltas vs `origin/<base>`
    //       (`git diff origin/<base>...HEAD`).
    //
    // At coder exitpoint time the agent's edits are typically uncommitted, so
    // (a) is the load-bearing check. (b) preserves the committed-but-not-pushed
    // case for briefs that loop through rework and accumulate commits before
    // re-entering exitpoint.
    //
    // Returns Ok(true) only when BOTH probes return empty.

    let status_out = Command::new("git")
        .arg("status")
        .arg("--porcelain")
        .arg("--untracked-files=all")
        .arg("--")
        .arg("*.rs")
        .current_dir(workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("spawn git status: {e}"))?;
    if !status_out.status.success() {
        return Err(format!(
            "git status exit {:?}: {}",
            status_out.status.code(),
            String::from_utf8_lossy(&status_out.stderr).trim()
        ));
    }
    if !String::from_utf8_lossy(&status_out.stdout)
        .trim()
        .is_empty()
    {
        return Ok(false);
    }

    let diff_out = Command::new("git")
        .arg("diff")
        .arg("--name-only")
        .arg(format!("origin/{base_branch}...HEAD"))
        .arg("--")
        .arg("*.rs")
        .current_dir(workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("spawn git diff: {e}"))?;
    if !diff_out.status.success() {
        return Err(format!(
            "git diff exit {:?}: {}",
            diff_out.status.code(),
            String::from_utf8_lossy(&diff_out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&diff_out.stdout).trim().is_empty())
}

/// Return `true` iff `finding` points to a line present in the
/// `added_lines` map produced by [`parse_diff_added_lines`]. Findings
/// with a missing `file` or `line` field return `false` — an unlocalised
/// finding cannot be diff-scoped. Not yet wired into any production
/// caller; S3b will call this from `run_fence`.
// S3b (per-site DiffOnly filter) is the future consumer — see #1098.
#[allow(dead_code)]
pub(crate) fn is_in_diff(
    finding: &orchestrator_types::ReviewFinding,
    added_lines: &std::collections::BTreeMap<String, std::collections::BTreeSet<u32>>,
) -> bool {
    let Some(file) = &finding.file else {
        return false;
    };
    let Some(line) = finding.line else {
        return false;
    };
    added_lines.get(file).is_some_and(|ls| ls.contains(&line))
}

/// Parse a `git diff --unified=0 <range>` text into a map from new-file
/// path to the set of new-file line numbers added by the diff. Used by
/// the orphan-pub stage to filter pub-surface output down to items
/// actually introduced by this brief.
///
/// Hunk headers carry the new-file start line as `+c[,d]`; with `-U0`
/// there are no context lines, so each `+`-prefixed line is at the
/// running counter and `-`-prefixed lines do not advance it.
pub fn parse_diff_added_lines(
    diff: &str,
) -> std::collections::BTreeMap<String, std::collections::BTreeSet<u32>> {
    let mut map: std::collections::BTreeMap<String, std::collections::BTreeSet<u32>> =
        std::collections::BTreeMap::new();
    let mut cur_file: Option<String> = None;
    let mut cur_line: u32 = 0;
    for raw in diff.lines() {
        match classify_span(raw) {
            DiffSpan::NewFile(path) => cur_file = Some(path),
            DiffSpan::DeletedFile => cur_file = None,
            DiffSpan::HunkHeader => {
                if let Some(start) = parse_hunk_target_start(raw) {
                    cur_line = start;
                }
            }
            DiffSpan::Metadata => {}
            DiffSpan::Body => {
                if let Some(file) = &cur_file {
                    cur_line = apply_span_body_line(raw, file, cur_line, &mut map);
                }
            }
        }
    }
    map
}

/// Classification of a single raw `git diff` line. Keeps the per-line
/// dispatch in `parse_diff_added_lines` flat (one `match`) instead of
/// a long chain of `starts_with` guards.
enum DiffSpan {
    /// `+++ b/<path>` — start of a new file section.
    NewFile(String),
    /// `+++ /dev/null` — file was deleted; suppress body lines.
    DeletedFile,
    /// `@@ -a[,b] +c[,d] @@ ...` — hunk header; caller parses the start.
    HunkHeader,
    /// Diff envelope metadata to skip (`---`, `+++` for the old-file side,
    /// `diff --git`, `index`, `Binary files differ`, etc.).
    Metadata,
    /// A body line (`+`, `-`, or context) under the current file.
    Body,
}

/// Bucket a raw diff line into a `DiffSpan` variant. Pure — no side effects.
fn classify_span(raw: &str) -> DiffSpan {
    if let Some(rest) = raw.strip_prefix("+++ b/") {
        return DiffSpan::NewFile(rest.to_string());
    }
    if raw.starts_with("+++ /dev/null") {
        return DiffSpan::DeletedFile;
    }
    if raw.starts_with("@@") {
        return DiffSpan::HunkHeader;
    }
    // `+++` / `---` envelope lines (old-file side, /dev/null on the minus
    // side, etc.) are not body content even when prefixed with `+`/`-`.
    if raw.starts_with("+++") || raw.starts_with("---") {
        return DiffSpan::Metadata;
    }
    DiffSpan::Body
}

/// Parse the new-file start line from a hunk header `@@ -a[,b] +c[,d] @@ ...`.
/// Returns `Some(c)` on success, `None` if the header lacks a `+` token.
/// On a present-but-unparseable token (e.g. `+,`), returns `Some(0)` — the
/// same fallback the inlined `unwrap_or(0)` produced.
fn parse_hunk_target_start(raw: &str) -> Option<u32> {
    let plus_idx = raw.find('+')?;
    let after = &raw[plus_idx + 1..];
    let token: String = after
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == ',')
        .collect();
    let start: u32 = token
        .split(',')
        .next()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    Some(start)
}

/// Apply one diff body line for `file` at `cur_line`, updating `map` for
/// `+` lines and returning the next `cur_line`. `-` lines do not advance
/// the new-file counter; anything else is treated as a context line
/// (permissive — `--unified=0` should not emit any).
fn apply_span_body_line(
    raw: &str,
    file: &str,
    cur_line: u32,
    map: &mut std::collections::BTreeMap<String, std::collections::BTreeSet<u32>>,
) -> u32 {
    let Some(byte) = raw.as_bytes().first() else {
        return cur_line;
    };
    match *byte {
        b'+' => {
            map.entry(file.to_string()).or_default().insert(cur_line);
            cur_line.saturating_add(1)
        }
        b'-' => cur_line,
        _ => cur_line.saturating_add(1),
    }
}
