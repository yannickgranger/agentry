//! shipper-runner — full role lifecycle for shipper-agentry.
//!
//! EPIC #161 wave-bash port of `SHIPPER_AGENTRY_SCRIPT` (~70 LoC bash
//! heredoc) to a Rust runner binary, mirroring the Wave 2 / Wave 3
//! pattern (ci-watcher-runner, planner-runner, verifier-dol-runner).
//! The role's `entrypoint_script` becomes a one-line shell wrapper that
//! execs `/usr/local/bin/shipper-runner`.
//!
//! ## Phases (verbatim port of bash semantics)
//!
//! 1. Read startup bundle on stdin; extract `brief_id`, `target_repo`,
//!    `base_branch`, `pr_title`, `pr_body`, `forge_host` (defaults match
//!    bash `jq -r '... // "..."'` fall-throughs).
//! 2. Validate `GITEA_TOKEN` and `/workspace/.git` presence.
//! 3. `git config http.sslVerify false` + `user.{email,name}`.
//! 4. `git push` via `git -c http.extraheader="Authorization: token <T>"`
//!    to a CREDENTIAL-FREE https URL built from `forge_host` +
//!    `target_repo`. The token NEVER appears in the URL — git's stderr
//!    cannot leak it back. Push refspec is `HEAD:auto/<brief_id>` with
//!    `--force-with-lease` to handle rework iterations safely.
//!    On failure, `tail_stderr_scrubbed` redacts the token from any
//!    captured stderr before it lands in the emitted event (belt-and-
//!    suspenders against any unexpected leak path).
//! 5. POST `{forge_host}/api/v1/repos/{owner}/{repo_name}/pulls` via
//!    `curl` with `-H "Authorization: token <T>"` (NOT in URL); parse
//!    `html_url` + `number` from the JSON response.
//! 6. `git rev-parse HEAD` → `head_sha`.
//! 7. `emit_message` to `ci-watcher-agentry` with
//!    `{ pr_number, pr_url, head_sha }`.
//! 8. `emit_done shipped`.
//!
//! `DoneGuard` covers any unwound path so the daemon always sees a
//! terminal `done` event (EPIC #161 B0 invariant).
//!
//! ## Reviewer-claude v1 Blocker (lifted verbatim)
//!
//! v1 used `https://oauth2:TOKEN@host/repo.git` — captured stderr on a
//! push failure echoed the URL verbatim and leaked `GITEA_TOKEN` into
//! the structured event. v2 fixes this by using `-c http.extraheader`
//! (matching the bash heredoc's design) and a credential-free URL.

use std::process::{Command, Stdio};

use agentry_role_runtime::bundle::read_bundle_value;
use agentry_role_runtime::git_diff::workspace_is_git_repo;
use agentry_role_runtime::shipper_runner::{
    build_pr_create_body, classify_pre_push_rebase, compose_pr_body, git_fetch_argv, git_push_argv,
    parse_pr_response, parse_shipper_payload, pre_push_rebase_argv, push_url_credential_free,
    split_target_repo, tail_stderr_scrubbed, PrePushRebaseDecision, ShipperPayload,
    ShipperPayloadError,
};
use agentry_role_runtime::trace::{emit_done, emit_event, emit_message, DoneGuard};
use orchestrator_types::{DoneReason, EventVerdict};
use serde_json::{json, Value};

const WORKSPACE_DIR: &str = "/workspace";
/// `tail -c <N>` budget for captured `git push` stderr — matches the
/// bash heredoc's `tail -20 /tmp/push.err` shape (last 20 lines ~= 4 KiB
/// at typical line lengths; we cap by bytes here for predictability).
const PUSH_STDERR_TAIL: usize = 4096;

fn main() {
    if agentry_role_runtime::build_provenance::handle_version_flag() {
        std::process::exit(0);
    }
    let _guard = DoneGuard::new();

    let Some(bundle) = read_and_parse_bundle() else {
        return;
    };
    let Some(payload) = parse_payload(&bundle) else {
        return;
    };
    let Some(token) = read_gitea_token() else {
        return;
    };
    if !prepare_workspace() {
        return;
    }

    let branch = orchestrator_types::brief::auto_branch(&payload.brief_id);
    let (owner, repo_name) = split_target_repo(&payload.target_repo);
    let push_url = push_url_credential_free(&payload.forge_host, &payload.target_repo);

    if !pre_push_fetch_and_rebase(&token, &push_url, &payload.base_branch) {
        return;
    }
    if !do_git_push(&token, &push_url, &branch) {
        return;
    }
    let Some(pr) = open_pr(&token, &payload, &branch, &owner, &repo_name) else {
        return;
    };
    let Some(head_sha) = resolve_head_sha() else {
        return;
    };

    emit_message(
        "ci-watcher-agentry",
        json!({
            "pr_number": pr.pr_number,
            "pr_url": pr.pr_url,
            "head_sha": head_sha,
        }),
    );

    emit_done(EventVerdict::Shipped, None);
}

/// Reads the startup bundle from stdin and parses it to a `Value`.
/// On failure, emits the parse error event + `emit_done(Failed)` with a
/// `bundle_parse_failed` cause and returns `None`.
fn read_and_parse_bundle() -> Option<Value> {
    match read_bundle_value() {
        Ok(v) => Some(v),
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
            None
        }
    }
}

/// Parses the shipper payload from the bundle. On the
/// `MissingForgeHost` failure, emits the substrate-gap event +
/// `emit_done(Failed)` with the variant's cause and returns `None`.
fn parse_payload(bundle: &Value) -> Option<ShipperPayload> {
    match parse_shipper_payload(bundle) {
        Ok(p) => Some(p),
        Err(e @ ShipperPayloadError::MissingForgeHost) => {
            emit_event(json!({
                "error": "brief.payload.forge_host missing from bundle — daemon should have populated it via the spawner cascade (substrate gap #588)",
            }));
            emit_done(
                EventVerdict::Failed,
                Some(DoneReason {
                    cause: e.cause().to_string(),
                    exit_code: None,
                    disagreements: Vec::new(),
                }),
            );
            None
        }
    }
}

/// Reads `GITEA_TOKEN` from env; empty-or-missing emits the failure
/// event + `emit_done(Failed, None)` and returns `None`.
fn read_gitea_token() -> Option<String> {
    match std::env::var("GITEA_TOKEN") {
        Ok(t) if !t.is_empty() => Some(t),
        _ => {
            emit_event(json!({"error": "GITEA_TOKEN not in env"}));
            emit_done(EventVerdict::Failed, None);
            None
        }
    }
}

/// Verifies `/workspace/.git`, `cd /workspace`, and applies `git config`
/// for sslVerify + user identity. On any failure, emits the appropriate
/// event + `emit_done(Failed, None)` and returns `false`.
fn prepare_workspace() -> bool {
    if !workspace_is_git_repo(WORKSPACE_DIR) {
        emit_event(json!({
            "error": "workspace missing — coder did not produce it",
        }));
        emit_done(EventVerdict::Failed, None);
        return false;
    }

    if std::env::set_current_dir(WORKSPACE_DIR).is_err() {
        emit_event(json!({"error": "cd /workspace failed"}));
        emit_done(EventVerdict::Failed, None);
        return false;
    }

    if let Err(e) = git_config(&[
        ("http.sslVerify", "false"),
        ("user.email", "shipper-agentry@agentry.lab"),
        ("user.name", "shipper-agentry"),
    ]) {
        emit_event(json!({
            "error": "git config failed",
            "detail": e,
        }));
        emit_done(EventVerdict::Failed, None);
        return false;
    }
    true
}

/// Runs `git fetch <base_branch>` then `git rebase FETCH_HEAD`, applying
/// `classify_pre_push_rebase` to decide proceed / conflict / fatal. On
/// non-proceed outcomes, emits the failure event + `emit_done(Failed)`
/// with the appropriate cause and returns `false`.
fn pre_push_fetch_and_rebase(token: &str, push_url: &str, base_branch: &str) -> bool {
    emit_event(json!({
        "msg": "pre-push fetch",
        "base_branch": base_branch,
    }));
    let fetch_argv = git_fetch_argv(token, push_url, base_branch);
    let fetch_out = match Command::new("git")
        .args(&fetch_argv)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
    {
        Ok(o) => o,
        Err(e) => {
            emit_event(json!({
                "error": "pre-push fetch failed",
                "detail": format!("spawn git: {e}"),
            }));
            emit_done(
                EventVerdict::Failed,
                Some(DoneReason {
                    cause: "pre-push fetch failed".into(),
                    exit_code: None,
                    disagreements: Vec::new(),
                }),
            );
            return false;
        }
    };
    if !fetch_out.status.success() {
        let detail = tail_stderr_scrubbed(&fetch_out.stderr, PUSH_STDERR_TAIL, token);
        emit_event(json!({
            "error": "pre-push fetch failed",
            "detail": detail,
        }));
        emit_done(
            EventVerdict::Failed,
            Some(DoneReason {
                cause: "pre-push fetch failed".into(),
                exit_code: fetch_out.status.code(),
                disagreements: Vec::new(),
            }),
        );
        return false;
    }

    emit_event(json!({"msg": "pre-push rebase on FETCH_HEAD"}));
    let rebase_out = match Command::new("git")
        .args(pre_push_rebase_argv())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
    {
        Ok(o) => o,
        Err(e) => {
            emit_event(json!({
                "error": "pre-push rebase spawn failed",
                "detail": format!("spawn git: {e}"),
            }));
            emit_done(
                EventVerdict::Failed,
                Some(DoneReason {
                    cause: "pre-push rebase spawn failed".into(),
                    exit_code: None,
                    disagreements: Vec::new(),
                }),
            );
            return false;
        }
    };
    let rebase_rc = rebase_out.status.code().unwrap_or(-1);

    let status_porcelain = match Command::new("git")
        .args(["status", "--porcelain"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
    {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).into_owned(),
        _ => String::new(),
    };

    handle_rebase_decision(
        classify_pre_push_rebase(rebase_rc, &status_porcelain),
        rebase_rc,
        &rebase_out.stderr,
        token,
    )
}

/// Applies the `PrePushRebaseDecision`: `Proceed` returns `true`; the
/// two abort variants run `git rebase --abort` (best-effort), emit the
/// scrubbed-stderr failure event + `emit_done(Failed)` with the
/// variant-specific cause, and return `false`.
fn handle_rebase_decision(
    decision: PrePushRebaseDecision,
    rebase_rc: i32,
    rebase_stderr: &[u8],
    token: &str,
) -> bool {
    match decision {
        PrePushRebaseDecision::Proceed => true,
        PrePushRebaseDecision::AbortConflict => {
            abort_rebase_best_effort();
            let detail = tail_stderr_scrubbed(rebase_stderr, PUSH_STDERR_TAIL, token);
            emit_event(json!({
                "error": "pre-push rebase conflict",
                "detail": detail,
            }));
            emit_done(
                EventVerdict::Failed,
                Some(DoneReason {
                    cause:
                        "pre-push rebase conflict — coder branch diverged from base unresolvably"
                            .into(),
                    exit_code: Some(rebase_rc),
                    disagreements: Vec::new(),
                }),
            );
            false
        }
        PrePushRebaseDecision::AbortFatal => {
            abort_rebase_best_effort();
            let detail = tail_stderr_scrubbed(rebase_stderr, PUSH_STDERR_TAIL, token);
            emit_event(json!({
                "error": "pre-push rebase failed",
                "detail": detail,
            }));
            emit_done(
                EventVerdict::Failed,
                Some(DoneReason {
                    cause: "pre-push rebase failed".into(),
                    exit_code: Some(rebase_rc),
                    disagreements: Vec::new(),
                }),
            );
            false
        }
    }
}

/// Best-effort `git rebase --abort` — exit status intentionally
/// discarded since this runs only after a prior rebase failure path.
fn abort_rebase_best_effort() {
    let _ = Command::new("git")
        .args(["rebase", "--abort"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Runs `git push` against `<push_url>` with the credential-free URL +
/// `http.extraheader` token. On spawn or non-zero exit, emits the
/// scrubbed-stderr failure event + `emit_done(Failed, None)` and
/// returns `false`.
fn do_git_push(token: &str, _push_url: &str, branch: &str) -> bool {
    emit_event(json!({
        "msg": "pushing branch",
        "branch": branch,
    }));
    let argv = git_push_argv(token, "origin", branch);
    let push_out = match Command::new("git")
        .args(&argv)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
    {
        Ok(o) => o,
        Err(e) => {
            emit_event(json!({
                "error": "git push failed",
                "detail": format!("spawn git: {e}"),
            }));
            emit_done(EventVerdict::Failed, None);
            return false;
        }
    };
    if !push_out.status.success() {
        let detail = tail_stderr_scrubbed(&push_out.stderr, PUSH_STDERR_TAIL, token);
        emit_event(json!({
            "error": "git push failed",
            "detail": detail,
        }));
        emit_done(EventVerdict::Failed, None);
        return false;
    }
    true
}

/// POSTs the PR-create body to `{forge_host}/api/v1/repos/{owner}/{repo}/pulls`,
/// parses the response, and returns the parsed `Pr`. On any failure
/// (HTTP, JSON, missing fields) emits the failure event +
/// `emit_done(Failed, None)` and returns `None`.
fn open_pr(
    token: &str,
    payload: &ShipperPayload,
    branch: &str,
    owner: &str,
    repo_name: &str,
) -> Option<agentry_role_runtime::shipper_runner::PrCreateResponse> {
    emit_event(json!({
        "msg": "opening PR",
        "repo": &payload.target_repo,
        "head": branch,
    }));
    let composed_pr_body = compose_pr_body(&payload.pr_body, &payload.redeploy_required);
    let body = build_pr_create_body(
        &payload.pr_title,
        &composed_pr_body,
        branch,
        &payload.base_branch,
    );
    let pr_api_url = format!(
        "https://{}/api/v1/repos/{owner}/{repo_name}/pulls",
        payload.forge_host
    );
    let pr_resp_text = match http_post_json(&pr_api_url, token, &body.to_string()) {
        Ok(t) => t,
        Err(e) => {
            emit_event(json!({
                "error": "PR API call failed",
                "detail": e,
            }));
            emit_done(EventVerdict::Failed, None);
            return None;
        }
    };
    let pr_resp_json: Value = match serde_json::from_str(&pr_resp_text) {
        Ok(v) => v,
        Err(_) => {
            emit_event(json!({
                "error": "PR API call failed",
                "detail": pr_resp_text,
            }));
            emit_done(EventVerdict::Failed, None);
            return None;
        }
    };
    match parse_pr_response(&pr_resp_json) {
        Some(p) => {
            emit_event(json!({
                "msg": "PR opened",
                "url": p.pr_url,
                "number": p.pr_number,
            }));
            Some(p)
        }
        None => {
            emit_event(json!({
                "error": "PR API call failed",
                "detail": pr_resp_text,
            }));
            emit_done(EventVerdict::Failed, None);
            None
        }
    }
}

/// `git rev-parse HEAD` wrapper. On failure, emits the failure event +
/// `emit_done(Failed, None)` and returns `None`.
fn resolve_head_sha() -> Option<String> {
    match git_rev_parse_head() {
        Ok(s) => Some(s),
        Err(e) => {
            emit_event(json!({
                "error": "git rev-parse HEAD failed",
                "detail": e,
            }));
            emit_done(EventVerdict::Failed, None);
            None
        }
    }
}

fn git_config(pairs: &[(&str, &str)]) -> Result<(), String> {
    for (key, value) in pairs {
        let out = Command::new("git")
            .args(["config", key, value])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| format!("spawn git config: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "git config {key} exit {:?}: {}",
                out.status.code(),
                String::from_utf8_lossy(&out.stderr).trim(),
            ));
        }
    }
    Ok(())
}

fn git_rev_parse_head() -> Result<String, String> {
    let out = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("spawn git rev-parse: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git rev-parse exit {:?}: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).trim(),
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// `curl -sS -k -X POST <url> -H "Authorization: token <T>" -H Content-Type
///       -d <body>`. Token is in the header argv, NEVER in the URL.
fn http_post_json(url: &str, token: &str, body: &str) -> Result<String, String> {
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
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}
