//! ra-query pre-pass + preflight-criterion smell family — relocated
//! byte-for-byte from `precommit_gate.rs` (#1949 P2, Regime-A mechanical
//! relocation). Public items keep their canonical `precommit_gate::*` paths
//! via `pub use` shims in `precommit_gate.rs`.

use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::Value;

use orchestrator_types::{FindingOrigin, ReviewFinding, Severity};

use super::{pub_surface_at, PubItem};
use crate::precommit_gate::{complexity_to_findings, run_ra_query, unwraps_to_findings};
use crate::trace::ra_query_present;
use coder_precommit::ra_query::{RaQueryClient, RaQueryOutcome};

// ---------- ra-query pre-pass (Phase 2.2 #87, folded in S1a.7b.3) ----------

/// Outcome of [`ra_query_pre_pass`]. Carries Warn-severity informational
/// findings (`unwraps`/`complexity`/`callers`) on success, or a
/// `skipped_reason` when the pre-pass could not run (binary missing,
/// ra-query call failed). Skip is non-blocking — the runner emits a
/// `ra-query pre-pass skipped` event and continues to LLM-only review.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RaQueryPrePass {
    pub findings: Vec<ReviewFinding>,
    pub skipped_reason: Option<String>,
}

/// Pre-pass parser for `ra-query unwraps --severity high --format json`.
/// Mirrors [`unwraps_to_findings`] but emits Warn-severity findings tagged
/// `category = "unwraps"` so the LLM-prompt summary distinguishes them.
pub fn prepass_unwraps_to_findings(file: &str, json: &Value) -> Vec<ReviewFinding> {
    let mut out = unwraps_to_findings(file, json);
    for f in &mut out {
        f.severity = Severity::Warn;
        f.category = "unwraps".into();
    }
    out
}

/// Pre-pass parser for `ra-query complexity --threshold 15 --format json`.
/// Emits Warn-severity findings tagged `category = "complexity"`.
pub fn prepass_complexity_to_findings(file: &str, json: &Value) -> Vec<ReviewFinding> {
    let mut out = complexity_to_findings(file, json);
    for f in &mut out {
        f.severity = Severity::Warn;
        f.category = "complexity".into();
    }
    out
}

/// Pre-pass per-entry mapper for one canonical caller count. Emits a single
/// zero-callers Warn finding when `count` is `Some(0)` or `None` (unrecognisable
/// shape — the pre-pass treats it as zero callers); returns an empty vec when
/// callers exist. The count is the output of `RaQueryClient::parse_batch_callers`
/// or `callers_count_from_result` (canonical parse, per `ra_query.md ##
/// RaQueryClient`).
pub fn prepass_callers_to_findings(
    file: &str,
    item_name: &str,
    line: u32,
    count: Option<usize>,
) -> Vec<ReviewFinding> {
    if matches!(count, Some(n) if n != 0) {
        return Vec::new();
    }
    vec![ReviewFinding {
        file: Some(file.to_string()),
        line: Some(line),
        severity: Severity::Warn,
        origin: FindingOrigin::Mechanical {
            tool: "ra-query".into(),
            rule: Some("callers_zero".into()),
        },
        category: "callers".into(),
        message: format!("pub item `{item_name}` has zero callers in workspace"),
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }]
}

/// Run the ra-query pre-pass against `workspace`'s diff vs `base_branch`.
/// For each changed `*.rs` file outside `tests/`, calls `ra-query unwraps`,
/// `ra-query complexity`, and (per pub item from `ra-query pub-surface`)
/// `ra-query callers`, folding the results into Warn-severity findings.
///
/// Skip-friendly (Phase 2.2): missing binary or any ra-query failure
/// returns a [`RaQueryPrePass`] with `skipped_reason` populated and an
/// empty `findings` vec — the caller emits `{"msg":"ra-query pre-pass
/// skipped","reason":"<short>"}` and continues with LLM-only review. This
/// is intentionally distinct from the fail-closed [`run_fence`] which
/// blocks on substrate failure: the pre-pass is informational, the fence
/// is gatekeeping.
pub fn ra_query_pre_pass(workspace: &Path, base_branch: &str) -> RaQueryPrePass {
    if !ra_query_present() {
        return RaQueryPrePass {
            findings: Vec::new(),
            skipped_reason: Some("ra-query binary missing".into()),
        };
    }
    let changed = match prepass_changed_rs_files(workspace, base_branch) {
        Ok(v) => v,
        Err(e) => {
            return RaQueryPrePass {
                findings: Vec::new(),
                skipped_reason: Some(format!("git diff failed: {e}")),
            };
        }
    };
    let workspace_s = workspace.to_string_lossy().into_owned();
    let mut findings = Vec::new();
    for f in &changed {
        let abs = workspace.join(f);
        if !abs.is_file() {
            continue;
        }
        match prepass_file_findings(workspace, &workspace_s, f) {
            Ok(more) => findings.extend(more),
            Err(reason) => {
                return RaQueryPrePass {
                    findings: Vec::new(),
                    skipped_reason: Some(reason),
                };
            }
        }
    }
    RaQueryPrePass {
        findings,
        skipped_reason: None,
    }
}

/// Run the three ra-query pre-pass tools (unwraps, complexity, callers) for
/// a single changed `.rs` file. Returns collected Warn findings on success,
/// or a `skipped_reason` string on any ra-query failure so the caller can
/// emit a skip and continue with LLM-only review.
fn prepass_file_findings(
    workspace: &Path,
    workspace_s: &str,
    f: &str,
) -> Result<Vec<ReviewFinding>, String> {
    let abs = workspace.join(f);
    let abs_s = abs.to_string_lossy().into_owned();
    let mut findings = Vec::new();

    let j = run_ra_query(&["unwraps", &abs_s, "--severity", "high", "--format", "json"])
        .map_err(|e| format!("ra-query unwraps failed: {e}"))?;
    findings.extend(prepass_unwraps_to_findings(f, &j));

    let j = run_ra_query(&[
        "complexity",
        &abs_s,
        "--threshold",
        "15",
        "--format",
        "json",
    ])
    .map_err(|e| format!("ra-query complexity failed: {e}"))?;
    findings.extend(prepass_complexity_to_findings(f, &j));

    let items =
        pub_surface_at(workspace, f).map_err(|e| format!("ra-query pub-surface failed: {e}"))?;
    findings.extend(prepass_callers_findings(workspace_s, f, &abs_s, &items)?);

    Ok(findings)
}

/// Run `ra-query callers` for all resolvable pub items in `items` in a SINGLE
/// batched invocation per file. Items with col==0 are excluded from the batch
/// (ra-query cannot resolve them). Resolves the response through the canonical
/// batch-callers parse (per `specs/concepts/ra_query.md ## RaQueryClient`).
/// Returns collected Warn findings.
fn prepass_callers_findings(
    workspace_s: &str,
    f: &str,
    abs_s: &str,
    items: &[PubItem],
) -> Result<Vec<ReviewFinding>, String> {
    let resolvable: Vec<&PubItem> = items.iter().filter(|i| i.col != 0).collect();
    if resolvable.is_empty() {
        return Ok(Vec::new());
    }
    let positions: Vec<String> = resolvable
        .iter()
        .map(|i| format!("{}:{}:{}", abs_s, i.line, i.col))
        .collect();
    let mut args: Vec<&str> = vec!["callers"];
    for pos in &positions {
        args.push(pos.as_str());
    }
    args.extend_from_slice(&["-p", workspace_s, "-f", "json"]);
    let j = run_ra_query(&args).map_err(|e| format!("ra-query callers failed: {e}"))?;
    let counts = match RaQueryClient::parse_batch_callers(&j, resolvable.len()) {
        RaQueryOutcome::Ok(counts) => counts,
        RaQueryOutcome::MalformedJson { detail } => {
            return Err(format!("ra-query callers failed: {detail}"));
        }
        RaQueryOutcome::BinaryMissing | RaQueryOutcome::ProcessFailed { .. } => {
            unreachable!("parse_batch_callers performs no process spawn")
        }
    };
    let mut out = Vec::new();
    for (item, count) in resolvable.iter().zip(counts.iter()) {
        out.extend(prepass_callers_to_findings(
            f,
            &item.name,
            item.line as u32,
            *count,
        ));
    }
    Ok(out)
}

fn prepass_changed_rs_files(workspace: &Path, base_branch: &str) -> Result<Vec<String>, String> {
    let range = format!("origin/{base_branch}...HEAD");
    let out = Command::new("git")
        .arg("diff")
        .arg("--name-only")
        .arg(&range)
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

// ---------- preflight-criterion helpers (cluster G, folded in S1a.7c) ----------

/// Tool name embedded in `FindingOrigin::Mechanical` for every
/// preflight-criterion smell finding. Matches the bash heredoc's
/// `emit_finding warn preflight-criterion criterion-quality "..."` call
/// site verbatim so the daemon-side projector / dashboard attribution
/// does not drift.
pub const PREFLIGHT_TOOL: &str = "preflight-criterion";

/// Category embedded in every preflight-criterion smell finding.
/// Matches the bash heredoc.
pub const PREFLIGHT_CATEGORY: &str = "criterion-quality";

/// Smell 1 — `expected == "0"`, baseline numeric > 100, cmd contains
/// `wc -l`. The criterion looks like a count-zero filter but the
/// baseline is huge: the filter is almost certainly too broad and will
/// surface false positives.
pub fn smell_huge_baseline_zero_expected(
    cmd: &str,
    baseline: &str,
    expected: &str,
) -> Option<ReviewFinding> {
    if expected != "0" {
        return None;
    }
    if !is_ascii_digits(expected) || !is_ascii_digits(baseline) {
        return None;
    }
    let baseline_n: u64 = baseline.parse().ok()?;
    if baseline_n <= 100 {
        return None;
    }
    if !cmd.contains("wc -l") {
        return None;
    }
    Some(preflight_warn_finding(format!(
        "criterion baseline ({baseline}) is far from expected ({expected}) — likely false positives if filter is naive"
    )))
}

/// Smell 2 — cmd contains the literal `grep -v 'mod tests'` filter.
/// Canonical broken pattern from #51: the filter strips lines that
/// literally contain `mod tests` but does not exclude `#[cfg(test)]`
/// scopes, so test code still leaks past the count.
pub fn smell_grep_v_mod_tests(cmd: &str) -> Option<ReviewFinding> {
    if !cmd.contains("grep -v 'mod tests'") {
        return None;
    }
    Some(preflight_warn_finding(
        "grep -v 'mod tests' filters lines containing literal text but not #[cfg(test)] scopes; use a Rust-aware tool like ra-query or cfdb instead".to_string(),
    ))
}

/// Smell 3 — cmd contains `wc -l` AND does NOT contain `#[cfg(test)]`.
/// Counting lines without an explicit test-scope exclusion likely
/// includes test code in the baseline.
pub fn smell_wc_l_without_cfg_test(cmd: &str) -> Option<ReviewFinding> {
    if !cmd.contains("wc -l") {
        return None;
    }
    if cmd.contains("#[cfg(test)]") {
        return None;
    }
    Some(preflight_warn_finding(
        "counting via wc -l without test-scope exclusion may include test code".to_string(),
    ))
}

/// `DoneReason.cause` discriminant emitted by preflight-criterion-runner
/// when one of the blocking smell heuristics (smell-1 or smell-2) fires.
pub const PREFLIGHT_SMELL_CAUSE: &str = "preflight_smell";

/// Returns the first blocking preflight-criterion smell finding for the
/// given criterion, or `None` if neither smell-1 nor smell-2 fires. The
/// runner emits the returned finding (Warn severity, operator-visible
/// trace) and then `done failed` with cause [`PREFLIGHT_SMELL_CAUSE`].
///
/// Order is deliberate and contractual: smell-1 (huge baseline + zero
/// expected) is checked before smell-2 (canonical `grep -v 'mod tests'`)
/// so a criterion that trips both surfaces the more specific
/// false-positive signal first. Smell-3 (`wc -l` without `#[cfg(test)]`)
/// is excluded — it stays advisory and the runner handles it separately
/// after the blocking-smell short-circuit.
pub fn first_blocking_preflight_smell(
    cmd: &str,
    baseline: &str,
    expected: &str,
) -> Option<ReviewFinding> {
    smell_huge_baseline_zero_expected(cmd, baseline, expected)
        .or_else(|| smell_grep_v_mod_tests(cmd))
}

fn preflight_warn_finding(message: String) -> ReviewFinding {
    ReviewFinding {
        file: None,
        line: None,
        severity: Severity::Warn,
        origin: FindingOrigin::Mechanical {
            tool: PREFLIGHT_TOOL.into(),
            rule: None,
        },
        category: PREFLIGHT_CATEGORY.into(),
        message,
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }
}

fn is_ascii_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}
