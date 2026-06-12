//! reviewer-mechanical-runner — full role lifecycle for reviewer-mechanical-agentry.
//!
//! EPIC #161 Wave 2 final slice. Ports `REVIEWER_MECHANICAL_AGENTRY_SCRIPT`
//! (the mechanical reviewer bash heredoc) to a Rust runner binary. Reads the
//! coder's workspace read-only, re-runs the brief's `acceptance` command in
//! an isolated build dir (`CARGO_TARGET_DIR=/tmp/review-target`), emits
//! `shipped` on success and `rework_needed` on any non-zero exit (with the
//! tail of stderr/stdout bundled into a single Blocker finding).
//!
//! ## Phases (verbatim port of bash semantics)
//!
//! 1. Read startup bundle on stdin.
//! 2. Extract `base_branch` (default `develop`) and `acceptance` (default
//!    `cargo test --workspace`) from `brief.payload`.
//! 3. Verify `/workspace/.git` exists (file or directory — `git worktree`
//!    surfaces `.git` as a regular file). Missing → emit error event +
//!    `done failed`.
//! 4. `cd /workspace`, emit `reviewer starting`.
//! 5. Run `git diff --stat <base_branch>...HEAD`, capture last line of
//!    stdout, emit `{msg:"diff",summary:<last>}`. Failure here is non-fatal.
//! 6. Recon-citation gate (slice 1503). If `/recon/decision.json` exists, read
//!    and parse it as a [`orchestrator_types::ReconDecision`] and verify every
//!    citation's span resolves to real source under `/workspace`. Any
//!    unresolved citation (or an unreadable / unparseable decision) emits one
//!    Blocker per failure + `done rework_needed` and returns BEFORE acceptance
//!    — a coder who can't cite real spans hasn't done recon. Absent decision
//!    (every non-recon brief, the common case today) → skip silently;
//!    acceptance is byte-identical to before this slice.
//! 7. `export CARGO_TARGET_DIR=/tmp/review-target`, mkdir -p that path.
//! 8. Emit `running acceptance (isolated)` with the cmd.
//! 9. Run `sh -c "$acceptance"`, redirecting stdout to /tmp/rev.out and
//!    stderr to /tmp/rev.err (matches bash's `>/tmp/rev.out 2>/tmp/rev.err`).
//! 10. Exit 0 → `acceptance passed` event + `done shipped`.
//!     Exit non-zero → tail -50 stderr, tail -20 stdout, emit error event,
//!     build `combined = "{err_tail}\n---stdout---\n{out_tail}"` truncated to
//!     the first 2000 BYTES, emit one Blocker finding (cargo / acceptance),
//!     `done rework_needed`.
//!
//! `DoneGuard` covers any unwound path (panic, abrupt return) so the daemon
//! always sees a terminal `done` event (EPIC #161 B0 invariant).

use std::path::Path;
use std::process::{Command, Stdio};

use agentry_role_runtime::bundle::{pointer_str_or, read_bundle_value};
use agentry_role_runtime::parse_util::{
    acceptance_outside_checks_msg, arch_check_failure_segments, graph_specs_failure_segments,
    quality_mech_failure_messages, quality_mech_report_is_green, stdout_failure_msg, tail_lines,
};
use agentry_role_runtime::prompt::build_reviewer_combined;
use agentry_role_runtime::recon_verify::{
    verify_recon_citations, verify_rework_citations, CitationFailure,
};
use agentry_role_runtime::trace::{
    emit_done, emit_event, emit_finding, emit_infra_blocker, mech_finding, DoneGuard,
};
use orchestrator_types::{
    DoneReason, EventVerdict, ReconDecision, ReworkDecision, CAUSE_INFRA_ACCEPTANCE,
};
use serde_json::json;

const WORKSPACE_DIR: &str = "/workspace";
const REVIEW_TARGET_DIR: &str = "/tmp/review-target";
const REV_STDOUT: &str = "/tmp/rev.out";
const REV_STDERR: &str = "/tmp/rev.err";
const STDERR_TAIL_LINES: usize = 50;
const STDOUT_TAIL_LINES: usize = 20;
// The combined err/out snippet handed to the coder as rework feedback. 2000
// was too tight: a failed `quality-mech` emits a JSON report whose metadata +
// the first failing check's captured log consumed the whole budget before the
// actual `error:` lines, so the coder received only build-progress noise and
// could not converge on mechanical failures. quality-mech now strips cargo
// progress lines (quality_fast::strip_cargo_progress); 8000 gives the
// surviving diagnostics room even across several failing checks.
const COMBINED_TRUNCATE_BYTES: usize = 8000;
const DEFAULT_BASE_BRANCH: &str = "develop";
const DEFAULT_ACCEPTANCE: &str = "cargo test --workspace";

/// Per-brief recon scratch read where the recon pass wrote its
/// [`ReconDecision`] (slice 1501 mounts the scratch dir at `/recon`). Absent
/// for every non-recon brief — the common case today — in which case the
/// citation check is skipped and the runner proceeds straight to acceptance.
const RECON_DECISION_PATH: &str = "/recon/decision.json";
/// Path where the recon pass of a REWORK attempt wrote its [`ReworkDecision`].
/// Absent on first attempts and when no rework decision was produced —
/// checked but silently skipped when absent.
const RECON_REWORK_DECISION_PATH: &str = "/recon/rework_decision.json";
/// Tool label embedded in every recon-citation Blocker finding.
const RECON_GATE_TOOL: &str = "recon-gate";
/// Category label for every recon-citation Blocker finding.
const RECON_GATE_RULE: &str = "citation-unresolved";

fn main() {
    if agentry_role_runtime::build_provenance::handle_version_flag() {
        std::process::exit(0);
    }
    let _guard = DoneGuard::new();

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

    let base_branch = pointer_str_or(&bundle, "/brief/payload/base_branch", DEFAULT_BASE_BRANCH);
    let acceptance = pointer_str_or(&bundle, "/brief/payload/acceptance", DEFAULT_ACCEPTANCE);

    let git_path = Path::new("/workspace/.git");
    if !git_path.exists() {
        emit_event(json!({
            "error": "workspace missing — coder did not produce it",
        }));
        emit_done(EventVerdict::Failed, None);
        return;
    }

    if std::env::set_current_dir(WORKSPACE_DIR).is_err() {
        emit_event(json!({"error": "cd /workspace failed"}));
        emit_done(EventVerdict::Failed, None);
        return;
    }

    emit_event(json!({"msg": "reviewer starting"}));

    let diff_summary = run_diff_summary(&base_branch);
    emit_event(json!({"msg": "diff", "summary": diff_summary}));

    // Recon-citation gate. If the recon pass left a decision at /recon, every
    // citation's span must resolve to real source in /workspace before we burn
    // a compile on acceptance — a coder who can't cite real spans hasn't done
    // recon, so we fail fast. Absent decision (every non-recon brief) → skip
    // silently and fall through to acceptance, byte-identical to before 1503.
    if Path::new(RECON_DECISION_PATH).exists() {
        if recon_citation_gate_failed() {
            return;
        }
        emit_event(json!({"msg": "recon citations resolved"}));
    }

    if std::fs::create_dir_all(REVIEW_TARGET_DIR).is_err() {
        emit_event(json!({
            "error": "mkdir -p /tmp/review-target failed",
        }));
        emit_done(EventVerdict::Failed, None);
        return;
    }
    std::env::set_var("CARGO_TARGET_DIR", REVIEW_TARGET_DIR);

    emit_event(json!({
        "msg": "running acceptance (isolated)",
        "cmd": acceptance,
    }));

    let exit_code = run_acceptance(&acceptance);

    if exit_code == 0 {
        emit_event(json!({"msg": "acceptance passed"}));
        emit_done(EventVerdict::Shipped, None);
        return;
    }

    let err_tail = read_tail_lines(REV_STDERR, STDERR_TAIL_LINES);
    let out_tail = read_tail_lines(REV_STDOUT, STDOUT_TAIL_LINES);

    emit_event(json!({
        "error": "acceptance failed",
        "stderr": err_tail,
        "stdout": out_tail,
    }));

    let full_stdout = std::fs::read_to_string(REV_STDOUT).unwrap_or_default();
    handle_acceptance_failure(&full_stdout, &err_tail, &out_tail, exit_code);
}

/// Route an acceptance failure to the right coder signal per
/// INV-review-mechanical-blocker-actionable.
///
/// Three paths:
/// 1. quality-mech report has failing checks → one Blocker per failing check
///    (the #1530 fix: coder reworks against the specific error, not a byte-tail
///    of passing output).
/// 2. quality-mech report parsed green but acceptance exit non-zero → the
///    failure lies outside the parsed checks (e.g. arch-check or graph-specs
///    in a compound acceptance); emit a Blocker naming that explicitly, carrying
///    the stderr tail when non-blank, or the stdout failure segments when stderr
///    is blank (arch-check/graph-specs are diagnostics-first stdout reporters);
///    when no failure marker is identifiable in ANY captured channel → infra_blocker.
/// 3. Report could not be parsed (custom acceptance command) → combined err/out
///    tail when there is actionable content; blank capture → infra_blocker.
///
/// The infra_blocker path (paths 2 and 3, marker-less variant) emits
/// `EventVerdict::Failed` so no code-rework finding reaches the coder and the
/// retry budget is not consumed by an unactionable rework round
/// (INV-InfraBlockerNoBump).
fn handle_acceptance_failure(full_stdout: &str, err_tail: &str, out_tail: &str, exit_code: i32) {
    let per_check = quality_mech_failure_messages(full_stdout, COMBINED_TRUNCATE_BYTES);
    if !per_check.is_empty() {
        for msg in &per_check {
            emit_finding(&mech_finding("cargo", "acceptance", msg));
        }
        emit_done(EventVerdict::ReworkNeeded, None);
        return;
    }

    if quality_mech_report_is_green(full_stdout) {
        // quality-mech checks all passed; the compound acceptance command still
        // returned non-zero. The failure lies outside the parsed checks.
        match acceptance_outside_checks_msg(err_tail, COMBINED_TRUNCATE_BYTES) {
            Some(msg) => {
                emit_finding(&mech_finding("cargo", "acceptance", &msg));
                emit_done(EventVerdict::ReworkNeeded, None);
            }
            None => {
                // Stderr blank: arch-check and graph-specs are diagnostics-first stdout
                // reporters — search stdout for failure segments before declaring
                // the failure marker-less (INV-review-mechanical-blocker-actionable).
                match stdout_failure_msg(full_stdout, COMBINED_TRUNCATE_BYTES) {
                    Some(msg) => {
                        emit_finding(&mech_finding("cargo", "acceptance", &msg));
                        emit_done(EventVerdict::ReworkNeeded, None);
                    }
                    None => {
                        // No failure marker in any channel. INV-InfraBlockerNoBump.
                        emit_infra_blocker(
                            "acceptance exit non-zero but quality-mech checks all passed and \
                             no failure marker identifiable in any captured channel \
                             — not actionable by a coder rework",
                        );
                        emit_done(
                            EventVerdict::Failed,
                            Some(DoneReason {
                                cause: CAUSE_INFRA_ACCEPTANCE.into(),
                                exit_code: Some(exit_code),
                                disagreements: Vec::new(),
                            }),
                        );
                    }
                }
            }
        }
        return;
    }

    // Report did not parse (custom acceptance command or serde failure). Use the
    // combined err/out tail when there is actionable content; otherwise emit an
    // infra-blocker — a blank capture is not actionable by a coder rework.
    let has_content = !err_tail.trim().is_empty() || !out_tail.trim().is_empty();
    if has_content {
        // Diagnostics-first stdout: arch-check and graph-specs print their failure
        // lines at fixed positions in output that a last-N-lines tail can trim.
        // Extract failure-marked segments from both reporters and prepend them so
        // they survive COMBINED_TRUNCATE_BYTES head-truncation; passing bulk is what
        // the truncation trims, never the failure lines
        // (INV-review-mechanical-blocker-actionable).
        let arch_segs = arch_check_failure_segments(full_stdout);
        let graph_segs = graph_specs_failure_segments(full_stdout);
        let all_fail_segs = match (arch_segs.is_empty(), graph_segs.is_empty()) {
            (true, true) => String::new(),
            (false, true) => arch_segs,
            (true, false) => graph_segs,
            (false, false) => format!("{arch_segs}\n{graph_segs}"),
        };
        let out_snippet = if all_fail_segs.is_empty() {
            out_tail.to_string()
        } else {
            format!("{all_fail_segs}\n{out_tail}")
        };
        let combined = build_reviewer_combined(err_tail, &out_snippet, COMBINED_TRUNCATE_BYTES);
        emit_finding(&mech_finding("cargo", "acceptance", &combined));
        emit_done(EventVerdict::ReworkNeeded, None);
    } else {
        emit_infra_blocker(
            "acceptance exit non-zero but no failure marker identifiable in captured output \
             — not actionable by a coder rework",
        );
        emit_done(
            EventVerdict::Failed,
            Some(DoneReason {
                cause: CAUSE_INFRA_ACCEPTANCE.into(),
                exit_code: Some(exit_code),
                disagreements: Vec::new(),
            }),
        );
    }
}

/// Read + parse `/recon/decision.json` and verify every citation resolves
/// against `/workspace`. Returns `true` iff the gate FAILED (the caller must
/// then `return` from `main` — a terminal `done rework_needed` has already
/// been emitted). Returns `false` iff every citation resolved (the caller
/// proceeds to acceptance).
///
/// Failure paths, each terminal with one `emit_done(ReworkNeeded)`:
/// - decision unreadable / unparseable → one Blocker, then ReworkNeeded.
/// - one or more unresolved citations → one Blocker PER failure (a single
///   for-loop, aggregate — never short-circuit), then ReworkNeeded.
///
/// The decision is read with `RECON_DECISION_PATH` (absolute), the spans are
/// checked against `WORKSPACE_DIR` (absolute), so the prior `cd /workspace`
/// does not affect resolution.
fn recon_citation_gate_failed() -> bool {
    let raw = match std::fs::read_to_string(RECON_DECISION_PATH) {
        Ok(s) => s,
        Err(e) => {
            emit_event(json!({
                "error": "recon decision unreadable",
                "detail": e.to_string(),
            }));
            emit_finding(&mech_finding(
                RECON_GATE_TOOL,
                RECON_GATE_RULE,
                &format!("recon decision at {RECON_DECISION_PATH} could not be read: {e}"),
            ));
            emit_done(EventVerdict::ReworkNeeded, None);
            return true;
        }
    };

    let decision: ReconDecision = match serde_json::from_str(&raw) {
        Ok(d) => d,
        Err(e) => {
            emit_event(json!({
                "error": "recon decision unparseable",
                "detail": e.to_string(),
            }));
            emit_finding(&mech_finding(
                RECON_GATE_TOOL,
                RECON_GATE_RULE,
                &format!(
                    "recon decision at {RECON_DECISION_PATH} did not parse as ReconDecision: {e}"
                ),
            ));
            emit_done(EventVerdict::ReworkNeeded, None);
            return true;
        }
    };

    let mut failures = verify_recon_citations(&decision, Path::new(WORKSPACE_DIR));
    // Also verify ReworkDecision root-cause citations in the same pass
    // (partition-and-aggregate: every unresolved citation reported together).
    failures.extend(rework_citation_failures(Path::new(WORKSPACE_DIR)));
    if failures.is_empty() {
        return false;
    }

    emit_event(json!({
        "error": "recon citations unresolved",
        "count": failures.len(),
    }));
    for failure in &failures {
        let message = format!("{} — {} ({})", failure.claim, failure.reason, failure.file);
        emit_finding(&mech_finding(RECON_GATE_TOOL, RECON_GATE_RULE, &message));
    }
    emit_done(EventVerdict::ReworkNeeded, None);
    true
}

/// Collect citation failures from the `ReworkDecision` at
/// [`RECON_REWORK_DECISION_PATH`], if present. Returns an empty Vec when the
/// file is absent (first attempt, or no rework decision produced) — the
/// first-attempt path is byte-identical to before this slice. Unreadable or
/// unparseable files produce a single `CitationFailure` carrying the error so
/// the coder gets an actionable Blocker rather than a silent skip.
fn rework_citation_failures(workspace_root: &Path) -> Vec<CitationFailure> {
    if !Path::new(RECON_REWORK_DECISION_PATH).exists() {
        return Vec::new();
    }
    let raw = match std::fs::read_to_string(RECON_REWORK_DECISION_PATH) {
        Ok(s) => s,
        Err(e) => {
            return vec![CitationFailure {
                claim: format!("rework decision at {RECON_REWORK_DECISION_PATH} could not be read"),
                file: RECON_REWORK_DECISION_PATH.to_string(),
                reason: e.to_string(),
            }];
        }
    };
    let decision: ReworkDecision = match serde_json::from_str(&raw) {
        Ok(d) => d,
        Err(e) => {
            return vec![CitationFailure {
                claim: format!(
                    "rework decision at {RECON_REWORK_DECISION_PATH} did not parse as ReworkDecision"
                ),
                file: RECON_REWORK_DECISION_PATH.to_string(),
                reason: e.to_string(),
            }];
        }
    };
    verify_rework_citations(&decision, workspace_root)
}

/// Run `git diff --stat <base_branch>...HEAD` and return the last non-empty
/// line of stdout. Empty string on any failure (matches bash `2>&1 | tail -1
/// || true`).
fn run_diff_summary(base_branch: &str) -> String {
    let range = format!("origin/{base_branch}...HEAD");
    let result = Command::new("git")
        .args(["diff", "--stat", &range])
        .current_dir(WORKSPACE_DIR)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output();
    let output = match result {
        Ok(o) => o,
        Err(_) => return String::new(),
    };
    let mut combined = output.stdout;
    combined.extend_from_slice(&output.stderr);
    let s = String::from_utf8_lossy(&combined);
    s.lines().rfind(|l| !l.is_empty()).unwrap_or("").to_string()
}

/// Run `sh -c "$acceptance"` with stdout redirected to `/tmp/rev.out` and
/// stderr redirected to `/tmp/rev.err` (matches bash redirection exactly).
/// Returns the child's exit code; spawn failure → 127, signal-killed → 1.
fn run_acceptance(acceptance: &str) -> i32 {
    let stdout_file = match std::fs::File::create(REV_STDOUT) {
        Ok(f) => f,
        Err(e) => {
            emit_event(json!({
                "error": "failed to open /tmp/rev.out",
                "detail": e.to_string(),
            }));
            return 1;
        }
    };
    let stderr_file = match std::fs::File::create(REV_STDERR) {
        Ok(f) => f,
        Err(e) => {
            emit_event(json!({
                "error": "failed to open /tmp/rev.err",
                "detail": e.to_string(),
            }));
            return 1;
        }
    };

    let result = Command::new("sh")
        .args(["-c", acceptance])
        .current_dir(WORKSPACE_DIR)
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::from(stderr_file))
        .status();
    match result {
        Ok(s) => s.code().unwrap_or(1),
        Err(_) => 127,
    }
}

fn read_tail_lines(path: &str, n: usize) -> String {
    let bytes = std::fs::read(path).unwrap_or_default();
    tail_lines(&bytes, n)
}
