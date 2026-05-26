//! coder-claude-runner — full role lifecycle for coder-claude-agentry.
//!
//! EPIC #161 Wave 1.2a ported the entrypoint half (bundle parsing, rework
//! banner, prompt build, claude streaming). Wave 1.2b ports the exitpoint
//! half (cargo fmt, acceptance eval, self-review claude soft-fail,
//! dead-pub-check, git commit) and merges both into this single binary.
//!
//! With both halves owned by one Rust process the cross-language
//! `/tmp/brief_vars.sh` IPC handle disappears, role state lives in typed
//! Rust structs, and `DoneGuard` works the standard way (any unwound path
//! emits `done failed` so the daemon always sees a terminal event).
//!
//! ## Phases
//!
//! 1. **Entrypoint phase** — read bundle, parse fields, walk
//!    `team_context.messages[].payload.findings[]` for prior blockers,
//!    build the rework banner if applicable, set git config, write the
//!    verb-structured prompt, stream `claude -p` to a transcript.
//! 2. **v1+ topology shortcut** — if `topology_name` ends in `-vN` for
//!    `N >= 1`, skip the local commit/push pipeline (the orchestrator's
//!    `git-operator` role handles those for v1+ topologies). Run a
//!    best-effort `cargo fmt --all` and ship.
//! 3. **Exitpoint phase** (v0 only) — `cargo fmt --all` (hard),
//!    `eval "$acceptance"` (hard), `git add -A` + has-staged check,
//!    optional self-review claude call (soft-fail — degrades to
//!    `all_applied: true` on transient claude error), optional
//!    `dead-pub-check`, then `git commit`.
//!
//! Behaviour mirrors `BASH_PRELUDE + CODER_CLAUDE_AGENTRY_SCRIPT +
//! CODER_CLAUDE_AGENTRY_EXITPOINT` bit-for-bit, including the soft-fail
//! semantics of self-review (so a flaky claude call cannot kill an
//! otherwise-correct coder run) and the optional-binary tolerance for
//! `dead-pub-check`.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use agentry_role_runtime::bundle::{parse_brief_context, read_bundle_value, BriefContext};
use agentry_role_runtime::claude::{stream_claude, StreamErr};
use agentry_role_runtime::coder_self_retry::CoderSelfRetry;
use agentry_role_runtime::parse_util::{tail_bytes, tail_lines};
use agentry_role_runtime::precommit_gate::{
    body_has_verb_syntax, classify_self_review_unapplied, is_v1_plus_topology,
    parse_self_review_object, run_ra_query, SelfReviewClassification, SelfReviewResult,
    UnappliedVerb,
};
use agentry_role_runtime::precommit_gate::{
    decide_gate, parse_allowlist_toml, parse_new_pub_items, GateDecision, PublicApiAllowlist,
};
use agentry_role_runtime::prompt::{build_coder_prompt, build_self_review_prompt};
use agentry_role_runtime::sandbox::{assert_workspace_cwd, init_permit};
use agentry_role_runtime::trace::{
    emit_done, emit_event, emit_finding, mech_finding, mech_finding_warn, ra_query_present,
    DoneGuard,
};
use orchestrator_types::{DoneReason, EventVerdict, FindingOrigin, ReviewFinding, Severity};
use serde_json::{json, Value};

const WORKSPACE_DIR: &str = "/workspace";
const FMT_ERR_TAIL: usize = 50;
const ACCEPTANCE_ERR_TAIL: usize = 50;
const DEAD_PUB_ERR_TAIL: usize = 4096;

fn main() {
    if agentry_role_runtime::build_provenance::handle_version_flag() {
        std::process::exit(0);
    }
    let _guard = DoneGuard::new();
    if let Err(err) = run() {
        emit_event(json!({
            "error": err.event_msg,
            "detail": err.detail,
        }));
        emit_done(
            EventVerdict::Failed,
            Some(DoneReason {
                cause: err.cause.into(),
                exit_code: err.exit_code,
                disagreements: Vec::new(),
            }),
        );
    }
    // On Ok the run() body has already called emit_done(Shipped|Failed)
    // explicitly via the shipping path. DoneGuard catches anything else.
}

#[derive(Debug)]
struct RunErr {
    event_msg: &'static str,
    detail: String,
    cause: &'static str,
    exit_code: Option<i32>,
}

fn run() -> Result<(), RunErr> {
    // Defensive: the container's /workspace bind-mount must exist and be
    // the process's current_dir. If a host-side workspace cleanup race has
    // removed or unmounted /workspace mid-run, set_current_dir surfaces
    // ENOENT cleanly and the runner exits via the existing RunErr ->
    // DoneReason path with a distinct cause that post-mortem-clusterer
    // can recognise. Without this guard, downstream spawned commands hit
    // `sh: 0: getcwd() failed` and the coder attempts off-rails recovery
    // (PATH-hijack wrapper scripts in /usr/local/cargo/bin/), per #958.
    assert_workspace_cwd(WORKSPACE_DIR).map_err(|detail| RunErr {
        event_msg: "workspace dir unreachable at coder startup",
        detail,
        cause: "env_failure_cwd_unreachable",
        exit_code: None,
    })?;
    let bundle = read_bundle_value().map_err(|e| RunErr {
        event_msg: "failed to parse startup bundle",
        detail: e.to_string(),
        cause: "bundle_parse_failed",
        exit_code: None,
    })?;

    // Set the process-global permit so the claude stream loop enforces the
    // signed fs:write scope inline on BOTH the .coder and .self-review
    // streams (coder role only — slice 2/3 of #724).
    init_permit(&bundle);

    let ctx = parse_brief_context(&bundle);

    if std::env::var("GITEA_TOKEN")
        .map(|s| s.is_empty())
        .unwrap_or(true)
    {
        return Err(RunErr {
            event_msg: "GITEA_TOKEN not in env",
            detail: String::new(),
            cause: "gitea_token_missing",
            exit_code: None,
        });
    }

    let _ = fs::create_dir_all("/root/.claude");

    git_config_global(&[
        ("user.email", "coder-claude-agentry@agentry.lab"),
        ("user.name", "coder-claude-agentry"),
        ("http.sslVerify", "false"),
    ])
    .map_err(|e| RunErr {
        event_msg: "git config --global failed",
        detail: e,
        cause: "git_config_failed",
        exit_code: None,
    })?;

    // ----- Entrypoint phase: rework banner, prompt, claude stream -----

    if !ctx.blocker_findings.is_empty() {
        emit_event(json!({
            "msg": "rework iteration — injecting prior findings into prompt",
            "blocker_count": ctx.blocker_findings.len(),
        }));
    }

    emit_event(json!({
        "msg": "workspace worktree ready",
        "branch": ctx.branch,
    }));

    if !ctx.allowed_tools.is_empty() {
        emit_event(json!({
            "msg": "allowed_tools propagated from permit",
            "patterns": ctx.allowed_tools,
        }));
    }

    let prompt = build_coder_prompt(
        &ctx.base_branch,
        &ctx.branch,
        &ctx.rework_banner,
        &ctx.issue_title,
        &ctx.issue_body,
        &ctx.acceptance,
    );
    emit_event(json!({
        "msg": "calling claude -p",
        "prompt_bytes": prompt.len(),
    }));

    let reply = match stream_claude(&ctx.brief_id, ".coder", &prompt) {
        Ok(r) => r,
        Err(StreamErr::ClaudeFailed { exit_code, detail }) => {
            return Err(RunErr {
                event_msg: "claude -p failed",
                detail,
                cause: "claude_failed",
                exit_code: Some(exit_code),
            });
        }
        Err(StreamErr::TranscriptEmpty { path }) => {
            return Err(RunErr {
                event_msg: "tee_or_transcript_write_failed",
                detail: path,
                cause: "transcript_empty",
                exit_code: None,
            });
        }
    };
    emit_event(json!({
        "msg": "claude reply received",
        "bytes": reply.len(),
    }));

    // ----- v1+ topology shortcut -----

    if is_v1_plus_topology(&ctx.topology_name) {
        emit_event(json!({
            "msg": "v1+ topology — skipping coder-side commit/push (git-operator role does it)",
        }));
        // Best-effort fmt; ignore failure (parity with bash `2>/dev/null || true`).
        // Skipped entirely when cargo is absent (doc-topology slim images).
        if which_on_path("cargo") {
            run_cargo_fmt_quiet();
        }
        emit_done(EventVerdict::Shipped, None);
        return Ok(());
    }

    // ----- Exitpoint phase (v0 topologies) -----

    exitpoint_phase(&ctx)
}

// ---------------------------------------------------------------------------
// Exitpoint phase
// ---------------------------------------------------------------------------

fn exitpoint_phase(ctx: &BriefContext) -> Result<(), RunErr> {
    // True no-op probe: short-circuit only when the working tree has
    // zero changes across ALL extensions. The previous .rs-only probe
    // silently bypassed the brief's acceptance for non-.rs diffs
    // (cypher, spec updates, docs, seed JSON), which then surfaced
    // downstream as empty_diff.
    if try_short_circuit_clean_tree() {
        return Ok(());
    }

    // The .rs-specific optimisation (cargo fmt) is skipped when the diff
    // contains no .rs files; acceptance always runs below regardless of
    // extensions touched.
    let skip_rs_gates = matches!(diff_has_no_rs_files(&ctx.base_branch), Ok(true));

    // 1. Baseline cargo fmt (hard fail when cargo is available).
    if do_baseline_cargo_fmt(skip_rs_gates).is_err() {
        return Ok(());
    }

    // 2. Acceptance self-check (hard fail) — bounded self-retry per
    //    specs/concepts/agent_contract.md ## CoderSelfRetry.
    if run_acceptance_with_retries(ctx).is_err() {
        return Ok(());
    }

    // 2b. Stage everything (incl. untracked NEW files) so the no-op
    //     short-circuit and the subsequent has-staged check see the
    //     same set of changes claude actually made. Previously this
    //     ran AFTER the no-op check, but the no-op check compared
    //     HEAD vs origin/<base> — which is identical when claude has
    //     only uncommitted edits, so EVERY brief tripped the no-op
    //     short-circuit even when claude did real work. See #495 beta
    //     v5/v6 failures.
    git_add_all().map_err(|e| RunErr {
        event_msg: "git add -A failed",
        detail: e,
        cause: "git_add_failed",
        exit_code: None,
    })?;

    // 2c. No-op short-circuit: acceptance passed, but the staged diff
    //     against origin/<base> is empty.
    if try_short_circuit_noop_against_base(ctx) {
        return Ok(());
    }

    // 3. has-staged check (defensive — should be identical to no-op
    //    Ok(false) above unless the diff probe itself errored).
    if !git_has_staged_changes().map_err(|e| RunErr {
        event_msg: "git diff --cached check failed",
        detail: e,
        cause: "git_check_failed",
        exit_code: None,
    })? {
        emit_event(json!({"error": "no changes produced"}));
        emit_done(
            EventVerdict::Failed,
            Some(DoneReason {
                cause: "no_changes".into(),
                exit_code: None,
                disagreements: Vec::new(),
            }),
        );
        return Ok(());
    }

    // 4. Self-review (verb completeness) — soft-fail
    if body_has_verb_syntax(&ctx.issue_body) {
        // Self-review runs BEFORE the `git commit` at step 6, so the coder's
        // work is staged-but-uncommitted. The committed range
        // (`origin/<base>...HEAD`) is therefore empty on a first attempt and
        // the review false-flags every verb as unapplied (#715 regression
        // from #639). Diff the staged INDEX against the merge-base instead,
        // which captures BOTH first-attempt staged work AND rework-round
        // committed work (#639's original case).
        let staged_diff = git_diff_cached_against_base(&ctx.base_branch).unwrap_or_default();
        if run_self_review(ctx, &staged_diff).is_err() {
            // run_self_review already emitted its own done failed.
            return Ok(());
        }
    }

    // 5. dead-pub-check (optional)
    if which_on_path("dead-pub-check") {
        run_dead_pub_check_phase();
    } else {
        emit_event(json!({
            "msg": "dead_pub_check_unavailable",
            "detail": "binary not on PATH; coder gate skipped",
        }));
    }

    // 5b. pre-commit callers gate — reject new pub items with zero callers
    //     unless they're listed in docs/public_api_allowlist.toml.
    if run_pre_commit_callers_gate(ctx).is_err() {
        // Gate already emitted findings + done failed.
        return Ok(());
    }

    // 6. git commit
    let sha = git_commit(&format!("auto({}): {}", ctx.brief_id, ctx.issue_title)).map_err(|e| {
        RunErr {
            event_msg: "git commit failed",
            detail: e,
            cause: "git_commit_failed",
            exit_code: None,
        }
    })?;
    emit_event(json!({
        "msg": "committed",
        "branch": ctx.branch,
        "sha": sha,
    }));

    emit_done(EventVerdict::Shipped, None);
    Ok(())
}

// ---------------------------------------------------------------------------
// Exitpoint phase — extracted step helpers
// ---------------------------------------------------------------------------

/// Step 0 (no-op probe): emit `done shipped` and return `true` when the
/// working tree has zero changes across ALL extensions. Returns `false`
/// on either real work or a probe error (fail safe — run full gates).
fn try_short_circuit_clean_tree() -> bool {
    match working_tree_has_any_changes() {
        Ok(false) => {
            emit_event(
                json!({"msg": "exitpoint: working tree has zero changes, skipping cargo gates (fmt/acceptance)"}),
            );
            emit_done(EventVerdict::Shipped, None);
            true
        }
        Ok(true) => false,
        Err(detail) => {
            emit_event(
                json!({"msg": "exitpoint: working-tree probe failed; running full gates", "detail": detail}),
            );
            false
        }
    }
}

/// Step 1 (baseline `cargo fmt --all`): `Ok(())` to continue,
/// `Err(())` after the terminal `done failed` was emitted on a fmt
/// failure. Skipped (Ok) when there are no `.rs` files in the diff or
/// when cargo is absent from the container.
fn do_baseline_cargo_fmt(skip_rs_gates: bool) -> Result<(), ()> {
    if skip_rs_gates {
        emit_event(json!({"msg": "cargo fmt --all skipped (0 changed .rs files in diff)"}));
        return Ok(());
    }
    if !which_on_path("cargo") {
        emit_event(json!({"msg": "cargo fmt --all skipped (no cargo in container)"}));
        return Ok(());
    }
    emit_event(json!({"msg": "running cargo fmt --all (baseline)"}));
    match run_cargo_fmt() {
        Ok(()) => {
            emit_event(json!({"msg": "cargo fmt --all clean"}));
            Ok(())
        }
        Err(err) => {
            let detail = tail_lines(&err, FMT_ERR_TAIL);
            emit_event(json!({
                "error": "cargo fmt --all failed",
                "detail": detail,
            }));
            emit_finding(&mech_finding("cargo-fmt", "fmt", &detail));
            emit_done(
                EventVerdict::Failed,
                Some(DoneReason {
                    cause: "cargo_fmt_failed".into(),
                    exit_code: None,
                    disagreements: Vec::new(),
                }),
            );
            Err(())
        }
    }
}

/// Step 2 (acceptance self-check with bounded retries per
/// specs/concepts/agent_contract.md ## CoderSelfRetry): `Ok(())` once
/// acceptance passes; `Err(())` after the terminal `done failed` was
/// emitted on retry exhaustion.
fn run_acceptance_with_retries(ctx: &BriefContext) -> Result<(), ()> {
    let mut ac_retries = 0u32;
    loop {
        match run_acceptance(&ctx.acceptance) {
            Ok(()) => {
                emit_event(json!({"msg": "acceptance passed (self-check)"}));
                return Ok(());
            }
            Err(err) => {
                let detail = tail_lines(&err, ACCEPTANCE_ERR_TAIL);
                emit_event(json!({
                    "error": "acceptance failed (self-check)",
                    "detail": detail,
                }));
                emit_finding(&mech_finding("cargo", "acceptance", &detail));

                if ac_retries >= CoderSelfRetry::DEFAULT_MAX_ATTEMPTS {
                    emit_done(
                        EventVerdict::Failed,
                        Some(DoneReason {
                            cause: "acceptance_failed_after_retries".into(),
                            exit_code: None,
                            disagreements: Vec::new(),
                        }),
                    );
                    return Err(());
                }

                ac_retries += 1;
                emit_event(json!({
                    "msg": "acceptance self-retry",
                    "attempt": ac_retries,
                    "max": CoderSelfRetry::DEFAULT_MAX_ATTEMPTS,
                }));

                let wt_diff = git_diff_working_tree_head().unwrap_or_default();
                let retry_prompt = build_acceptance_retry_prompt(&detail, &wt_diff);
                let stream_tag = format!(".coder-retry-ac-{ac_retries}");
                let _ = stream_claude(&ctx.brief_id, &stream_tag, &retry_prompt);

                if which_on_path("cargo") {
                    let _ = run_cargo_fmt();
                }
            }
        }
    }
}

/// Step 2c (no-op short-circuit against `origin/<base>`): emit
/// `done shipped` with cause `no_op_short_circuit` and return `true`
/// when the staged diff against base is empty. `false` on real work,
/// or on a probe error (fall through to the has-staged check so the
/// regular `no_changes` failed emission can still fire).
fn try_short_circuit_noop_against_base(ctx: &BriefContext) -> bool {
    match git_diff_empty_against_base(&ctx.base_branch) {
        Ok(true) => {
            emit_event(json!({
                "msg": "no-op brief — acceptance passed but staged diff against base is empty",
                "base_branch": ctx.base_branch,
                "reason": "coder analysis: work already on base branch (acceptance passed but produced no changes)",
            }));
            emit_done(
                EventVerdict::Shipped,
                Some(DoneReason {
                    cause: "no_op_short_circuit".into(),
                    exit_code: None,
                    disagreements: Vec::new(),
                }),
            );
            true
        }
        Ok(false) => false,
        Err(detail) => {
            emit_event(json!({
                "warn": "no-op probe failed; falling back to has-staged check",
                "detail": detail,
            }));
            false
        }
    }
}

// ---------------------------------------------------------------------------
// Process helpers
// ---------------------------------------------------------------------------

fn git_config_global(pairs: &[(&str, &str)]) -> Result<(), String> {
    for (k, v) in pairs {
        let out = Command::new("git")
            .arg("config")
            .arg("--global")
            .arg(k)
            .arg(v)
            .current_dir(WORKSPACE_DIR)
            .output()
            .map_err(|e| format!("spawn git config {k}: {e}"))?;
        if !out.status.success() {
            let detail = String::from_utf8_lossy(&out.stderr);
            return Err(format!("git config {k}={v}: {detail}"));
        }
    }
    let dot_git = Path::new(WORKSPACE_DIR).join(".git");
    if !dot_git.is_dir() && !dot_git.is_file() {
        return Err(format!("{WORKSPACE_DIR} is not a git repo"));
    }
    Ok(())
}

fn which_on_path(name: &str) -> bool {
    Command::new(name)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

fn run_cargo_fmt() -> Result<(), Vec<u8>> {
    let out = Command::new("cargo")
        .arg("fmt")
        .arg("--all")
        .current_dir(WORKSPACE_DIR)
        .output()
        .map_err(|e| format!("spawn cargo fmt: {e}").into_bytes())?;
    if out.status.success() {
        Ok(())
    } else {
        let mut combined = out.stderr;
        if !out.stdout.is_empty() {
            combined.extend_from_slice(b"\n---stdout---\n");
            combined.extend_from_slice(&out.stdout);
        }
        Err(combined)
    }
}

fn run_cargo_fmt_quiet() {
    let _ = Command::new("cargo")
        .arg("fmt")
        .arg("--all")
        .current_dir(WORKSPACE_DIR)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn run_acceptance(acceptance: &str) -> Result<(), Vec<u8>> {
    // Bash uses `eval "$acceptance"`; sh -c is the POSIX equivalent.
    // Brief author is trusted (claude itself dispatches), but isolate the
    // working dir to /workspace and don't propagate the runner's stdin.
    let out = Command::new("sh")
        .arg("-c")
        .arg(acceptance)
        .current_dir(WORKSPACE_DIR)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("spawn sh -c acceptance: {e}").into_bytes())?;
    if out.status.success() {
        Ok(())
    } else {
        let mut combined = out.stderr;
        if !out.stdout.is_empty() {
            combined.extend_from_slice(b"\n---stdout---\n");
            combined.extend_from_slice(&out.stdout);
        }
        Err(combined)
    }
}

fn git_add_all() -> Result<(), String> {
    let out = Command::new("git")
        .arg("add")
        .arg("-A")
        .current_dir(WORKSPACE_DIR)
        .output()
        .map_err(|e| format!("spawn git add: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    Ok(())
}

/// Probe whether the STAGED diff against `origin/<base_branch>` is
/// empty. `Ok(true)` ⇒ no changes produced (no-op short-circuit
/// candidate); `Ok(false)` ⇒ real changes present; `Err(_)` on I/O
/// failure (caller falls back to the regular has-staged check).
///
/// Uses `--cached origin/<base>` (not `origin/<base>...HEAD`) so the
/// probe catches the coder's uncommitted-but-staged edits AND new
/// untracked files claude added via Write. Caller must run
/// `git_add_all()` before this so claude's working-tree edits are in
/// the index. Comparing `...HEAD` was a latent bug — HEAD == base
/// when claude has only uncommitted edits, so every real-work brief
/// tripped the no-op short-circuit (#495 beta v5/v6 failures).
fn git_diff_empty_against_base(base_branch: &str) -> Result<bool, String> {
    let out = Command::new("git")
        .arg("diff")
        .arg("--cached")
        .arg("--quiet")
        .arg(format!("origin/{base_branch}"))
        .current_dir(WORKSPACE_DIR)
        .output()
        .map_err(|e| format!("spawn git diff --cached --quiet: {e}"))?;
    match out.status.code() {
        // `--quiet` is exit 0 when there is no diff, exit 1 when there
        // is one. Anything else is a probe failure (bad ref, repo
        // corruption, …) — surface it so the caller can degrade.
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        Some(code) => Err(format!(
            "git diff exit {code}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )),
        None => Err(format!(
            "git diff terminated by signal: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )),
    }
}

fn diff_has_no_rs_files(base_branch: &str) -> Result<bool, String> {
    agentry_role_runtime::git_diff::diff_has_no_rs_files_in(
        std::path::Path::new(WORKSPACE_DIR),
        base_branch,
    )
}

fn working_tree_has_any_changes() -> Result<bool, String> {
    agentry_role_runtime::git_diff::working_tree_has_any_changes_in(std::path::Path::new(
        WORKSPACE_DIR,
    ))
}

fn git_has_staged_changes() -> Result<bool, String> {
    let out = Command::new("git")
        .arg("diff")
        .arg("--cached")
        .arg("--quiet")
        .current_dir(WORKSPACE_DIR)
        .output()
        .map_err(|e| format!("spawn git diff --cached --quiet: {e}"))?;
    // `--quiet` returns 0 when no diff, 1 when there is a diff.
    Ok(!out.status.success())
}

fn git_diff_cached_u0() -> Result<String, String> {
    let out = Command::new("git")
        .arg("diff")
        .arg("--cached")
        .arg("-U0")
        .current_dir(WORKSPACE_DIR)
        .output()
        .map_err(|e| format!("spawn git diff --cached -U0: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn git_commit(message: &str) -> Result<String, String> {
    let out = Command::new("git")
        .arg("commit")
        .arg("-m")
        .arg(message)
        .current_dir(WORKSPACE_DIR)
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
        .current_dir(WORKSPACE_DIR)
        .output()
        .map_err(|e| format!("spawn git rev-parse HEAD: {e}"))?;
    if !sha.status.success() {
        return Err(String::from_utf8_lossy(&sha.stderr).into_owned());
    }
    Ok(String::from_utf8_lossy(&sha.stdout).trim().to_string())
}

// ---------------------------------------------------------------------------
// Self-review (soft-fail claude call)
// ---------------------------------------------------------------------------

/// Run the self-review claude call. Returns `Ok(())` to continue the
/// pipeline (verbs all applied OR malformed reply tolerated). Returns
/// `Err(())` when the call surfaced unapplied verbs and the role-local
/// `done failed` was already emitted — caller should return without
/// continuing.
///
/// The `BareFailure` path retries up to `CoderSelfRetry::DEFAULT_MAX_ATTEMPTS`
/// times before emitting the terminal `done failed` with cause
/// `self_review_unapplied_after_retries` — per
/// specs/concepts/agent_contract.md ## CoderSelfRetry.
fn run_self_review(ctx: &BriefContext, staged_diff: &str) -> Result<(), ()> {
    let max_retries = CoderSelfRetry::DEFAULT_MAX_ATTEMPTS;
    let mut sr_retry = 0u32;
    let mut current_diff = staged_diff.to_string();

    loop {
        emit_event(json!({"msg": "running self-review (verb completeness)"}));
        let prompt = build_self_review_prompt(&ctx.issue_body, &current_diff);
        let Some(reply) = self_review_stream_reply(&ctx.brief_id, &prompt) else {
            return Ok(());
        };
        let Some(parsed) = self_review_parse_reply(&reply) else {
            return Ok(());
        };
        if parsed.all_applied {
            emit_event(json!({"msg": "self-review: all verbs applied"}));
            return Ok(());
        }

        match classify_self_review_unapplied(&parsed.unapplied) {
            SelfReviewClassification::Disagreement(disagreements) => {
                handle_self_review_disagreement(ctx, disagreements);
                return Err(());
            }
            SelfReviewClassification::BareFailure => {
                emit_unapplied_verb_findings(&parsed.unapplied);
                emit_event(json!({"error": "self-review found unapplied verbs"}));

                if sr_retry >= max_retries {
                    emit_done(
                        EventVerdict::Failed,
                        Some(DoneReason {
                            cause: "self_review_unapplied_after_retries".into(),
                            exit_code: None,
                            disagreements: Vec::new(),
                        }),
                    );
                    return Err(());
                }

                sr_retry += 1;
                current_diff = self_review_retry_round(
                    ctx,
                    &parsed.unapplied,
                    &current_diff,
                    sr_retry,
                    max_retries,
                );
            }
        }
    }
}

/// Stream the self-review claude reply. `Some(reply)` continues the
/// pipeline; `None` indicates a soft-fail (claude error or empty
/// transcript) — caller proceeds as if `all_applied:true` per bash's
/// historical `set -e + pipefail` semantics.
fn self_review_stream_reply(brief_id: &str, prompt: &str) -> Option<String> {
    match stream_claude(brief_id, ".self-review", prompt) {
        Ok(r) => Some(r),
        Err(StreamErr::ClaudeFailed { exit_code, .. }) => {
            emit_event(json!({
                "warn": "self-review claude call failed; proceeding",
                "exit_code": exit_code,
            }));
            None
        }
        Err(StreamErr::TranscriptEmpty { path }) => {
            emit_event(json!({
                "warn": "self-review transcript empty; proceeding",
                "transcript_path": path,
            }));
            None
        }
    }
}

/// Parse the self-review reply. `Some(_)` on a well-formed JSON object;
/// `None` when the reply has no JSON or is not an object — caller
/// degrades to "proceed to commit" and leaves enforcement to the
/// downstream reviewer-claude.
fn self_review_parse_reply(reply: &str) -> Option<SelfReviewResult> {
    if let Some(p) = parse_self_review_object(reply) {
        return Some(p);
    }
    if reply.contains('{') && reply.contains('}') {
        emit_event(json!({"warn": "self-review response not a JSON object; proceeding"}));
    } else {
        emit_event(json!({"warn": "self-review response missing JSON braces; proceeding"}));
    }
    None
}

/// Commit any staged work and emit `done failed` with cause
/// `self_review_disagreed` so the FSM parks the brief in
/// AwaitingCaptainDecision. Without the commit, captain accept would
/// see an empty HEAD diff and reviewer-claude downstream would abort
/// with cause `empty_diff`. NothingStaged is benign and emits a
/// distinct event (not a warn) to avoid noise.
fn handle_self_review_disagreement(
    ctx: &BriefContext,
    disagreements: Vec<orchestrator_types::lifecycle::DisagreementSummary>,
) {
    emit_event(json!({
        "msg": "self-review: deliberate disagreement, parking for captain decision",
        "disagreement_count": disagreements.len(),
    }));

    match agentry_role_runtime::git_diff::commit_disagreement_work(
        &ctx.brief_id,
        &ctx.issue_title,
        std::path::Path::new(WORKSPACE_DIR),
    ) {
        Ok(agentry_role_runtime::git_diff::CommitDisagreementOutcome::Committed(sha)) => {
            emit_event(json!({
                "msg": "committed staged work pre-disagreement-park",
                "branch": ctx.branch,
                "sha": sha,
            }));
            match agentry_role_runtime::git_diff::push_disagreement_branch(
                &ctx.brief_id,
                std::path::Path::new(WORKSPACE_DIR),
            ) {
                Ok(()) => {
                    emit_event(json!({
                        "msg": "pushed disagreement branch to origin",
                        "branch": ctx.branch,
                    }));
                }
                Err(detail) => {
                    emit_event(json!({
                        "warn": "push_disagreement_branch failed; local commit at sha is preserved but unpushed",
                        "detail": detail,
                        "sha": sha,
                    }));
                }
            }
        }
        Ok(agentry_role_runtime::git_diff::CommitDisagreementOutcome::NothingStaged) => {
            emit_event(json!({
                "msg": "no staged work to commit pre-disagreement-park; skipping",
                "branch": ctx.branch,
            }));
        }
        Err(detail) => {
            emit_event(json!({
                "warn": "pre-disagreement commit failed; captain accept will see empty diff",
                "detail": detail,
            }));
        }
    }

    emit_done(
        EventVerdict::Failed,
        Some(DoneReason {
            cause: "self_review_disagreed".into(),
            exit_code: None,
            disagreements,
        }),
    );
}

/// Emit one blocker finding per unapplied verb (completeness category,
/// origin `coder-self-review`).
fn emit_unapplied_verb_findings(unapplied: &[UnappliedVerb]) {
    for v in unapplied {
        emit_finding(&ReviewFinding {
            file: None,
            line: None,
            severity: Severity::Blocker,
            origin: FindingOrigin::Model {
                reviewer_agent_id: "coder-self-review".into(),
            },
            category: "completeness".into(),
            message: format!(
                "unapplied verb: {} (coder did: {}, rationale: {})",
                v.verb,
                v.applied_form_or_dash(),
                v.rationale_or_dash()
            ),
            suggested_fix: None,
            prohibitions: Vec::new(),
            requirements: Vec::new(),
        });
    }
}

/// Dispatch one self-review retry round: emit the attempt event, build
/// and stream the retry prompt, re-stage, and return the refreshed
/// staged-vs-base diff for the next iteration.
fn self_review_retry_round(
    ctx: &BriefContext,
    unapplied: &[UnappliedVerb],
    current_diff: &str,
    attempt: u32,
    max_retries: u32,
) -> String {
    emit_event(json!({
        "msg": "self-review unapplied; attempting self-retry",
        "attempt": attempt,
        "max": max_retries,
    }));

    let unapplied_summary = unapplied
        .iter()
        .map(|v| format!("  - {}", v.verb))
        .collect::<Vec<_>>()
        .join("\n");
    let retry_prompt = build_self_review_retry_prompt(&unapplied_summary, current_diff);
    let stream_tag = format!(".coder-retry-sr-{attempt}");
    let _ = stream_claude(&ctx.brief_id, &stream_tag, &retry_prompt);

    let _ = git_add_all();
    git_diff_cached_against_base(&ctx.base_branch).unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Retry prompt builders (per agent_contract.md ## CoderSelfRetry)
// ---------------------------------------------------------------------------

fn build_acceptance_retry_prompt(failure_detail: &str, current_diff: &str) -> String {
    format!(
        "The acceptance command failed. Fix the issues described below, then stop.\n\
         Operate only inside /workspace. Do not revert correct changes.\n\
         \n\
         ACCEPTANCE FAILURE OUTPUT:\n\
         {failure_detail}\n\
         \n\
         CURRENT DIFF (what was changed before the gate ran):\n\
         {current_diff}\n\
         \n\
         Fix the failing checks so the acceptance command passes.\n"
    )
}

fn build_self_review_retry_prompt(unapplied_summary: &str, staged_diff: &str) -> String {
    format!(
        "The self-review check found unapplied verbs. Apply each one now.\n\
         Operate only inside /workspace. Do not revert already-applied changes.\n\
         \n\
         UNAPPLIED VERBS:\n\
         {unapplied_summary}\n\
         \n\
         CURRENT STAGED DIFF (what has been applied so far):\n\
         {staged_diff}\n\
         \n\
         Apply each unapplied verb as specified in the original task body.\n"
    )
}

fn git_diff_working_tree_head() -> Result<String, String> {
    let out = Command::new("git")
        .arg("diff")
        .arg("HEAD")
        .current_dir(WORKSPACE_DIR)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("spawn git diff HEAD: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

// ---------------------------------------------------------------------------
// dead-pub-check JSONL pipeline
// ---------------------------------------------------------------------------

fn run_dead_pub_check_phase() {
    emit_event(json!({"msg": "running dead-pub-check"}));
    let diff_text = match git_diff_cached_u0() {
        Ok(d) => d,
        Err(e) => {
            emit_event(json!({
                "warn": "dead-pub-check: git diff --cached -U0 failed",
                "detail": e,
            }));
            return;
        }
    };
    let stdin_payload = json!({
        "diff": diff_text,
        "workspace_root": WORKSPACE_DIR,
    })
    .to_string();
    let mut cmd = Command::new("dead-pub-check");
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            emit_event(json!({
                "warn": "dead-pub-check failed",
                "detail": format!("spawn: {e}"),
            }));
            return;
        }
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(stdin_payload.as_bytes());
    }
    let out = match child.wait_with_output() {
        Ok(o) => o,
        Err(e) => {
            emit_event(json!({
                "warn": "dead-pub-check failed",
                "detail": format!("wait: {e}"),
            }));
            return;
        }
    };
    if !out.status.success() {
        let detail = tail_bytes(&out.stderr, DEAD_PUB_ERR_TAIL);
        emit_event(json!({
            "warn": "dead-pub-check failed",
            "detail": detail,
        }));
        return;
    }
    let body = String::from_utf8_lossy(&out.stdout);
    for line in body.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let v: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let sev = v.get("severity").and_then(Value::as_str).unwrap_or("warn");
        let category = v
            .get("category")
            .and_then(Value::as_str)
            .unwrap_or("dead-pub")
            .to_string();
        let message = v
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("<malformed finding>")
            .to_string();
        if sev == "warn" {
            emit_finding(&mech_finding_warn("ra-query", &category, &message));
        } else {
            emit_event(json!({
                "msg": "dead_pub_info",
                "severity": sev,
                "category": category,
                "detail": message,
            }));
        }
    }
}

// ---------------------------------------------------------------------------
// Pre-commit callers gate
// ---------------------------------------------------------------------------

const PUBLIC_API_ALLOWLIST_PATH: &str = "/workspace/docs/public_api_allowlist.toml";

fn run_pre_commit_callers_gate(ctx: &BriefContext) -> Result<(), ()> {
    emit_event(json!({"msg": "running pre-commit callers gate"}));

    let diff_text = match git_diff_cached_against_base(&ctx.base_branch) {
        Ok(d) => d,
        Err(e) => {
            emit_event(json!({
                "msg": "pre-commit callers gate skipped",
                "reason": format!("git diff vs base failed: {e}"),
            }));
            return Ok(());
        }
    };
    let items = parse_new_pub_items(&diff_text);
    if items.is_empty() {
        emit_event(json!({"msg": "pre-commit callers gate: no new pub items"}));
        return Ok(());
    }

    let allowlist = read_allowlist();

    let decision = decide_gate(
        ra_query_present(),
        &items,
        &allowlist,
        ra_query_callers_count,
    );
    match decision {
        GateDecision::SkippedNoRaQuery => {
            emit_event(json!({
                "msg": "pre-commit callers gate skipped",
                "reason": "ra-query binary not on PATH",
            }));
            Ok(())
        }
        GateDecision::SkippedResolverFailed(detail) => {
            emit_event(json!({
                "msg": "pre-commit callers gate skipped",
                "reason": format!("ra-query callers failed: {detail}"),
            }));
            Ok(())
        }
        GateDecision::Clean => {
            emit_event(json!({"msg": "pre-commit callers gate: clean"}));
            Ok(())
        }
        GateDecision::BlockersFired(findings) => {
            let count = findings.len();
            for f in &findings {
                emit_finding(f);
            }
            emit_event(json!({
                "error": "pre-commit callers gate: blockers fired",
                "blocker_count": count,
            }));
            emit_done(
                EventVerdict::Failed,
                Some(DoneReason {
                    cause: "pre_commit_callers_gate_failed".into(),
                    exit_code: None,
                    disagreements: Vec::new(),
                }),
            );
            Err(())
        }
    }
}

fn read_allowlist() -> PublicApiAllowlist {
    match fs::read_to_string(PUBLIC_API_ALLOWLIST_PATH) {
        Ok(raw) => {
            let (allowlist, warn) = parse_allowlist_toml(&raw);
            if let Some(reason) = warn {
                emit_event(json!({
                    "warn": "public_api_allowlist parse warning",
                    "detail": reason,
                }));
            }
            allowlist
        }
        Err(_) => PublicApiAllowlist::default(),
    }
}

/// Diff the staged INDEX against the merge-base with `origin/<base_branch>`.
///
/// Used by pre-commit gates (self-review and the callers gate) that run BEFORE
/// the coder's `git commit`. At that point the work is staged but not
/// committed, so the committed form (the `origin/<base>...HEAD` range) returns
/// empty and the gate false-flags every change as unapplied — the #715
/// regression. `--merge-base origin/<base> --cached` diffs the index
/// against the branch-point, so it captures BOTH a first attempt's
/// staged-uncommitted work AND a rework round's already-committed-since-base
/// work (#639's case). It is also robust to `origin/<base>` advancing while
/// the brief runs: the merge-base anchors the diff to the branch-point, so an
/// advanced base does not inject spurious deletions the way a two-dot
/// `--cached origin/<base>` would.
fn git_diff_cached_against_base(base_branch: &str) -> Result<String, String> {
    let out = Command::new("git")
        .arg("diff")
        .arg("--cached")
        .arg("--merge-base")
        .arg(format!("origin/{base_branch}"))
        .current_dir(WORKSPACE_DIR)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("spawn git diff --cached --merge-base: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn ra_query_callers_count(name: &str) -> Result<usize, String> {
    let json = run_ra_query(&["callers", name, "--format", "json"])?;
    if let Some(arr) = json.get("callers").and_then(Value::as_array) {
        return Ok(arr.len());
    }
    if let Some(arr) = json.as_array() {
        return Ok(arr.len());
    }
    Ok(0)
}
