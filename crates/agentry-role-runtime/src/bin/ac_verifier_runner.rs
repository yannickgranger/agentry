//! ac-verifier-runner — workspace-prep + provider-invocation wrapper.
//!
//! Ports the three `AC_VERIFIER_{CLAUDE,GEMINI,GROK}_AGENTRY_SCRIPT` bash
//! entrypoints to one Rust binary parameterized by `--provider`. The bash
//! versions were ~70 lines each, 99 % identical. EPIC #161 Wave 1.3.
//!
//! Behaviour preserved verbatim from bash:
//!
//! - read startup bundle on stdin
//! - extract `permit.agent_id`, `brief.payload.{base_branch,issue_body,acceptance_criteria}`
//! - empty/null AC list → emit_event "skipping" + emit_done shipped (fast path)
//! - workspace not a git repo → emit_event error + emit_done shipped
//! - `git fetch origin <base_branch>` failure → emit_event "git fetch failed" + emit_done shipped
//! - `git diff origin/<base_branch>..HEAD` failure → emit_event "git diff failed" + emit_done shipped
//! - provider binary not on PATH → emit_event "ac_verifier_unavailable" + emit_done shipped
//! - `timeout $CLAUDE_P_TIMEOUT <binary> <<<bundle>` invocation failure → emit_event
//!   "<provider> invocation failed" + emit_done shipped
//! - outcome.outcome == "rework" → emit one finding per `outcome.findings[i]` then
//!   emit_done rework_needed
//! - otherwise → emit_done shipped
//!
//! Every degradation path emits `done shipped` (NOT failed) on purpose: the
//! bash kept reviewer-claude as the architectural backstop, and a `failed`
//! verdict here would short-circuit the topology before the reviewer runs.
//!
//! `DoneGuard` covers the residual path where the binary unwinds without
//! reaching one of the explicit `emit_done` calls (panic, abrupt return) —
//! the daemon always sees a terminal `done` event. EPIC #161 B0 invariant.

use std::io::{self, Write};
use std::process::{Command, Stdio};

use agentry_role_runtime::behavior_anchor::{
    behavior_names_test, collect_behavior_assertions, collect_behavior_prose,
    diff_touches_test_surface,
};
use agentry_role_runtime::bundle::read_bundle_value;
use agentry_role_runtime::claude::Provider;
use agentry_role_runtime::git_diff::workspace_is_git_repo;
use agentry_role_runtime::parse_util::{tail_bytes, tail_lines};
use agentry_role_runtime::precommit_gate::{drop_ungrounded_model_blockers, parse_severity};
use agentry_role_runtime::trace::{emit_done, emit_event, emit_finding, DoneGuard};
use orchestrator_types::{AssertionId, EventVerdict, FindingOrigin, ReviewFinding, Severity};
use serde_json::{json, Value};

fn main() {
    if agentry_role_runtime::build_provenance::handle_version_flag() {
        std::process::exit(0);
    }
    let _guard = DoneGuard::new();

    let (provider, mode) = match parse_args() {
        Ok(pm) => pm,
        Err(msg) => {
            emit_event(json!({
                "error": "ac-verifier-runner: bad arguments",
                "detail": msg,
            }));
            // Match bash degradation envelope: shipped, not failed.
            emit_done(EventVerdict::Shipped, None);
            return;
        }
    };

    let bundle = match read_bundle_value() {
        Ok(v) => v,
        Err(e) => {
            emit_event(json!({
                "error": "failed to parse startup bundle",
                "detail": e.to_string(),
            }));
            emit_done(EventVerdict::Shipped, None);
            return;
        }
    };

    let agent_id = bundle
        .pointer("/permit/agent_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let base_branch = bundle
        .pointer("/brief/payload/base_branch")
        .and_then(Value::as_str)
        .unwrap_or("develop")
        .to_string();
    let verb_body = bundle
        .pointer("/brief/payload/issue_body")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    // Behavior mode: dedicated path that applies the mechanical test-evidence
    // predicate pre-LLM and emits per-anchor trace events
    // (specs/concepts/ac_verifier.md #### Behavior-anchor mode).
    if mode == Mode::Behavior {
        run_behavior_mode_main(&bundle, provider, &agent_id, &base_branch);
        return;
    }

    // Acceptance mode: judge `payload.acceptance_criteria` against the diff.
    // Empty criteria → skip without spending tokens.
    let criteria = match build_criteria(&bundle, provider, mode) {
        Some(c) => c,
        None => return,
    };

    if !workspace_is_git_repo("/workspace") {
        emit_event(json!({
            "error": "workspace is not a git repo — coder did not produce it",
        }));
        emit_done(EventVerdict::Shipped, None);
        return;
    }

    if let Err(err) = git_fetch_origin(&base_branch) {
        emit_event(json!({
            "msg": "git fetch failed — degrading to shipped",
            "detail": err,
        }));
        emit_done(EventVerdict::Shipped, None);
        return;
    }

    let diff_text = match git_diff_against(&base_branch) {
        Ok(d) => d,
        Err(err) => {
            emit_event(json!({
                "msg": "git diff failed — degrading to shipped",
                "detail": err,
            }));
            emit_done(EventVerdict::Shipped, None);
            return;
        }
    };

    let inner = json!({
        "acceptance_criteria": criteria,
        "diff": diff_text,
        "verb_body": verb_body,
    });
    let inner_json = serde_json::to_string(&inner).unwrap_or_else(|_| String::from("{}"));

    let outcome_text = match invoke_provider(provider, &inner_json) {
        Ok(out) => out,
        Err(InvokeErr::NotFound) => {
            emit_event(json!({
                "warn": "ac_verifier_unavailable",
                "detail": format!(
                    "{} binary not on PATH; reviewer-claude is the backstop",
                    provider.binary_name(),
                ),
            }));
            emit_done(EventVerdict::Shipped, None);
            return;
        }
        Err(InvokeErr::Failed {
            exit_code,
            stderr_tail,
        }) => {
            emit_event(json!({
                "msg": format!(
                    "{} invocation failed — degrading to shipped",
                    provider.binary_name(),
                ),
                "exit_code": exit_code,
                "detail": stderr_tail,
            }));
            emit_done(EventVerdict::Shipped, None);
            return;
        }
    };

    dispatch_outcome(provider, &agent_id, &outcome_text);
}

/// The verification surface this runner judges against the diff.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Judge `payload.acceptance_criteria` (the default — the ac-verifier tier).
    Acceptance,
    /// Judge the prose behavior descriptions of the contract's `Behavior`
    /// anchors (the `behavior-anchor-verifier` path). No test path or name is
    /// matched — only whether the behavior is present in the diff.
    Behavior,
}

impl Mode {
    fn parse(s: &str) -> Option<Mode> {
        match s {
            "acceptance" => Some(Mode::Acceptance),
            "behavior" => Some(Mode::Behavior),
            _ => None,
        }
    }
}

/// Parse `--provider <p>`/`--provider=<p>` and `--mode <m>`/`--mode=<m>` in one
/// pass (so neither flag rejects the other as an unknown argument). Provider
/// falls back to `AGENTRY_AC_VERIFIER_PROVIDER`; mode defaults to `acceptance`.
fn parse_args() -> Result<(Provider, Mode), String> {
    let (provider, mode) = parse_flags(std::env::args().skip(1))?;
    let provider = match provider {
        Some(p) => p,
        None => provider_from_env()?
            .ok_or_else(|| "--provider <claude|gemini|grok|mistral> is required".to_string())?,
    };
    Ok((provider, mode.unwrap_or(Mode::Acceptance)))
}

/// Walk the raw argument list and collect both flags; neither flag may
/// reject the other as an unknown argument.
fn parse_flags(
    mut args: impl Iterator<Item = String>,
) -> Result<(Option<Provider>, Option<Mode>), String> {
    let mut provider: Option<Provider> = None;
    let mut mode: Option<Mode> = None;
    while let Some(a) = args.next() {
        process_arg(&a, &mut args, &mut provider, &mut mode)?;
    }
    Ok((provider, mode))
}

/// Dispatch one argument token: update `provider` or `mode` from the flag
/// and its value, consuming the next token from `args` for space-separated
/// forms. Returns `Err` on unrecognised arguments.
fn process_arg(
    a: &str,
    args: &mut impl Iterator<Item = String>,
    provider: &mut Option<Provider>,
    mode: &mut Option<Mode>,
) -> Result<(), String> {
    if a == "--provider" {
        let v = args
            .next()
            .ok_or_else(|| "--provider requires a value".to_string())?;
        *provider = Some(parse_provider_value(&v)?);
    } else if let Some(rest) = a.strip_prefix("--provider=") {
        *provider = Some(parse_provider_value(rest)?);
    } else if a == "--mode" {
        let v = args
            .next()
            .ok_or_else(|| "--mode requires a value".to_string())?;
        *mode = Some(parse_mode_value(&v)?);
    } else if let Some(rest) = a.strip_prefix("--mode=") {
        *mode = Some(parse_mode_value(rest)?);
    } else {
        return Err(format!("unknown argument '{a}'"));
    }
    Ok(())
}

fn parse_provider_value(v: &str) -> Result<Provider, String> {
    Provider::parse(v)
        .ok_or_else(|| format!("unknown provider '{v}' (expected claude|gemini|grok|mistral)"))
}

fn parse_mode_value(v: &str) -> Result<Mode, String> {
    Mode::parse(v).ok_or_else(|| format!("unknown mode '{v}' (expected acceptance|behavior)"))
}

/// Fallback when `--provider` is absent: `AGENTRY_AC_VERIFIER_PROVIDER`.
/// Unset env is `Ok(None)`; a set-but-unknown value is an error.
fn provider_from_env() -> Result<Option<Provider>, String> {
    match std::env::var("AGENTRY_AC_VERIFIER_PROVIDER") {
        Ok(val) => Provider::parse(&val).map(Some).ok_or_else(|| {
            format!("unknown provider '{val}' in AGENTRY_AC_VERIFIER_PROVIDER (expected claude|gemini|grok|mistral)")
        }),
        Err(_) => Ok(None),
    }
}

/// Resolve the criteria list for the given mode. Returns `None` (after
/// emitting a shipped event) when there is nothing to verify — the caller
/// should return immediately. In acceptance mode the source is
/// `payload.acceptance_criteria`; in behavior mode it is the prose
/// descriptions of the contract's Behavior anchors.
fn build_criteria(bundle: &Value, provider: Provider, mode: Mode) -> Option<Vec<Value>> {
    match mode {
        Mode::Acceptance => match bundle.pointer("/brief/payload/acceptance_criteria") {
            Some(Value::Array(arr)) if !arr.is_empty() => Some(arr.clone()),
            _ => {
                emit_event(json!({
                    "msg": format!(
                        "no acceptance_criteria in payload — skipping {}",
                        provider.binary_name(),
                    ),
                }));
                emit_done(EventVerdict::Shipped, None);
                None
            }
        },
        Mode::Behavior => {
            let prose = collect_behavior_prose(bundle);
            if prose.is_empty() {
                emit_event(json!({
                    "msg": format!(
                        "no Behavior anchors in contract — skipping {}",
                        provider.binary_name(),
                    ),
                }));
                emit_done(EventVerdict::Shipped, None);
                return None;
            }
            Some(prose.into_iter().map(Value::String).collect())
        }
    }
}

fn git_fetch_origin(base_branch: &str) -> Result<(), String> {
    let out = Command::new("git")
        // `-c http.sslVerify=false`: agency.lab serves a self-signed cert not
        // in the container CA bundle. Coder/shipper disable verification the
        // same way; the GIT_SSL_NO_VERIFY env path is not honored here
        // (#1341/#1391) — without this the verifier loops the brief to
        // budget-exhaust on every fetch.
        .arg("-c")
        .arg("http.sslVerify=false")
        .arg("fetch")
        .arg("origin")
        .arg(base_branch)
        .current_dir("/workspace")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("spawn git fetch: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    // Bash captured stdout+stderr together via `>/tmp/acv_fetch.err 2>&1`,
    // then `tail -20`. Combine streams and tail the last 20 lines to match.
    let mut combined = Vec::with_capacity(out.stdout.len() + out.stderr.len());
    combined.extend_from_slice(&out.stdout);
    combined.extend_from_slice(&out.stderr);
    Err(tail_lines(&combined, 20))
}

fn git_diff_against(base_branch: &str) -> Result<String, String> {
    let range = format!("origin/{base_branch}..HEAD");
    let out = Command::new("git")
        .arg("diff")
        .arg(&range)
        .current_dir("/workspace")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("spawn git diff: {e}"))?;
    if !out.status.success() {
        return Err(tail_lines(&out.stderr, 20));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

enum InvokeErr {
    NotFound,
    Failed { exit_code: i32, stderr_tail: String },
}

fn invoke_provider(provider: Provider, inner_json: &str) -> Result<String, InvokeErr> {
    // Mirror bash exactly: `timeout "$CLAUDE_P_TIMEOUT" <binary> <<<json`.
    // Spawning the host `timeout(1)` keeps wall-clock semantics identical
    // (exit 124 on TLE) without pulling in a Rust async timeout dep.
    let timeout_secs = std::env::var("CLAUDE_P_TIMEOUT").unwrap_or_else(|_| "1200".into());
    let mut cmd = Command::new("timeout");
    cmd.arg(&timeout_secs)
        .arg(provider.binary_name())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            // `timeout` itself missing is fatal; treat the same as the binary
            // missing — both are "ac-verifier infra not available". The bash
            // distinguished between binary-missing (warn) and binary-failed
            // (exit_code) but never had to consider missing `timeout`
            // (coreutils ships it). Surface as NotFound to stay conservative.
            return Err(InvokeErr::NotFound);
        }
        Err(e) => {
            return Err(InvokeErr::Failed {
                exit_code: -1,
                stderr_tail: format!("spawn timeout(1): {e}"),
            });
        }
    };

    if let Some(mut stdin) = child.stdin.take() {
        if let Err(e) = stdin.write_all(inner_json.as_bytes()) {
            return Err(InvokeErr::Failed {
                exit_code: -1,
                stderr_tail: format!("write stdin: {e}"),
            });
        }
    }

    let out = match child.wait_with_output() {
        Ok(o) => o,
        Err(e) => {
            return Err(InvokeErr::Failed {
                exit_code: -1,
                stderr_tail: format!("wait child: {e}"),
            });
        }
    };

    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }

    // exit 127 from `timeout` = command-not-found. Map to NotFound so the
    // emit matches the bash `command -v` pre-flight branch.
    let code = out.status.code().unwrap_or(-1);
    if code == 127 {
        return Err(InvokeErr::NotFound);
    }
    let tail = tail_bytes(&out.stderr, 2048);
    Err(InvokeErr::Failed {
        exit_code: code,
        stderr_tail: tail,
    })
}

/// Behavior mode entry point: checks for empty anchors (fast-path ship), runs
/// git to get the diff, then delegates to the mechanical predicate + optional
/// provider call via helpers.
fn run_behavior_mode_main(bundle: &Value, provider: Provider, agent_id: &str, base_branch: &str) {
    let assertions = collect_behavior_assertions(bundle);
    if assertions.is_empty() {
        emit_event(json!({
            "msg": format!(
                "no Behavior anchors in contract — skipping {}",
                provider.binary_name(),
            ),
        }));
        emit_done(EventVerdict::Shipped, None);
        return;
    }

    if !workspace_is_git_repo("/workspace") {
        emit_event(json!({
            "error": "workspace is not a git repo — coder did not produce it",
        }));
        emit_done(EventVerdict::Shipped, None);
        return;
    }
    if let Err(err) = git_fetch_origin(base_branch) {
        emit_event(json!({
            "msg": "git fetch failed — degrading to shipped",
            "detail": err,
        }));
        emit_done(EventVerdict::Shipped, None);
        return;
    }
    let diff_text = match git_diff_against(base_branch) {
        Ok(d) => d,
        Err(err) => {
            emit_event(json!({
                "msg": "git diff failed — degrading to shipped",
                "detail": err,
            }));
            emit_done(EventVerdict::Shipped, None);
            return;
        }
    };

    let has_test_surface = diff_touches_test_surface(&diff_text);
    let n_total = assertions.len();
    let (mechanical_findings, provider_criteria) =
        partition_behavior_anchors(&assertions, has_test_surface);
    let n_mechanical = mechanical_findings.len();
    let n_provider = provider_criteria.len();

    let (provider_findings, is_degrade_open) = if provider_criteria.is_empty() {
        (Vec::new(), false)
    } else {
        invoke_behavior_provider(provider, agent_id, &provider_criteria, &diff_text, bundle)
    };

    emit_event(json!({
        "behavior_mode_terminal": if is_degrade_open { "degrade_open" } else { "judgment" },
        "anchors_total": n_total,
        "anchors_mechanical_failed": n_mechanical,
        "anchors_provider_judged": n_provider,
    }));

    let mut all_findings: Vec<ReviewFinding> = mechanical_findings;
    all_findings.extend(provider_findings);

    let dropped = drop_ungrounded_model_blockers(&mut all_findings);
    if dropped > 0 {
        emit_event(json!({
            "msg": format!(
                "{} dropped {} ungrounded blocker finding(s) (a rework blocker needs a comment + file:line)",
                provider.binary_name(),
                dropped,
            ),
        }));
    }

    let has_blocker = all_findings
        .iter()
        .any(|f| matches!(f.severity, Severity::Blocker));

    if !all_findings.is_empty() {
        emit_event(json!({
            "msg": format!("behavior-anchor-verifier: {} finding(s)", all_findings.len()),
        }));
        for f in &all_findings {
            emit_finding(f);
        }
    }

    if has_blocker {
        emit_done(EventVerdict::ReworkNeeded, None);
    } else {
        emit_event(json!({
            "msg": format!(
                "{} shipped — all behavior anchors passed or degrade-open",
                provider.binary_name(),
            ),
        }));
        emit_done(EventVerdict::Shipped, None);
    }
}

/// Split behavior assertions into mechanically-failed findings and criteria
/// that require provider judgment. For each assertion whose prose names a test
/// AND the diff has no test surface, emits a per-anchor trace event and
/// produces a `Mechanical` blocker finding — without consulting the provider.
fn partition_behavior_anchors(
    assertions: &[(AssertionId, String)],
    has_test_surface: bool,
) -> (Vec<ReviewFinding>, Vec<(String, String)>) {
    let mut mechanical_findings = Vec::new();
    let mut provider_criteria = Vec::new();

    for (id, prose) in assertions {
        if behavior_names_test(prose) && !has_test_surface {
            emit_event(json!({
                "behavior_anchor_verdict": "failed",
                "anchor_id": id.to_string(),
                "motive": "test-evidence required: diff touches no test surface",
                "source": "mechanical",
            }));
            mechanical_findings.push(ReviewFinding {
                file: None,
                line: None,
                severity: Severity::Blocker,
                origin: FindingOrigin::Mechanical {
                    tool: "behavior-test-predicate".to_string(),
                    rule: None,
                },
                category: "behavior-anchor-violation".to_string(),
                message: format!(
                    "behavior anchor {} requires test evidence but diff touches no test surface: {}",
                    id, prose
                ),
                suggested_fix: None,
                prohibitions: Vec::new(),
                requirements: Vec::new(),
            });
        } else {
            provider_criteria.push((id.to_string(), prose.clone()));
        }
    }

    (mechanical_findings, provider_criteria)
}

/// Invoke the provider for behavior anchors that need judgment. Emits
/// per-anchor trace events for each criterion and returns the collected
/// `ReviewFinding` list plus whether the outcome is degrade-open.
fn invoke_behavior_provider(
    provider: Provider,
    agent_id: &str,
    criteria: &[(String, String)],
    diff_text: &str,
    bundle: &Value,
) -> (Vec<ReviewFinding>, bool) {
    let criteria_values: Vec<Value> = criteria
        .iter()
        .map(|(_, prose)| Value::String(prose.clone()))
        .collect();
    let verb_body = bundle
        .pointer("/brief/payload/issue_body")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let inner = json!({
        "acceptance_criteria": criteria_values,
        "diff": diff_text,
        "verb_body": verb_body,
    });
    let inner_json = serde_json::to_string(&inner).unwrap_or_else(|_| "{}".to_string());

    match invoke_provider(provider, &inner_json) {
        Ok(outcome_text) => process_provider_behavior_outcome(&outcome_text, criteria, agent_id),
        Err(InvokeErr::NotFound) => {
            emit_event(json!({
                "warn": "ac_verifier_unavailable",
                "detail": format!(
                    "{} binary not on PATH; degrade-open for {} behavior anchor(s)",
                    provider.binary_name(),
                    criteria.len(),
                ),
            }));
            for (id_str, _) in criteria {
                emit_event(json!({
                    "behavior_anchor_verdict": "uncertain",
                    "anchor_id": id_str,
                    "motive": "provider unavailable — degrade-open",
                    "source": "degrade_open",
                }));
            }
            (Vec::new(), true)
        }
        Err(InvokeErr::Failed {
            exit_code,
            stderr_tail,
        }) => {
            emit_event(json!({
                "msg": format!(
                    "{} invocation failed — degrading to shipped for {} behavior anchor(s)",
                    provider.binary_name(),
                    criteria.len(),
                ),
                "exit_code": exit_code,
                "detail": stderr_tail,
            }));
            for (id_str, _) in criteria {
                emit_event(json!({
                    "behavior_anchor_verdict": "uncertain",
                    "anchor_id": id_str,
                    "motive": "provider invocation failed — degrade-open",
                    "source": "degrade_open",
                }));
            }
            (Vec::new(), true)
        }
    }
}

/// Parse the provider binary's outcome JSON, emit per-anchor trace events,
/// and return `ReviewFinding` objects for any failed verdicts.
fn process_provider_behavior_outcome(
    outcome_text: &str,
    criteria: &[(String, String)],
    agent_id: &str,
) -> (Vec<ReviewFinding>, bool) {
    let parsed: Value = serde_json::from_str(outcome_text).unwrap_or(Value::Null);
    let outcome_str = parsed
        .get("outcome")
        .and_then(Value::as_str)
        .unwrap_or("shipped");
    let raw_findings = parsed
        .get("findings")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    for (id_str, prose) in criteria {
        let verdict = if raw_findings
            .iter()
            .any(|f| behavior_finding_matches(f, prose))
        {
            "failed"
        } else {
            "passed"
        };
        emit_event(json!({
            "behavior_anchor_verdict": verdict,
            "anchor_id": id_str,
            "motive": "provider judgment",
            "source": "provider",
        }));
    }

    if outcome_str != "rework" {
        return (Vec::new(), false);
    }

    let findings = raw_findings
        .iter()
        .map(|f| raw_finding_to_review(f, agent_id))
        .collect();

    (findings, false)
}

/// Check whether a raw provider finding message corresponds to the given
/// behavior prose. The provider binary formats messages as
/// `"AC not met: <prose> — evidence: <evidence>"`, so the prose is a prefix.
fn behavior_finding_matches(finding: &Value, prose: &str) -> bool {
    let msg = finding.get("message").and_then(Value::as_str).unwrap_or("");
    msg.starts_with(&format!("AC not met: {prose}"))
}

/// Convert a raw finding JSON object from a provider binary into a
/// `ReviewFinding` with `Model` origin.
fn raw_finding_to_review(f: &Value, agent_id: &str) -> ReviewFinding {
    let severity = parse_severity(f.get("severity").and_then(Value::as_str));
    let category = f
        .get("category")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let message = f
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let file = f
        .get("file")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let line = f
        .get("line")
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok());
    ReviewFinding {
        file,
        line,
        severity,
        origin: FindingOrigin::Model {
            reviewer_agent_id: agent_id.to_string(),
        },
        category,
        message,
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }
}

fn dispatch_outcome(provider: Provider, agent_id: &str, outcome_text: &str) {
    let parsed: Value = serde_json::from_str(outcome_text).unwrap_or(Value::Null);
    let outcome_str = parsed
        .get("outcome")
        .and_then(Value::as_str)
        .unwrap_or("shipped");

    if outcome_str != "rework" {
        emit_event(json!({
            "msg": format!(
                "{} shipped — all acceptance criteria met or unverifiable",
                provider.binary_name(),
            ),
        }));
        emit_done(EventVerdict::Shipped, None);
        return;
    }

    let raw_findings = parsed
        .get("findings")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut findings: Vec<ReviewFinding> = raw_findings
        .iter()
        .map(|f| {
            let severity = parse_severity(f.get("severity").and_then(Value::as_str));
            let category = f
                .get("category")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let message = f
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let file = f
                .get("file")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let line = f
                .get("line")
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok());
            ReviewFinding {
                file,
                line,
                severity,
                origin: FindingOrigin::Model {
                    reviewer_agent_id: agent_id.to_string(),
                },
                category,
                message,
                suggested_fix: None,
                prohibitions: Vec::new(),
                requirements: Vec::new(),
            }
        })
        .collect();

    // Grounding fence (#1661): a subjective verifier cannot force a rework with
    // a blocker it can't ground (no comment + file). Drop ungrounded model
    // blockers — if none survive, this verifier has no actionable basis to
    // rework, so it ships rather than looping the coder on a no-op.
    let dropped = drop_ungrounded_model_blockers(&mut findings);
    if dropped > 0 {
        emit_event(json!({
            "msg": format!(
                "{} dropped {} ungrounded blocker finding(s) (a rework blocker needs a comment + file:line)",
                provider.binary_name(),
                dropped,
            ),
        }));
    }

    let has_blocker = findings
        .iter()
        .any(|f| matches!(f.severity, Severity::Blocker));

    emit_event(json!({
        "msg": format!("{} rework", provider.binary_name()),
        "findings_count": findings.len(),
    }));
    for f in &findings {
        emit_finding(f);
    }

    if has_blocker {
        emit_done(EventVerdict::ReworkNeeded, None);
    } else {
        emit_event(json!({
            "msg": format!(
                "{} shipped — no grounded blocker remained after the comment+file:line fence",
                provider.binary_name(),
            ),
        }));
        emit_done(EventVerdict::Shipped, None);
    }
}
