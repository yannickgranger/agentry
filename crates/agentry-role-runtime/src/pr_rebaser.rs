//! Pure helpers for the pr-rebaser-runner binary (EPIC #161 wave-bash port).
//! Lives in the lib crate so the test crate at
//! `crates/agentry-role-runtime/tests/pr_rebaser_runner_test.rs` can reach
//! them without touching the `src/bin/` file (the
//! `arch-ban-inline-cfg-test-in-src` rule forbids inline `#[cfg(test)]`
//! modules under `src/`).

use serde_json::{json, Value};

use crate::bundle::pointer_str;

/// Parsed brief payload for the pr-rebaser-agentry role. Fields come from
/// the chained brief that ci-watcher emitted into the workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RebaserPayload {
    pub target_repo: String,
    pub pr_number: i64,
    pub branch: String,
    pub base_branch: String,
    pub forge_host: String,
}

/// Reason a payload was rejected. The runner maps each to an error event
/// before going `done failed`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PayloadError {
    MissingBranch,
    /// `brief.payload.forge_host` absent or empty. Post-#588 the daemon's
    /// spawner cascade guarantees this field; missing here means the daemon
    /// failed to inject it, not that we should fall back.
    MissingForgeHost,
}

impl PayloadError {
    /// Stable `cause` slug for the runner's `done failed` reason.
    #[must_use]
    pub fn cause(&self) -> &'static str {
        match self {
            Self::MissingBranch => "branch_missing_in_bundle",
            Self::MissingForgeHost => "forge_host_missing_in_bundle",
        }
    }
}

/// Failure cause emitted on `done failed` by the pr-rebaser runner
/// (issues #1176, #1189). Each variant maps to a single failure site in
/// `pr_rebaser_runner.rs::main`; the slug becomes the `DoneReason.cause`
/// the spawner propagates onto `Verdict.reason` as `cause:<slug>`.
///
/// Closes the silent-fail surface where the runner emitted
/// `EventVerdict::Failed` with `reason: None`, leaving operators staring
/// at `detail: pr-rebaser-agentry verdict=Failed` with no diagnostic.
/// The matching `emit_event` calls also stay; the cause is the
/// machine-readable handle, the event payload is the human-readable
/// detail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureCause {
    /// `/workspace` has no `.git` directory — daemon-side workspace
    /// materialization didn't produce a checkout.
    WorkspaceMissing,
    /// `std::env::set_current_dir(/workspace)` returned `Err` — kernel
    /// rejected the cwd change. Symptomatic of a vanished mount.
    CdWorkspaceFailed,
    /// `git fetch origin <base_branch>` returned non-zero exit.
    GitFetchBaseFailed,
    /// `git fetch origin <branch>` returned non-zero exit.
    GitFetchBranchFailed,
    /// `git checkout <branch>` returned non-zero exit.
    GitCheckoutFailed,
    /// `git rebase` could not be spawned (`std::io::Error` on
    /// `Command::output`).
    GitRebaseSpawnFailed,
    /// `git rebase` exited non-zero with no unmerged files —
    /// non-conflict failure (corrupt index, etc.).
    GitRebaseFatal,
    /// `GITEA_TOKEN` env var absent or empty — cannot authenticate the
    /// `git push` against the forge.
    GiteaTokenMissing,
    /// `git push --force-with-lease` returned non-zero. Typical causes:
    /// stale lease (concurrent push to the same branch) or permission
    /// denied.
    GitPushFailed,
    /// `git push` could not be spawned.
    GitPushSpawnFailed,
}

impl FailureCause {
    /// Stable `cause` slug for the runner's `done failed` reason. These
    /// strings are part of the operator-facing observability surface;
    /// changing them silently breaks log-grep, dashboards, and any
    /// downstream classification.
    #[must_use]
    pub fn slug(&self) -> &'static str {
        match self {
            Self::WorkspaceMissing => "workspace_missing",
            Self::CdWorkspaceFailed => "cd_workspace_failed",
            Self::GitFetchBaseFailed => "git_fetch_base_failed",
            Self::GitFetchBranchFailed => "git_fetch_branch_failed",
            Self::GitCheckoutFailed => "git_checkout_failed",
            Self::GitRebaseSpawnFailed => "git_rebase_spawn_failed",
            Self::GitRebaseFatal => "git_rebase_fatal",
            Self::GiteaTokenMissing => "gitea_token_missing",
            Self::GitPushFailed => "git_push_failed",
            Self::GitPushSpawnFailed => "git_push_spawn_failed",
        }
    }
}

/// Extract the rebaser inputs from a startup bundle JSON value.
///
/// forge_host is daemon-populated at spawn (substrate guarantee post-#588);
/// runner errors hard if absent.
pub fn parse_rebaser_payload(bundle: &Value) -> Result<RebaserPayload, PayloadError> {
    let target_repo = match pointer_str(bundle, "/brief/payload/target_repo") {
        "" => "yg/agentry".to_string(),
        s => s.to_string(),
    };
    let pr_number = bundle
        .pointer("/brief/payload/pr_number")
        .and_then(|v| {
            v.as_i64()
                .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        })
        .unwrap_or(0);
    let branch = pointer_str(bundle, "/brief/payload/branch").to_string();
    let base_branch = match pointer_str(bundle, "/brief/payload/base_branch") {
        "" => "develop".to_string(),
        s => s.to_string(),
    };
    let forge_host = match pointer_str(bundle, "/brief/payload/forge_host") {
        "" => return Err(PayloadError::MissingForgeHost),
        s => s.to_string(),
    };

    if branch.is_empty() {
        return Err(PayloadError::MissingBranch);
    }
    Ok(RebaserPayload {
        target_repo,
        pr_number,
        branch,
        base_branch,
        forge_host,
    })
}

/// Compose the token-bearing https remote URL the rebaser uses for `git
/// push --force-with-lease`. Mirrors the established forge pattern
/// (`https://oauth2:<token>@<host>/<owner>/<repo>.git`).
pub fn compose_remote_url(forge_host: &str, target_repo: &str, token: &str) -> String {
    format!("https://oauth2:{token}@{forge_host}/{target_repo}.git")
}

/// Parse `git status --porcelain=v2 -uno` output into the list of unmerged
/// paths. Mirrors the bash:
///
/// ```sh
/// printf '%s\n' "$status_out" | awk '/^u / {print $NF}'
/// ```
///
/// In porcelain v2, conflict entries start with `u ` (lowercase u) and the
/// LAST whitespace-delimited token is the path.
pub fn parse_unmerged_files(status_porcelain_v2: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in status_porcelain_v2.lines() {
        if let Some(rest) = line.strip_prefix("u ") {
            if let Some(path) = rest.split_whitespace().next_back() {
                out.push(path.to_string());
            }
        }
    }
    out
}

/// Build the argv for `git -c http.sslVerify=false push --force-with-lease
/// origin <branch>` so tests can lock the command shape independently of how
/// it's spawned. The `http.sslVerify=false` prefix matches the coder/shipper
/// git config — agency.lab serves a self-signed cert not in the container CA
/// bundle, so verification is disabled per-command (the `GIT_SSL_NO_VERIFY`
/// env path is not reliably honored; #1341/#1391). `--force-with-lease` makes a
/// rework re-push of the brief-owned `auto/<brief_id>` branch safe rather than
/// non-fast-forward rejected (#1356). Shared by the rebaser push and the
/// disagreement-park push (`git_diff::push_disagreement_branch`, #1365 S4).
pub fn push_force_with_lease_args(branch: &str) -> Vec<String> {
    vec![
        "-c".to_string(),
        "http.sslVerify=false".to_string(),
        "push".to_string(),
        "--force-with-lease".to_string(),
        "origin".to_string(),
        branch.to_string(),
    ]
}

/// Build the argv for the rebaser's `git rebase` onto `origin/<base_branch>`.
///
/// `--autostash` mirrors the shipper (`shipper_runner::pre_push_rebase_argv`,
/// #1597/#1598): the rebaser worktree can carry uncommitted scratch, and a
/// plain `git rebase` aborts `Fatal` on a dirty index
/// (`error: cannot rebase: your index contains uncommitted changes`) instead
/// of rebasing the committed branch. Stash-before / restore-after keeps the
/// rebase robust; genuine commit-content divergence still surfaces as a
/// [`RebaseOutcome::Conflict`].
pub fn rebase_onto_base_argv(base_branch: &str) -> Vec<String> {
    vec![
        "rebase".to_string(),
        "--autostash".to_string(),
        format!("origin/{base_branch}"),
    ]
}

/// Classify `git rebase` exit. `Success` only when exit code is 0.
/// Anything else is a failure — the caller separately inspects
/// `git status --porcelain=v2 -uno` to decide between conflict (Rework)
/// and non-conflict failure (Fatal).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RebaseOutcome {
    Success,
    Conflict,
    Fatal,
}

/// Construct the forge web URL for a PR.
/// `https://{forge_host}/{target_repo}/pulls/{pr_number}` mirrors the
/// `html_url` the forge returns in its PR-create response.
/// Used by the rebaser's handoff to carry `pr_url` in the same shape
/// the shipper emits (agent_contract.md ## RebaseOutcome).
pub fn build_pr_url(forge_host: &str, target_repo: &str, pr_number: i64) -> String {
    format!("https://{forge_host}/{target_repo}/pulls/{pr_number}")
}

/// Build the handoff message payload that the pr-rebaser emits to
/// `ci-watcher-agentry` after a successful rebase + push.
///
/// Matches the shipper's `emit_message` payload shape exactly —
/// `pr_number`, `pr_url`, `head_sha` — so the ci-watcher's
/// `find_shipper_message` lookup finds it via the same contract
/// (agent_contract.md ## RebaseOutcome, ## PrCreateResponse).
pub fn build_rebaser_handoff_payload(pr_number: i64, pr_url: &str, head_sha: &str) -> Value {
    json!({
        "pr_number": pr_number,
        "pr_url": pr_url,
        "head_sha": head_sha,
    })
}

/// Decide rebase outcome from the rebase exit code and porcelain status.
pub fn classify_rebase(exit_code: i32, status_porcelain_v2: &str) -> RebaseOutcome {
    if exit_code == 0 {
        return RebaseOutcome::Success;
    }
    if !parse_unmerged_files(status_porcelain_v2).is_empty() {
        RebaseOutcome::Conflict
    } else {
        RebaseOutcome::Fatal
    }
}
