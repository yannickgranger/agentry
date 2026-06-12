//! ci-watcher-runner — full role lifecycle for ci-watcher-agentry.
//!
//! EPIC #161 Wave 2 ports `CI_WATCHER_AGENTRY_SCRIPT` (~200 LoC bash
//! heredoc) to a Rust runner binary, mirroring the Wave 2 auditor pattern.
//! The role's `entrypoint_script` becomes a one-line shell wrapper that
//! execs `/usr/local/bin/ci-watcher-runner`.
//!
//! ## Phases (verbatim port of bash semantics)
//!
//! Read startup bundle on stdin; extract `brief.id`, `target_repo`,
//! `forge_host`. Locate the LAST shipper-agentry message in
//! `team_context.messages` via [`find_shipper_message`]; pull `pr_number`,
//! `head_sha`, `pr_url`. Validate `GITEA_TOKEN` and the shipper-routed
//! payload.
//!
//! Poll loop (default 300 × 5s = 25 min, overridable via
//! `AGENTRY_CI_WATCHER__MAX_POLLS`; #1349) does two GETs per iteration:
//!
//! - `pulls/<num>`: `state=="closed"` → `done shipped` (PR merged or
//!   replaced externally). `mergeable==false` → write
//!   `/workspace/pr_rebaser_brief.json`, emit `_chain_trigger` with
//!   `next_brief_refs`, `done shipped`.
//! - `commits/<sha>/status`: `success` → POST merge with up to 6 retries
//!   on transient 405/409 (10×attempt seconds backoff capped at 60, plus
//!   0..=9s jitter via [`rand_jitter`]); `failure|error` → emit Blocker
//!   finding with the full list of failing contexts (via
//!   [`all_failing_contexts`]) and `done rework_needed`;
//!   `pending|unknown|""` → sleep `POLL_SLEEP_SECS`s and re-poll; any other
//!   state → `done failed`.
//!
//! Loop exhausted → classify the last observed CI state and `done
//! rework_needed` (runner still pending, or status endpoint unreachable —
//! not a CI failure; #1212), never an unconditional `done failed`.
//!
//! `DoneGuard` covers any unwound path so the daemon always sees a
//! terminal `done` event (EPIC #161 B0 invariant).

use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use agentry_role_runtime::bundle::{pointer_str_or, read_bundle_value};
use agentry_role_runtime::ci_watcher_runner::{
    all_failing_contexts, build_rebaser_child_brief, ci_red_finding_message, classify_ci_failure,
    drive_poll_loop, find_shipper_message, has_parent_brief, rand_jitter, resolve_host_workspace,
    run_merge_retry_loop, AttemptResult, CiFailureKind, MergeRetryOutcome, PollExhaustOutcome,
};
use agentry_role_runtime::trace::{
    emit_done, emit_event, emit_finding, emit_infra_blocker, emit_message, mech_finding, DoneGuard,
};
use chrono::Utc;
use orchestrator_types::{DoneReason, EventVerdict};
use serde_json::{json, Value};

/// Default CI-wait poll budget. At [`POLL_SLEEP_SECS`]s per poll this is the
/// wall-clock the ci-watcher waits for forge CI to reach a terminal
/// conclusion before giving up. Sized above real forge CI duration (fmt +
/// clippy + test workspace + arch + graph-specs ≈ 11–15 min on a cold/loaded
/// runner, #1349) so a slow-but-passing PR is not declared not-shipped on
/// timing alone. 300 × 5s = 1500s (25 min).
const DEFAULT_MAX_POLLS: u32 = 300;
const POLL_SLEEP_SECS: u64 = 5;
const MERGE_MAX_RETRIES: u32 = 6;
const MERGE_BACKOFF_CAP_SECS: u64 = 60;

/// Resolve the CI-wait poll budget: `AGENTRY_CI_WATCHER__MAX_POLLS` when set
/// to a parseable non-zero `u32`, else [`DEFAULT_MAX_POLLS`]. The budget is
/// config, not a frozen constant (#1349) — forge CI duration tracks runner
/// load, so the operator tunes the wait without a rebuild.
fn max_polls() -> u32 {
    std::env::var("AGENTRY_CI_WATCHER__MAX_POLLS")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(DEFAULT_MAX_POLLS)
}

fn main() {
    if agentry_role_runtime::build_provenance::handle_version_flag() {
        std::process::exit(0);
    }
    let _guard = DoneGuard::new();
    run();
}

/// Setup parsed from the startup bundle: ids/strings stable across the
/// poll loop. Extracted from `main` so the body of `run` is sequential.
struct WatchContext {
    brief_id: String,
    target_repo: String,
    forge_host: String,
    owner: String,
    repo_name: String,
    host_workspace: String,
    pr_number: i64,
    pr_url: String,
    head_sha: String,
    /// True when the brief carries `parent_brief` — i.e. this watcher is
    /// running inside a rebaser topology. Used to enforce the single-shot
    /// rebaser bound (agent_contract.md ## RebaseOutcome).
    is_chained_child: bool,
}

/// What to do at the end of one poll iteration.
enum LoopAction {
    /// Sleep + continue to the next iteration (transient/`pending`).
    Continue,
    /// Terminal — caller `return`s; the helper has already emitted the
    /// appropriate `done` event.
    Terminate,
}

/// Phase boundary between `main` (version-flag + DoneGuard) and the
/// actual work. Builds the [`WatchContext`] and drives the poll loop.
fn run() {
    let bundle = match read_bundle_value() {
        Ok(v) => v,
        Err(e) => {
            emit_event(json!({
                "error": "failed to parse startup bundle",
                "detail": e.to_string(),
            }));
            emit_done(
                EventVerdict::Failed,
                Some(DoneReason {
                    cause: "bundle_parse_failed".into(),
                    exit_code: None,
                    disagreements: Vec::new(),
                }),
            );
            return;
        }
    };

    let ctx = match build_watch_context(&bundle) {
        Some(c) => c,
        None => return,
    };

    emit_event(json!({
        "msg": "ci-watcher starting",
        "pr_number": ctx.pr_number,
        "head_sha": ctx.head_sha,
        "pr_url": ctx.pr_url,
    }));

    let token = match read_token() {
        Some(t) => t,
        None => return,
    };

    let pr_url_api = format!(
        "https://{}/api/v1/repos/{}/{}/pulls/{}",
        ctx.forge_host, ctx.owner, ctx.repo_name, ctx.pr_number
    );
    let status_url = format!(
        "https://{}/api/v1/repos/{}/{}/commits/{}/status",
        ctx.forge_host, ctx.owner, ctx.repo_name, ctx.head_sha
    );

    let poll_budget = max_polls();
    // `drive_poll_loop` owns the loop control + last_state accumulation
    // (`state.or(last_state)`, #1212 Bug B) + exhaustion classification — all
    // unit-tested in the lib. `None` means a poll iteration already emitted its
    // terminal `done` (PR merged / rebased / CI concluded); `Some(outcome)`
    // means the budget exhausted with no conclusion.
    let exhausted = drive_poll_loop(poll_budget, |i| {
        let (action, state) = poll_iteration(&ctx, &pr_url_api, &status_url, &token, i);
        (matches!(action, LoopAction::Terminate), state)
    });

    // #1212 — exhaustion WITHOUT a terminal CI conclusion is NOT a CI failure.
    // Verdict is ReworkNeeded (retryable, bounded by the topology's rework
    // budget) for BOTH outcomes — emitted ONCE here so an exhaustion can never
    // be miscoded as Failed (which orphaned a green-but-slow PR). Only the
    // diagnostic cause/detail differ by outcome.
    if let Some(outcome) = exhausted {
        let (kind, detail, cause) = match outcome {
            PollExhaustOutcome::Pending => (
                "runner_pending",
                "CI runner pending or queued past timeout; brief rework-needed for retry",
                "ci_runner_pending",
            ),
            PollExhaustOutcome::Unreachable => (
                "runner_unreachable",
                "CI status endpoint unreachable for full poll window",
                "ci_runner_unreachable",
            ),
        };
        emit_event(json!({
            "kind": kind,
            "poll_count": poll_budget,
            "detail": detail,
        }));
        emit_done(
            EventVerdict::ReworkNeeded,
            Some(DoneReason {
                cause: cause.to_string(),
                exit_code: None,
                disagreements: Vec::new(),
            }),
        );
    }
}

/// Parse the startup bundle into a [`WatchContext`]. On any missing
/// invariant emits the appropriate `done` event and returns `None`.
fn build_watch_context(bundle: &Value) -> Option<WatchContext> {
    let brief_id = pointer_str_or(bundle, "/brief/id", "");
    let target_repo = pointer_str_or(bundle, "/brief/payload/target_repo", "yg/agentry");

    let forge_host = match bundle
        .pointer("/brief/payload/forge_host")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        Some(s) => s.to_string(),
        None => {
            emit_event(json!({
                "error": "ci-watcher bundle missing brief.payload.forge_host — daemon should have populated it via the spawner cascade (substrate gap #588)",
            }));
            emit_done(
                EventVerdict::Failed,
                Some(DoneReason {
                    cause: "forge_host_missing_in_bundle".into(),
                    exit_code: None,
                    disagreements: Vec::new(),
                }),
            );
            return None;
        }
    };

    let (owner, repo_name) = split_target_repo(&target_repo);

    let host_workspace = match resolve_host_workspace(bundle) {
        Ok(hw) => hw,
        Err(cause) => {
            emit_event(json!({
                "error": "ci-watcher bundle missing brief.payload.host_workspace — daemon should have populated it via the spawner cascade (#761)",
            }));
            emit_done(
                EventVerdict::Failed,
                Some(DoneReason {
                    cause,
                    exit_code: None,
                    disagreements: Vec::new(),
                }),
            );
            return None;
        }
    };

    let shipper_msg = match bundle
        .pointer("/team_context/messages")
        .and_then(Value::as_array)
        .and_then(|msgs| find_shipper_message(msgs))
    {
        Some(m) => m.clone(),
        None => {
            emit_event(json!({
                "error": "no shipper-agentry or pr-rebaser-agentry message in team_context — cannot locate PR to watch",
            }));
            emit_done(EventVerdict::Failed, None);
            return None;
        }
    };

    let pr_number = match shipper_msg.pointer("/payload/pr_number") {
        Some(v) if v.is_u64() || v.is_i64() => v.as_i64().unwrap_or(0),
        _ => 0,
    };
    let head_sha = shipper_msg
        .pointer("/payload/head_sha")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let pr_url = shipper_msg
        .pointer("/payload/pr_url")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    if pr_number <= 0 || head_sha.is_empty() {
        emit_event(json!({
            "error": "shipper message missing pr_number or head_sha",
            "detail": shipper_msg.to_string(),
        }));
        emit_done(EventVerdict::Failed, None);
        return None;
    }

    Some(WatchContext {
        brief_id,
        target_repo,
        forge_host,
        owner,
        repo_name,
        host_workspace,
        pr_number,
        pr_url,
        head_sha,
        is_chained_child: has_parent_brief(bundle),
    })
}

/// Read `GITEA_TOKEN` from the environment. Emits `done failed` and
/// returns `None` if absent or empty.
fn read_token() -> Option<String> {
    match std::env::var("GITEA_TOKEN") {
        Ok(t) if !t.is_empty() => Some(t),
        _ => {
            emit_event(json!({"error": "GITEA_TOKEN not in env"}));
            emit_done(EventVerdict::Failed, None);
            None
        }
    }
}

/// One iteration of the poll loop: GET the PR, GET the CI status, and
/// either continue, or take a terminal action (chain-trigger, merge,
/// rework_needed, failed). On unexpected/unsupported state the helper
/// emits the terminal `done` and returns [`LoopAction::Terminate`].
fn poll_iteration(
    ctx: &WatchContext,
    pr_url_api: &str,
    status_url: &str,
    token: &str,
    iteration: u32,
) -> (LoopAction, Option<String>) {
    // ---- Mergeable check (Brief 137b) ----
    let pr_resp = match http_get_json(pr_url_api, token) {
        Ok(v) => v,
        Err(e) => {
            emit_event(json!({"error": "pr GET failed", "detail": e}));
            sleep_secs(POLL_SLEEP_SECS);
            return (LoopAction::Continue, None);
        }
    };
    let pr_state = pr_resp
        .get("state")
        .and_then(Value::as_str)
        .unwrap_or("open")
        .to_string();
    let pr_mergeable_raw = pr_resp.get("mergeable");
    let pr_branch = pr_resp
        .pointer("/head/ref")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let pr_base = pr_resp
        .pointer("/base/ref")
        .and_then(Value::as_str)
        .unwrap_or("develop")
        .to_string();

    if pr_state == "closed" {
        emit_event(json!({
            "msg": "pr closed externally",
            "pr_number": ctx.pr_number,
        }));
        emit_done(EventVerdict::Shipped, None);
        return (LoopAction::Terminate, None);
    }

    // Bash treats only literal `false` as "develop moved under us";
    // `null` (still computing) falls through to the CI poll.
    if matches!(pr_mergeable_raw, Some(Value::Bool(false))) {
        if !guard_rebaser_single_shot(ctx.is_chained_child, ctx.pr_number, &pr_branch) {
            chain_trigger_pr_rebaser(
                &ctx.brief_id,
                ctx.pr_number,
                &pr_branch,
                &pr_base,
                &ctx.target_repo,
                &ctx.forge_host,
                &ctx.host_workspace,
            );
        }
        return (LoopAction::Terminate, None);
    }

    // ---- CI status poll ----
    let resp = match http_get_json(status_url, token) {
        Ok(v) => v,
        Err(e) => {
            emit_event(json!({"error": "status GET failed", "detail": e}));
            sleep_secs(POLL_SLEEP_SECS);
            return (LoopAction::Continue, None);
        }
    };
    let state = resp
        .get("state")
        .and_then(Value::as_str)
        .unwrap_or("unknown")
        .to_string();
    emit_event(json!({
        "msg": "polling CI",
        "state": state,
        "iteration": iteration,
    }));
    let action = dispatch_ci_state(ctx, token, &resp, &state, &pr_branch, &pr_base);
    (action, Some(state))
}

/// Branch on the CI status `state` field. Mirrors the bash `case`:
/// `success` → merge, `failure|error` → rework_needed, transient →
/// continue, other → fail.
fn dispatch_ci_state(
    ctx: &WatchContext,
    token: &str,
    resp: &Value,
    state: &str,
    pr_branch: &str,
    pr_base: &str,
) -> LoopAction {
    match state {
        "success" => {
            let merge_url = format!(
                "https://{}/api/v1/repos/{}/{}/pulls/{}/merge",
                ctx.forge_host, ctx.owner, ctx.repo_name, ctx.pr_number
            );
            merge_with_retry(&MergeCtx {
                merge_url: &merge_url,
                token,
                pr_number: ctx.pr_number,
                pr_url: &ctx.pr_url,
                brief_id: &ctx.brief_id,
                pr_branch,
                pr_base,
                target_repo: &ctx.target_repo,
                forge_host: &ctx.forge_host,
                host_workspace: &ctx.host_workspace,
                is_chained_child: ctx.is_chained_child,
            });
            LoopAction::Terminate
        }
        "failure" | "error" => {
            emit_ci_red(resp, state);
            LoopAction::Terminate
        }
        "pending" | "unknown" | "" => {
            sleep_secs(POLL_SLEEP_SECS);
            LoopAction::Continue
        }
        other => {
            emit_event(json!({
                "error": "unexpected CI state",
                "state": other,
            }));
            emit_done(EventVerdict::Failed, None);
            LoopAction::Terminate
        }
    }
}

/// Collect failing contexts from the status response and route based on
/// [`classify_ci_failure`]:
///
/// - **Infrastructure** failure (disk full, runner offline, system error, etc.):
///   emit the advisory `infra_blocker` signal — surfaced to the operator, does
///   NOT consume the rework budget (INV-InfraBlockerNoBump). Done verdict is
///   `rework_needed` with cause `infra_ci` so the FSM stays at the ci-watcher
///   node without rewinding to the coder.
/// - **Code** failure (test / clippy / build): existing path — emit a
///   `rework_needed` finding via [`ci_red_finding_message`] so the coder can
///   act on the CI feedback. The `"enumerable"` flag records whether the
///   commit-status API named the failing check (fixes the opaque `[(no context)]`
///   from 2026-05-29).
fn emit_ci_red(resp: &Value, state: &str) {
    let statuses = resp
        .get("statuses")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let failing = all_failing_contexts(&statuses);

    match classify_ci_failure(resp) {
        CiFailureKind::Infrastructure => {
            let detail = if failing.is_empty() {
                format!(
                    "CI infrastructure failure (state={state}) — no failing check context \
                     enumerable from commit-status API; inspect the runner logs"
                )
            } else {
                format!(
                    "CI infrastructure failure (state={state}) on: [{}]",
                    failing.join(", ")
                )
            };
            emit_event(json!({
                "msg": "CI red — infrastructure failure, emitting infra_blocker (no coder rework)",
                "state": state,
                "failing_contexts": failing,
                "infra_classified": true,
            }));
            emit_infra_blocker(&detail);
            emit_done(
                EventVerdict::ReworkNeeded,
                Some(DoneReason {
                    cause: "infra_ci".into(),
                    exit_code: None,
                    disagreements: Vec::new(),
                }),
            );
        }
        CiFailureKind::Code => {
            let message = ci_red_finding_message(state, &failing);
            emit_event(json!({
                "msg": "CI red — emitting rework_needed for coder loop-back",
                "state": state,
                "failing_contexts": failing,
                // Whether the commit-status API enumerated any failing context. False
                // = CI is red but the failing check was unreadable here (reports via
                // the Actions checks API, or errored before attaching a context) — the
                // case that read as the opaque `[(no context)]` on 2026-05-29.
                "enumerable": !failing.is_empty(),
            }));
            emit_finding(&mech_finding("ci-watcher", "ci", &message));
            emit_done(EventVerdict::ReworkNeeded, None);
        }
    }
}

fn split_target_repo(target_repo: &str) -> (String, String) {
    let mut parts = target_repo.splitn(2, '/');
    let owner = parts.next().unwrap_or("").to_string();
    let repo_name = parts.next().unwrap_or("").to_string();
    (owner, repo_name)
}

/// `curl -sS -k -H "Authorization: token <T>" <URL>` and parse stdout as
/// JSON. Returns the spawn-error / non-zero-exit / parse-error message on
/// `Err`. Mirrors the bash `curl ... 2>/tmp/foo.err || { ...; sleep 15;
/// continue; }` shape — the caller decides whether to retry.
fn http_get_json(url: &str, token: &str) -> Result<Value, String> {
    let auth = format!("Authorization: token {token}");
    let out = Command::new("curl")
        .args([
            "-sS",
            "--connect-timeout",
            "10",
            "--max-time",
            "30",
            "-k",
            "-H",
            &auth,
            url,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("spawn curl: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "curl exit {:?}: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).trim(),
        ));
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("parse json: {e}"))
}

/// `curl -sS -k -X POST -H ... -d <body> -o <body_file> -w '%{http_code}'`.
/// Returns `(http_code, body_text)`. The bash version uses the same
/// `-o /tmp/merge.body -w '%{http_code}'` trick to capture both
/// independently.
fn http_post(url: &str, token: &str, body: &str) -> Result<(String, String), String> {
    let auth = format!("Authorization: token {token}");
    let out = Command::new("curl")
        .args([
            "-sS",
            "--connect-timeout",
            "10",
            "--max-time",
            "30",
            "-k",
            "-X",
            "POST",
            url,
            "-H",
            &auth,
            "-H",
            "Content-Type: application/json",
            "-d",
            body,
            "-w",
            "%{http_code}",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("spawn curl: {e}"))?;
    if !out.status.success() && out.stdout.is_empty() {
        return Err(format!(
            "curl exit {:?}: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).trim(),
        ));
    }
    let combined = String::from_utf8_lossy(&out.stdout).into_owned();
    // The HTTP code is the last 3 characters because `-w '%{http_code}'`
    // appends it after the response body. Defensive: if the response
    // body is shorter than 3 chars (rare but possible on empty 204),
    // fall back to the whole output as the code with an empty body.
    if combined.len() < 3 {
        return Ok((combined, String::new()));
    }
    let split_at = combined.len() - 3;
    let body = combined[..split_at].to_string();
    let code = combined[split_at..].to_string();
    Ok((code, body))
}

/// State transported into the merge-retry path. Groups the fields that
/// `dispatch_ci_state` would otherwise pass as eleven loose parameters.
struct MergeCtx<'a> {
    merge_url: &'a str,
    token: &'a str,
    pr_number: i64,
    pr_url: &'a str,
    brief_id: &'a str,
    pr_branch: &'a str,
    pr_base: &'a str,
    target_repo: &'a str,
    forge_host: &'a str,
    host_workspace: &'a str,
    is_chained_child: bool,
}

/// POST `{"Do":"merge"}` to the merge URL, retrying transient 405/409 up
/// to `MERGE_MAX_RETRIES` times with `10*attempt`-sec backoff capped at
/// 60s plus `rand_jitter()` jitter. Emits `done shipped` on 200/204,
/// chain-triggers pr-rebaser-agentry on retry-budget exhaustion (the
/// merge-POST race against develop advancing — same condition the
/// GET-side `mergeable=false` branch handles), and `done failed` only
/// on non-transient HTTP codes pr-rebaser cannot fix.
fn merge_with_retry(mctx: &MergeCtx<'_>) {
    let body = r#"{"Do":"merge"}"#;
    let outcome = run_merge_retry_loop(
        MERGE_MAX_RETRIES,
        |_attempt| match http_post(mctx.merge_url, mctx.token, body) {
            Ok((code, detail)) => AttemptResult::Ok(code, detail),
            Err(e) => AttemptResult::Err(e),
        },
        |attempt, code, detail| {
            let backoff = (10u64 * attempt as u64).min(MERGE_BACKOFF_CAP_SECS);
            let sleep_seconds = backoff + rand_jitter();
            emit_event(json!({
                "msg": "merge transient failure — retrying",
                "http_code": code,
                "detail": detail,
                "merge_attempt": attempt,
                "sleep_seconds": sleep_seconds,
            }));
            sleep_secs(sleep_seconds);
        },
    );
    match outcome {
        MergeRetryOutcome::Merged { attempt } => {
            emit_event(json!({
                "msg": "merged",
                "pr_number": mctx.pr_number,
                "pr_url": mctx.pr_url,
                "merge_attempt": attempt,
            }));
            emit_done(EventVerdict::Shipped, None);
        }
        MergeRetryOutcome::NonTransientFail {
            code,
            detail,
            attempt,
        } => {
            emit_event(json!({
                "error": "merge API call failed (non-transient)",
                "http_code": code,
                "detail": detail,
                "merge_attempt": attempt,
            }));
            emit_done(EventVerdict::Failed, None);
        }
        MergeRetryOutcome::ExhaustedTransient { code, detail } => {
            emit_event(json!({
                "msg": "merge retry budget exhausted on transient 405/409 — chain-triggering pr-rebaser",
                "http_code": code,
                "detail": detail,
                "merge_attempt": MERGE_MAX_RETRIES,
            }));
            if !guard_rebaser_single_shot(mctx.is_chained_child, mctx.pr_number, mctx.pr_branch) {
                chain_trigger_pr_rebaser(
                    mctx.brief_id,
                    mctx.pr_number,
                    mctx.pr_branch,
                    mctx.pr_base,
                    mctx.target_repo,
                    mctx.forge_host,
                    mctx.host_workspace,
                );
            }
        }
    }
}

/// Enforces the single-shot rebaser bound (agent_contract.md ## RebaseOutcome).
/// When `is_chained_child` is true this watcher is running inside a rebaser
/// topology; emits a terminal-failed event and returns `true` so the caller
/// knows to stop. Returns `false` when the chain-trigger may proceed.
fn guard_rebaser_single_shot(is_chained_child: bool, pr_number: i64, pr_branch: &str) -> bool {
    if !is_chained_child {
        return false;
    }
    emit_event(json!({
        "error": "single-shot rebaser bound — this watcher is a rebaser-topology child; \
                  not chain-triggering another rebaser; head is still unmergeable after rebase",
        "pr_number": pr_number,
        "branch": pr_branch,
    }));
    emit_done(
        EventVerdict::Failed,
        Some(DoneReason {
            cause: "rebase_single_shot_bound".into(),
            exit_code: None,
            disagreements: Vec::new(),
        }),
    );
    true
}

/// Write `/workspace/pr_rebaser_brief.json`, emit the `_chain_trigger`
/// message, and finalize with `done shipped`. Both the GET-side
/// `mergeable=false` branch and the POST-side merge-retry-exhaustion
/// branch route through this helper — the contract pr-rebaser-agentry
/// reacts to is identical (the brief filename, the message envelope,
/// and the parent's terminal verdict).
///
/// Callers must invoke `guard_rebaser_single_shot` first; this function
/// assumes the single-shot bound has already been checked.
///
/// `pr_branch.is_empty()` is treated as a hard error: without the head
/// ref we cannot construct a rebaser brief, so we fall back to
/// `done failed`. This used to be guarded only at the GET-side call
/// site; folding it into the helper keeps the new POST-side caller
/// honest too.
fn chain_trigger_pr_rebaser(
    brief_id: &str,
    pr_number: i64,
    pr_branch: &str,
    pr_base: &str,
    target_repo: &str,
    forge_host: &str,
    host_workspace: &str,
) {
    if pr_branch.is_empty() {
        emit_event(json!({
            "error": "pr_resp missing .head.ref — cannot chain-trigger rebaser without branch",
        }));
        emit_done(EventVerdict::Failed, None);
        return;
    }
    let rebaser_path = "/workspace/pr_rebaser_brief.json";
    let submitted_at = Utc::now().to_rfc3339();
    let child = build_rebaser_child_brief(
        brief_id,
        pr_number,
        pr_branch,
        pr_base,
        target_repo,
        forge_host,
        &submitted_at,
    );
    if let Err(e) = std::fs::write(rebaser_path, child.to_string()) {
        emit_event(json!({
            "error": "failed to write pr_rebaser_brief.json",
            "detail": e.to_string(),
        }));
        emit_done(EventVerdict::Failed, None);
        return;
    }
    let host_path = format!("{host_workspace}/pr_rebaser_brief.json");
    emit_event(json!({
        "msg": "pr not mergeable — chain-triggering pr-rebaser-agentry",
        "pr_number": pr_number,
        "branch": pr_branch,
        "base_branch": pr_base,
        "next_brief_ref": host_path,
    }));
    emit_message("_chain_trigger", json!({"next_brief_refs": [host_path]}));
    emit_done(EventVerdict::Shipped, None);
}

fn sleep_secs(secs: u64) {
    thread::sleep(Duration::from_secs(secs));
}
