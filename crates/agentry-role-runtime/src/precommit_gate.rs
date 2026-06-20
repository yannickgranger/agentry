//! LOC ceiling: 2100 (enforced by scripts/arch-check.sh; raising requires council-reviewed PR per RFC #1094 ## D8 S1b).
//! Pre-commit callers gate (Phase 2.3 of #87).
//!
//! Rejects newly-introduced `pub` items that have zero in-repo callers (orphan
//! API surface). There is no allowlist escape hatch: a new caller-less `pub`
//! is a Blocker, full stop — wire it into a call path or narrow it to
//! `pub(crate)`. Pure-function helpers live here so the runner can compose the
//! gate against `ra-query` without leaking I/O concerns into the predicate, and
//! so the parser and decision shape are unit-testable without a `ra-query`
//! binary or a real workspace.
//!
//! Cluster E (self-review classification — `UnappliedVerb`, `SelfReviewResult`,
//! `SelfReviewClassification`, and associated helpers) lives in the sibling
//! module `self_review.rs` (#1949 P1 carve) and is re-exported here so its
//! canonical `precommit_gate::*` paths per RFC D1 cluster E are preserved.
//! Likewise the ra-query pre-pass + preflight-criterion smell family lives in
//! `prepass.rs` (#1949 P2 carve, re-exported here), and the crate-private
//! callers-zero fence machinery lives in `callers_fence.rs`.
//!
//! ## DiffOnly filter exclusions
//!
//! Cognitive complexity is a function-scope metric: it measures the total
//! structural complexity of a function body, not any individual statement.
//! A brief that edits two lines inside a function with pre-existing complexity
//! 39 did not *introduce* that complexity. Accordingly, `complexity_to_findings`
//! emits per-function findings and is excluded from the future DiffOnly
//! line-scope filter (S3b). `unwraps_to_findings` emits per-site and IS
//! eligible for the DiffOnly filter once S3b lands.

use std::path::Path;

use serde_json::Value;

use orchestrator_types::{FindingOrigin, ReviewFinding, Severity, RA_QUERY_UNAVAILABLE_RULE};

use crate::bundle::string_array_field;
use crate::callers_fence::run_callers_fence;
use crate::git_diff;
use crate::parse_util::{head_bytes, slice_json_array, slice_last_json_array, strip_fences};
use crate::trace::emit_event;
use crate::{RA_QUERY_TOOL, UNWRAPS_CATEGORY};

// ---------- relocated families (#1949) — canonical paths preserved ----------

pub use crate::prepass::{
    first_blocking_preflight_smell, prepass_callers_to_findings, prepass_complexity_to_findings,
    prepass_unwraps_to_findings, ra_query_pre_pass, smell_grep_v_mod_tests,
    smell_huge_baseline_zero_expected, smell_wc_l_without_cfg_test, RaQueryPrePass,
    PREFLIGHT_CATEGORY, PREFLIGHT_SMELL_CAUSE, PREFLIGHT_TOOL,
};
pub use crate::self_review::{
    classify_self_review_unapplied, collect_blocker_findings, parse_self_review_object,
    rework_conflict_disagreements, rework_conflict_park_decision,
    rework_divergence_identity_disagreements, rework_divergence_identity_park_decision,
    rework_noop_disagreements, rework_noop_park_decision, SelfReviewClassification,
    SelfReviewResult, UnappliedVerb,
};

// ---------- fence policy types (cluster F, folded in S1a.7b.1) ----------

/// Map a textual severity (`"blocker"`/`"warn"`/...) to [`Severity`].
/// Unknown strings (and `None`) default to `Severity::Warn` to match the
/// daemon-side fallback behaviour.
pub fn parse_severity(opt: Option<&str>) -> Severity {
    match opt.unwrap_or("warn") {
        "blocker" => Severity::Blocker,
        _ => Severity::Warn,
    }
}

/// Fence variant — each maps to one ra-query subcommand call and one
/// rule string in the emitted `FindingOrigin::Mechanical { rule }`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FenceKind {
    /// `ra-query complexity`, per-function cognitive complexity > threshold
    Complexity,
    /// `ra-query unwraps`, severity at threshold or above
    Unwraps,
    /// `ra-query callers <file:line:col>` — zero callers on a new pub item
    CallersZero,
}

/// Severity ladder for `ra-query unwraps` output.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum UnwrapSeverity {
    Low,
    Medium,
    High,
    Critical,
}

/// Threshold comparison shape. Three forms cover all current fences.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Threshold {
    /// Numeric count > N (complexity)
    GreaterThan(u32),
    /// Severity at or above N (unwraps)
    SeverityAtLeast(UnwrapSeverity),
    /// Numeric count == N (callers zero check)
    EqualTo(u32),
}

/// File-scope policy column of `FENCE_MATRIX`: which changed `*.rs` files a
/// fence row scans. Policy data only — no behaviour of its own.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FenceScope {
    /// Changed files outside `tests/` (complexity and callers-zero).
    SrcOnly,
    /// Every changed `*.rs` file including `tests/` (unwraps fence, per
    /// INV-reviewer_fence-scope-parity).
    AllChanged,
}

/// The fence policy table. Adding a sixth fence is one row addition.
pub const FENCE_MATRIX: &[(FenceKind, Threshold, Severity, FenceScope)] = &[
    // All metric fences (complexity / unwraps) emit Blocker.
    // Diff-scoping is per-row via FenceScope: only files within the row's
    // scope are passed to ra-query, so pre-existing debt in out-of-scope
    // files is never flagged. (per reviewer_fence.md
    // INV-reviewer_fence-threshold-comparison: "No fence emits a
    // Warn-severity finding (all are Blocker by construction)")
    (
        FenceKind::Complexity,
        Threshold::GreaterThan(15),
        Severity::Blocker,
        FenceScope::SrcOnly,
    ),
    // Unwraps uses AllChanged: the mechanical reviewer compiles with
    // --all-targets (lints tests/), so the fence must match that surface
    // (INV-reviewer_fence-scope-parity).
    (
        FenceKind::Unwraps,
        Threshold::SeverityAtLeast(UnwrapSeverity::Low),
        Severity::Blocker,
        FenceScope::AllChanged,
    ),
    // CallersZero stays Blocker and SrcOnly — it's a new-pub-with-zero-callers
    // split-brain signal, NOT a metric on pre-existing code.
    (
        FenceKind::CallersZero,
        Threshold::EqualTo(0),
        Severity::Blocker,
        FenceScope::SrcOnly,
    ),
];

/// Drop reviewer-emitted Blocker findings whose `message`, `requirements`,
/// AND `prohibitions` are ALL empty — the reviewer's prompt promises a
/// structured Blocker, an empty one is a parse failure, not a real defect
/// (#311). Returns the count of dropped findings so the caller can log
/// and decide whether the surviving verdict still has a real Blocker.
pub fn drop_empty_blocker_findings(findings: &mut Vec<ReviewFinding>) -> usize {
    let before = findings.len();
    findings.retain(|f| {
        !matches!(f.severity, Severity::Blocker)
            || !f.message.is_empty()
            || !f.requirements.is_empty()
            || !f.prohibitions.is_empty()
    });
    before - findings.len()
}

/// Drop `Blocker` findings a *subjective* (`Model`-origin) verifier emitted
/// without grounding. A blocker that forces a rework MUST carry both a comment
/// (non-empty `message`) AND a location (`file`) so the coder has a concrete
/// site to act on. A position-less, comment-less model opinion (the
/// `ac-verifier-grok` scar, #1661: `file: None`, empty requirements) is
/// non-actionable — the coder can only no-op it, and the rework loop burns the
/// budget on it.
///
/// `Mechanical`-origin blockers (cargo / clippy / arch-check) are EXEMPT: their
/// `message` is deterministic tool output that already names the site, and they
/// legitimately carry `file: None` (the cargo error text carries the path). The
/// fence targets only the subjective tier where a verifier can hallucinate a
/// rework it cannot point to. Returns the count dropped.
#[must_use]
pub fn drop_ungrounded_model_blockers(findings: &mut Vec<ReviewFinding>) -> usize {
    let before = findings.len();
    findings.retain(|f| {
        if !matches!(f.severity, Severity::Blocker)
            || !matches!(f.origin, FindingOrigin::Model { .. })
        {
            return true; // warns/info, and all mechanical blockers, untouched
        }
        let has_comment = !f.message.trim().is_empty();
        let has_location = f.file.as_deref().is_some_and(|s| !s.trim().is_empty());
        has_comment && has_location
    });
    before - findings.len()
}

/// Format pre-pass findings as a multi-line summary for the reviewer
/// prompt — one line per finding shaped `severity:category:file:line:message`.
/// Returns the literal string `(none)` for an empty slice so the prompt
/// section has a stable shape regardless of pre-pass outcome.
pub fn format_mechanical_findings_summary(findings: &[ReviewFinding]) -> String {
    if findings.is_empty() {
        return "(none)".into();
    }
    findings
        .iter()
        .map(|f| {
            let sev = match f.severity {
                Severity::Blocker => "blocker",
                Severity::Warn => "warn",
            };
            let line = f.line.map(|l| l.to_string()).unwrap_or_default();
            let file = f.file.as_deref().unwrap_or("");
            format!("{sev}:{}:{file}:{line}:{}", f.category, f.message)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

// ---------- fence runner + finding translators (cluster F, folded in S1a.7b.2) ----------

/// Run `ra-query` with the given args and parse stdout as JSON. Returns
/// `Err` with a short reason on spawn / non-zero exit / unparseable JSON.
///
/// Delegates to `ra_query::RaQueryClient::capture`; args[0] is the subcommand
/// string and the remainder are forwarded as positional arguments.
pub fn run_ra_query(args: &[&str]) -> Result<Value, String> {
    use coder_precommit::ra_query::{RaQueryClient, RaQueryOutcome, RaQuerySubcommand};
    let (sub, rest) = match args {
        [cmd, rest @ ..] => {
            let sub = match *cmd {
                "callers" => RaQuerySubcommand::Callers,
                "unwraps" => RaQuerySubcommand::Unwraps,
                "complexity" => RaQuerySubcommand::Complexity,
                "clones" => RaQuerySubcommand::Clones,
                "pub-surface" => RaQuerySubcommand::PubSurface,
                "crate-health" => RaQuerySubcommand::CrateHealth,
                other => return Err(format!("unknown ra-query subcommand: {other}")),
            };
            (sub, rest)
        }
        [] => return Err("ra-query: empty args".into()),
    };
    match RaQueryClient::capture(sub, rest) {
        RaQueryOutcome::Ok(v) => Ok(v),
        RaQueryOutcome::BinaryMissing => Err("spawn ra-query: binary not found".into()),
        RaQueryOutcome::ProcessFailed { stderr } => {
            Err(format!("ra-query exit: {}", stderr.trim()))
        }
        RaQueryOutcome::MalformedJson { detail } => Err(format!("parse ra-query json: {detail}")),
    }
}

// ---------- run_fence pipeline (brief Y.3) ----------

/// Emit the substrate-broken `ra_query_unavailable` Blocker finding. Used by
/// [`run_fence`] on any ra-query invocation failure (spawn / non-zero exit /
/// parse error) — one finding per call, discarding any partial findings.
fn fence_fail_closed(reason: &str, detail: &str) -> Vec<ReviewFinding> {
    vec![ReviewFinding {
        file: None,
        line: None,
        severity: Severity::Blocker,
        origin: FindingOrigin::Mechanical {
            tool: "ra-query".into(),
            rule: Some(RA_QUERY_UNAVAILABLE_RULE.into()),
        },
        category: "fence".into(),
        message: format!(
            "ra-query unavailable in reviewer container ({reason}): {detail} — substrate must be repaired before briefs can ship"
        ),
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }]
}

/// Run the deterministic mechanical fence pipeline against the diff between
/// `origin/<base_branch>` and `HEAD` in `workspace`. For each fence row in
/// `FENCE_MATRIX`, selects changed `*.rs` files according to the row's
/// `FenceScope` column, invokes the appropriate ra-query subcommand, and
/// folds the JSON output into [`ReviewFinding`]s with
/// [`FindingOrigin::Mechanical`].
///
/// Fail-closed (Y.5): if `ra-query` is unavailable in the reviewer container
/// or any `run_ra_query` invocation fails (spawn error, non-zero exit, parse
/// error), `run_fence` returns exactly ONE Blocker finding with
/// `rule = Some("ra_query_unavailable")` and discards any partial findings.
/// One Blocker is the substrate-broken signal; further findings would be
/// unreliable. Pre-fence worktree cleanup hiccups after a successful fence
/// pass are best-effort and do NOT override collected findings.
pub fn run_fence(workspace: &Path, base_branch: &str) -> Vec<ReviewFinding> {
    let all_changed = match git_diff::changed_rs_files_via_git(workspace, base_branch) {
        Ok(v) => v,
        Err(e) => return fence_fail_closed("git_diff_failed", &e),
    };

    let mut findings = Vec::new();
    for (kind, _, _, scope) in FENCE_MATRIX {
        if *kind == FenceKind::CallersZero {
            continue;
        }
        match metric_fences_for_scope(&all_changed, *kind, *scope, workspace) {
            Ok(more) => findings.extend(more),
            Err((reason, detail)) => return fence_fail_closed(reason, &detail),
        }
    }

    // Callers fence (Y.4): SrcOnly scope — callers-zero checks non-test sources only.
    let src_only: Vec<String> = all_changed
        .iter()
        .filter(|f| !is_tests_path(f))
        .cloned()
        .collect();
    match run_callers_fence(workspace, base_branch, &src_only) {
        Ok(more) => findings.extend(more),
        Err((reason, detail)) => return fence_fail_closed(reason, &detail),
    }

    // specs/concepts promotion fence: a coder may only add a concept heading by
    // promoting it verbatim from a Captain-authored specs/drafts/ entry. Runs
    // here so it fires in both the coder self-gate and the read-only
    // reviewer-claude container (it only reads the diff + draft files).
    findings.extend(crate::specs_promotion_fence::run_specs_promotion_fence(
        workspace,
        base_branch,
    ));

    findings
}

/// True iff `path` is under a `tests/` directory (top-level or nested).
fn is_tests_path(path: &str) -> bool {
    path.starts_with("tests/") || path.contains("/tests/")
}

/// Run one metric fence row (`kind`) over the files selected by `scope`.
/// Returns all findings on success; returns `(reason, detail)` on any
/// ra-query failure so the caller routes through [`fence_fail_closed`].
fn metric_fences_for_scope(
    all_changed: &[String],
    kind: FenceKind,
    scope: FenceScope,
    workspace: &Path,
) -> Result<Vec<ReviewFinding>, (&'static str, String)> {
    let mut out = Vec::new();
    for f in all_changed {
        if scope == FenceScope::SrcOnly && is_tests_path(f) {
            continue;
        }
        let abs = workspace.join(f);
        if !abs.is_file() {
            continue;
        }
        out.extend(run_metric_fence_for_file(kind, f, &abs)?);
    }
    Ok(out)
}

/// Run a single metric fence (`kind`) for one changed `.rs` file and fold the
/// JSON output into findings. Returns `(reason, detail)` on any ra-query
/// failure so the caller can route through [`fence_fail_closed`].
fn run_metric_fence_for_file(
    kind: FenceKind,
    rel: &str,
    abs: &Path,
) -> Result<Vec<ReviewFinding>, (&'static str, String)> {
    let abs_s = abs.to_string_lossy().into_owned();
    match kind {
        FenceKind::Complexity => {
            let json = run_ra_query(&[
                "complexity",
                &abs_s,
                "--threshold",
                "15",
                "--format",
                "json",
            ])
            .map_err(|e| ("complexity_query_failed", e))?;
            Ok(complexity_to_findings(rel, &json))
        }
        FenceKind::Unwraps => {
            let json = run_ra_query(&["unwraps", &abs_s, "--severity", "low", "--format", "json"])
                .map_err(|e| ("unwraps_query_failed", e))?;
            Ok(unwraps_to_findings(rel, &json))
        }
        FenceKind::CallersZero => Ok(Vec::new()),
    }
}

/// Filter [`run_fence`] output to the findings the coder's pre-commit belt
/// must fail on: real code-quality blockers (complexity, unwraps,
/// callers-zero), excluding the `ra_query_unavailable` substrate
/// signal.
///
/// Tool-absence is not a coder defect: the coder image ships `ra-query`, and a
/// missing or broken tool must degrade open (mirroring the callers gate's
/// `opt-in-via-ra-query-presence` invariant) rather than hard-block the coder.
/// The reviewer is the suspenders — it runs the same [`run_fence`] and, with a
/// rust toolchain in its image, enforces every Blocker (the substrate signal
/// included). Returns borrows so the caller can `emit_finding` each without a
/// clone.
pub fn coder_blocking_fence_findings(findings: &[ReviewFinding]) -> Vec<&ReviewFinding> {
    findings
        .iter()
        .filter(|f| matches!(f.severity, Severity::Blocker))
        // The `ra_query_unavailable` substrate signal is not a coder defect:
        // `ReviewFinding::is_substrate_blocker` is the single shared predicate
        // (`orchestrator-types`, #1985) so this emit-side skip and the daemon's
        // compile-round classifier never drift on what counts as substrate.
        .filter(|f| !f.is_substrate_blocker())
        .collect()
}

pub(crate) fn fence_severity(kind: FenceKind) -> Severity {
    FENCE_MATRIX
        .iter()
        .find(|(k, _, _, _)| *k == kind)
        .map(|(_, _, s, _)| *s)
        .unwrap_or(Severity::Blocker)
}

fn mechanical_fence_finding(
    file: &str,
    line: Option<u32>,
    rule: &str,
    kind: FenceKind,
    message: String,
) -> ReviewFinding {
    ReviewFinding {
        file: Some(file.to_string()),
        line,
        severity: fence_severity(kind),
        origin: FindingOrigin::Mechanical {
            tool: "ra-query".into(),
            rule: Some(rule.into()),
        },
        category: "fence".into(),
        message,
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }
}

/// Fold a `ra-query complexity --threshold 15 --format json` response into
/// Mechanical findings. The CLI flag does the threshold filtering, so every
/// function present in the output is over-budget.
pub fn complexity_to_findings(file: &str, json: &Value) -> Vec<ReviewFinding> {
    let mut out = Vec::new();
    let functions = match json.get("functions").and_then(Value::as_array) {
        Some(a) => a,
        None => return out,
    };
    for fn_v in functions {
        let name = fn_v.get("name").and_then(Value::as_str).unwrap_or("");
        let line = fn_v.get("line").and_then(Value::as_u64).map(|n| n as u32);
        let cognitive = fn_v.get("cognitive").and_then(Value::as_u64).unwrap_or(0);
        out.push(mechanical_fence_finding(
            file,
            line,
            "complexity",
            FenceKind::Complexity,
            format!("{name}: cognitive complexity {cognitive} exceeds threshold"),
        ));
    }
    out
}

/// Fold a `ra-query unwraps --severity low --format json` response into
/// Mechanical findings. Emits one finding per `unwrap` call site, each
/// carrying the body line (not the function header line). Functions whose
/// `unwraps` array is absent or empty contribute no findings.
///
/// `expect` sites are NOT findings: the fence's enforcement surface is the
/// mechanical reviewer's `clippy --workspace --all-targets -- -D warnings`,
/// whose only unwrap-class lint is `unwrap_used` — `expect_used` is
/// intentionally absent from the workspace lint policy (`.expect("context")`
/// is idiomatic in tests and in panic-with-context code, Cargo.toml
/// `[workspace.lints.clippy]`). A fence blocking a class clippy never
/// enforces is a false-red with no downstream confirmation
/// (INV-reviewer_fence-scope-parity, class dimension).
pub fn unwraps_to_findings(file: &str, json: &Value) -> Vec<ReviewFinding> {
    let mut out = Vec::new();
    let functions = match json.get("functions").and_then(Value::as_array) {
        Some(a) => a,
        None => return out,
    };
    for fn_v in functions {
        let name = fn_v.get("name").and_then(Value::as_str).unwrap_or("?");
        let sites = match fn_v.get("unwraps").and_then(Value::as_array) {
            Some(a) => a,
            None => continue,
        };
        for u in sites {
            let line = u.get("line").and_then(Value::as_u64).map(|n| n as u32);
            let method = u.get("method").and_then(Value::as_str).unwrap_or("unwrap");
            if method == "expect" {
                continue;
            }
            out.push(mechanical_fence_finding(
                file,
                line,
                "unwraps",
                FenceKind::Unwraps,
                format!("{name}: {method} call"),
            ));
        }
    }
    out
}

/// Parse one `ra-query unwraps <file> --format json` response into a list
/// of `Severity::Warn` findings, one per unwrap site. The `file` arg
/// names the source file ra-query was invoked on; the JSON's top-level
/// `file` field is preferred when present (and falls back to `file`).
///
/// Each finding's message is `<file>:<line>:<fqn>` per the brief, with
/// the unwrap method and severity appended in parens for triage. The
/// origin is `Mechanical { tool: "ra-query", rule: Some("unwraps") }`.
///
/// Returns an empty vec on any of: missing `functions` array, missing
/// `unwraps` array per function, or unparseable line numbers — the
/// caller treats absence of findings as "this file is clean".
pub fn parse_unwraps_findings(file: &str, json: &Value) -> Vec<ReviewFinding> {
    let mut out = Vec::new();
    let functions = match json.get("functions").and_then(Value::as_array) {
        Some(a) => a,
        None => return out,
    };
    let json_file = json.get("file").and_then(Value::as_str).unwrap_or(file);
    for fn_v in functions {
        let fn_name = fn_v
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("?")
            .to_string();
        let unwraps = match fn_v.get("unwraps").and_then(Value::as_array) {
            Some(a) => a,
            None => continue,
        };
        for u in unwraps {
            let line_u64 = u.get("line").and_then(Value::as_u64).unwrap_or(0);
            let line: u32 = line_u64.try_into().unwrap_or(u32::MAX);
            let method = u.get("method").and_then(Value::as_str).unwrap_or("unwrap");
            let severity_str = u.get("severity").and_then(Value::as_str).unwrap_or("low");
            let message =
                format!("{json_file}:{line}:{fn_name} ({method}, severity={severity_str})");
            out.push(ReviewFinding {
                file: Some(json_file.to_owned()),
                line: Some(line),
                severity: Severity::Warn,
                origin: FindingOrigin::Mechanical {
                    tool: RA_QUERY_TOOL.into(),
                    rule: Some(UNWRAPS_CATEGORY.into()),
                },
                category: UNWRAPS_CATEGORY.into(),
                message,
                suggested_fix: None,
                prohibitions: Vec::new(),
                requirements: Vec::new(),
            });
        }
    }
    out
}

/// Parse `ra-query callers <pos> --format json` to a single caller count.
/// Mirrors the existing pub-surface stage's `.callers | length` jq
/// expression — a missing or non-array `callers` field reads as zero so
/// "shape we did not recognise" cannot turn into a Blocker downstream.
pub fn parse_callers_count(json: &Value) -> u64 {
    json.get("callers")
        .and_then(Value::as_array)
        .map(|a| a.len() as u64)
        .unwrap_or(0)
}

// ---------- parse_findings (cluster E neighbour, folded in S1a.7c) ----------

const SALVAGE_BUDGET: usize = 4096;

/// Strip optional code fences, slice between first `[` and last `]`, parse
/// as a JSON array of finding-shape objects. On any failure, salvage the
/// reply as a single `format_deviation` Blocker finding so the rework loop
/// has a concrete handle. Returns the emit-ready findings.
pub fn parse_findings(response: &str, agent_id: &str) -> Vec<ReviewFinding> {
    let cleaned = strip_fences(response);
    let primary = slice_json_array(&cleaned);
    if let Some(s) = primary {
        if let Ok(Value::Array(a)) = serde_json::from_str::<Value>(s) {
            return a
                .into_iter()
                .map(|v| convert_finding(&v, agent_id))
                .collect();
        }
    }
    let fallback = slice_last_json_array(&cleaned);
    if let Some(fb) = fallback {
        if let Ok(Value::Array(a)) = serde_json::from_str::<Value>(fb) {
            emit_event(serde_json::json!({
                "msg": "reviewer parser: salvaged trailing JSON array after first-pass slice failed",
                "primary_bytes": primary.map(|p| p.len()).unwrap_or(0),
                "fallback_bytes": fallback.unwrap_or("").len(),
            }));
            return a
                .into_iter()
                .map(|v| convert_finding(&v, agent_id))
                .collect();
        }
    }
    vec![salvage_format_deviation(&cleaned, agent_id)]
}

fn salvage_format_deviation(raw: &str, agent_id: &str) -> ReviewFinding {
    let head = head_bytes(raw, SALVAGE_BUDGET);
    emit_event(serde_json::json!({
        "msg": "reviewer prose-reply salvaged as format_deviation",
        "bytes": head.len(),
    }));
    // PORT NOTE: bash emitted severity:"error" here (not in the Severity
    // enum). Daemon-side deserialization rejected it, leaving the rework
    // loop without a blocker handle. The Rust port emits Blocker — same
    // intent (rework needed because the review couldn't be parsed) but
    // serializes correctly.
    ReviewFinding {
        file: None,
        line: None,
        severity: Severity::Blocker,
        origin: FindingOrigin::Model {
            reviewer_agent_id: agent_id.to_string(),
        },
        category: "format_deviation".into(),
        message: head,
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }
}

fn convert_finding(v: &Value, agent_id: &str) -> ReviewFinding {
    let severity = parse_severity(v.get("severity").and_then(Value::as_str));
    let category = v
        .get("category")
        .and_then(Value::as_str)
        .unwrap_or("other")
        .to_string();
    let message = v
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let prohibitions = string_array_field(v, "prohibitions");
    let requirements = string_array_field(v, "requirements");
    ReviewFinding {
        file: None,
        line: None,
        severity,
        origin: FindingOrigin::Model {
            reviewer_agent_id: agent_id.to_string(),
        },
        category,
        message,
        suggested_fix: None,
        prohibitions,
        requirements,
    }
}

// ---------- coder-binary helpers (cluster G, folded in S1a.7c) ----------

/// Bash regex `-v[1-9][0-9]*$` — true for `agentry-self-host-v1`,
/// `agentry-self-host-v12`, etc. False for v0 (the v0 topology runs the
/// local commit/push exitpoint path).
pub fn is_v1_plus_topology(name: &str) -> bool {
    let bytes = name.as_bytes();
    if bytes.len() < 3 {
        return false;
    }
    let mut digit_start = bytes.len();
    while digit_start > 0 && bytes[digit_start - 1].is_ascii_digit() {
        digit_start -= 1;
    }
    if digit_start == bytes.len() {
        return false;
    }
    if digit_start < 2 || bytes[digit_start - 1] != b'v' || bytes[digit_start - 2] != b'-' {
        return false;
    }
    let digits = &bytes[digit_start..];
    let first = digits[0];
    (b'1'..=b'9').contains(&first) && digits[1..].iter().all(|b| b.is_ascii_digit())
}

/// Bash: `grep -qE '^(### [0-9]+\. |CREATE |UPDATE |REPLACE |DELETE |MOVE )'`.
/// True when the issue body contains explicit verb syntax somewhere on a
/// line — bare `CREATE foo`, `### 12. UPDATE foo`, etc.
pub fn body_has_verb_syntax(body: &str) -> bool {
    body.lines().any(line_starts_with_verb)
}

fn line_starts_with_verb(line: &str) -> bool {
    line_starts_with_bare_verb(line) || line_starts_with_numbered_heading(line)
}

/// True when `line` starts with one of the five bare verb tokens.
fn line_starts_with_bare_verb(line: &str) -> bool {
    line.starts_with("CREATE ")
        || line.starts_with("UPDATE ")
        || line.starts_with("REPLACE ")
        || line.starts_with("DELETE ")
        || line.starts_with("MOVE ")
}

/// True when `line` matches `### <N>. ` where `<N>` is one or more ASCII digits.
fn line_starts_with_numbered_heading(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("### ") else {
        return false;
    };
    let Some(dot_pos) = rest.find(". ") else {
        return false;
    };
    dot_pos > 0 && rest[..dot_pos].bytes().all(|b| b.is_ascii_digit())
}

// ---------- god_fn_rule (cluster G, folded in S1a.7c) ----------

pub const MAX_LOC: u32 = 100;
pub const MAX_CYCLOMATIC: u32 = 15;
pub const MAX_PARAMS: u32 = 5;

/// STUB — real impl in Slice B #954
pub fn check_god_fn(_workspace_root: &Path) -> Vec<ReviewFinding> {
    Vec::new()
}
