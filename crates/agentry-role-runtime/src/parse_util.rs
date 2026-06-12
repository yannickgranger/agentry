//! Byte-and-string slicing utilities used by reviewer / coder / auditor for
//! JSON envelope extraction and log-tail trimming. Pure functions, zero IO,
//! zero domain coupling.
//!
//! NOTE: S1b will narrow these to `pub(crate)` once consumer imports are
//! rewritten (per `.audits/agentry-role-runtime/03-rfc.md` ## D1 module map
//! row `src/parse_util.rs` — declared `pub(crate)` target, kept `pub` through
//! S1a to preserve re-export discipline).

/// Last `n` lines of `buf` joined with `\n`. UTF-8 lossy.
pub fn tail_lines(buf: &[u8], n: usize) -> String {
    let s = String::from_utf8_lossy(buf);
    let lines: Vec<&str> = s.lines().collect();
    let start = lines.len().saturating_sub(n);
    lines[start..].join("\n")
}

/// Last `n` bytes of `buf` as a lossy UTF-8 string.
pub fn tail_bytes(buf: &[u8], n: usize) -> String {
    let start = buf.len().saturating_sub(n);
    String::from_utf8_lossy(&buf[start..]).into_owned()
}

/// Head of `s` clamped to `n` bytes, snapped down to the nearest UTF-8
/// char boundary so multi-byte chars don't get split.
pub fn head_bytes(s: &str, n: usize) -> String {
    if s.len() <= n {
        return s.to_string();
    }
    let mut cut = n;
    while !s.is_char_boundary(cut) {
        cut -= 1;
    }
    s[..cut].to_string()
}

/// Strip ` ``` ` and ` ```json ` fence lines (and blank lines) from `raw`,
/// preserving everything else. Used for parsing claude replies that wrap
/// JSON in markdown code fences.
pub fn strip_fences(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for line in raw.lines() {
        let trimmed = line.trim_end_matches('\r');
        if trimmed == "```" || trimmed == "```json" {
            continue;
        }
        if trimmed.is_empty() {
            continue;
        }
        out.push_str(trimmed);
        out.push('\n');
    }
    out
}

/// Slice the substring between the first `[` and last `]` in `text`, or
/// `None` if either is missing or `]` precedes `[`.
pub fn slice_json_array(text: &str) -> Option<&str> {
    let start = text.find('[')?;
    let end = text.rfind(']')?;
    if end < start {
        return None;
    }
    Some(&text[start..=end])
}

/// Find the last LINE-ANCHORED JSON array in text (a `[` that begins a line,
/// plus its matching `]`). Used by parse_findings as a fallback when the
/// first-pass naive slice (`slice_json_array`) captures prose containing
/// literal `[]` brackets before the actual JSON findings.
pub fn slice_last_json_array(text: &str) -> Option<&str> {
    let bytes = text.as_bytes();
    let mut start: Option<usize> = None;
    for i in (0..bytes.len()).rev() {
        if bytes[i] == b'[' && (i == 0 || bytes[i - 1] == b'\n') {
            start = Some(i);
            break;
        }
    }
    let s = start?;
    let mut depth: i32 = 0;
    for (j, &b) in bytes[s..].iter().enumerate() {
        if b == b'[' {
            depth += 1;
        } else if b == b']' {
            depth -= 1;
            if depth == 0 {
                return Some(&text[s..s + j + 1]);
            }
        }
    }
    None
}

/// Slice the substring between the first `{` and last `}` in `text`, or
/// `None` if either is missing or `}` precedes `{`.
pub fn slice_json_object(text: &str) -> Option<&str> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    if end < start {
        return None;
    }
    Some(&text[start..=end])
}

/// Returns `true` when `text` contains a parseable quality-mech JSON report
/// where the top-level `"ok"` field is `true` (all checks passed). Returns
/// `false` for unparseable text, a missing `ok` field, or `ok: false`.
///
/// Used by the reviewer-mechanical fallback path to distinguish a green-passing
/// report — where the failure lies outside the quality-mech checks (e.g. an
/// `arch-check` step in a compound acceptance command) — from an unparseable
/// capture (custom acceptance command or serde failure).
#[must_use]
pub fn quality_mech_report_is_green(text: &str) -> bool {
    let Some(obj) = slice_json_object(text) else {
        return false;
    };
    let Ok(report) = serde_json::from_str::<serde_json::Value>(obj) else {
        return false;
    };
    report
        .get("ok")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
}

/// Build the rework message for an acceptance failure that lies outside the
/// quality-mech checks: the compound acceptance command returned non-zero while
/// the quality-mech report was green, and `stderr_tail` carries the failure
/// output of the non-quality-mech step (e.g. `arch-check` in a compound
/// `quality-mech && arch-check` acceptance).
///
/// Returns `None` when `stderr_tail` is blank — the failure is not in stderr;
/// the caller should then check stdout via `stdout_failure_msg` before declaring
/// the failure unidentifiable (INV-review-mechanical-blocker-actionable).
#[must_use]
pub fn acceptance_outside_checks_msg(stderr_tail: &str, max_bytes: usize) -> Option<String> {
    let content = stderr_tail.trim();
    if content.is_empty() {
        return None;
    }
    Some(format!(
        "acceptance failed outside quality-mech checks (all checks passed; \
         compound acceptance command returned non-zero):\n{}",
        tail_bytes(content.as_bytes(), max_bytes)
    ))
}

/// Extract failure-bearing segments from `arch-check` ban-rule stdout for
/// diagnostics-first snippet construction (INV-review-mechanical-blocker-actionable).
///
/// `arch-check` lists ~30 ban rules alphabetically.  For each rule it prints
/// `  rule: <name>.cypher ... ok` (passing) or
/// `  rule: <name>.cypher ... FAIL` (failing) followed by violation rows,
/// then a `==> one or more ban rules triggered` trailer on overall failure.
/// Inline text-grep fences use `FAIL: <message>` prefix instead.
///
/// Taking the last N stdout lines risks trimming an early-alphabet FAIL rule
/// so the coder receives only trailing `ok` lines and the bare `==>` trailer
/// (per INV-review-mechanical-blocker-actionable — a Blocker must carry an
/// identifiable failure marker, never a byte-tail of passing output).
/// This function extracts every FAIL header line, the violation rows that
/// follow it (up to the next `rule:` boundary or section header), and any
/// failure trailer (`==>` line containing "triggered") — returning them joined
/// so the caller can prepend them before the regular stdout tail, ensuring the
/// FAIL info survives the COMBINED_TRUNCATE_BYTES head-truncation.
///
/// Returns an empty string when no FAIL markers are present — the caller then
/// keeps today's tail behaviour unchanged.
#[must_use]
pub fn arch_check_failure_segments(stdout: &str) -> String {
    let lines: Vec<&str> = stdout.lines().collect();
    let mut segments: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if is_arch_fail_line(line) {
            segments.push(line);
            i += 1;
            while i < lines.len() && !is_arch_rule_boundary(lines[i]) {
                segments.push(lines[i]);
                i += 1;
            }
        } else if is_arch_failure_trailer(line) {
            segments.push(line);
            i += 1;
        } else {
            i += 1;
        }
    }
    segments.join("\n")
}

fn is_arch_fail_line(line: &str) -> bool {
    // "  rule: X.cypher ... FAIL" (cfdb ban-rule loop) or "FAIL: message" (inline fence)
    line.ends_with("FAIL") || line.contains("FAIL:")
}

fn is_arch_rule_boundary(line: &str) -> bool {
    // Terminates violation-row collection: next rule header or any ==> section line
    let t = line.trim_start();
    t.starts_with("rule:") || line.starts_with("==>")
}

fn is_arch_failure_trailer(line: &str) -> bool {
    // "==> one or more ban rules triggered" / "==> one or more arch-dead rules triggered"
    line.starts_with("==>") && line.contains("triggered")
}

/// Extract failure-bearing lines from `graph-specs` stdout for
/// diagnostics-first snippet construction (INV-review-mechanical-blocker-actionable).
///
/// graph-specs prints per-class violation lines with known prefixes, plus a
/// summary line "N violation(s) found." on overall failure.  The passing form
/// "0 violations." uses a different suffix and is never captured.
///
/// Aggregates ALL matching lines (partition-and-aggregate, not short-circuit)
/// and returns them joined.  Returns an empty string when no graph-specs
/// violation markers are present — the caller then keeps today's tail behaviour
/// unchanged.
#[must_use]
pub fn graph_specs_failure_segments(stdout: &str) -> String {
    let mut segments: Vec<&str> = Vec::new();
    for line in stdout.lines() {
        if is_graph_specs_violation_line(line) {
            segments.push(line);
        }
    }
    segments.join("\n")
}

fn is_graph_specs_violation_line(line: &str) -> bool {
    // Per-class violation prefixes (exact, as printed by graph-specs 0.6.0).
    // "missing in specs:" is PLURAL — the binary never prints the singular form.
    // "signature missing in spec:" is SINGULAR — as printed.
    line.starts_with("missing in code: ")
        || line.starts_with("missing in specs: ")
        || line.starts_with("signature drift: ")
        || line.starts_with("signature missing in spec: ")
        || line.starts_with("signature unparseable: ")
        || is_graph_specs_violation_summary(line)
}

fn is_graph_specs_violation_summary(line: &str) -> bool {
    // "N violation(s) found." where N > 0.
    // The passing form "0 violations." uses a different suffix and never matches.
    let Some(count_str) = line.strip_suffix(" violation(s) found.") else {
        return false;
    };
    matches!(count_str.trim().parse::<u64>(), Ok(n) if n > 0)
}

/// Build the rework message for an acceptance failure where the quality-mech
/// report parsed green but the compound acceptance command returned non-zero
/// and stderr is blank — the failure originates from a diagnostics-first stdout
/// reporter (`arch-check` or `graph-specs`).
///
/// Returns `Some(message)` when stdout carries identifiable failure segments
/// from either reporter; `None` when no marker is found in stdout (the caller
/// should then emit an `infra_blocker`, INV-InfraBlockerNoBump).
///
/// Reuses `arch_check_failure_segments` and `graph_specs_failure_segments` as
/// the canonical extractors; both run fully (partition-and-aggregate).
#[must_use]
pub fn stdout_failure_msg(stdout: &str, max_bytes: usize) -> Option<String> {
    let arch_segs = arch_check_failure_segments(stdout);
    let graph_segs = graph_specs_failure_segments(stdout);
    let combined = match (arch_segs.is_empty(), graph_segs.is_empty()) {
        (true, true) => return None,
        (false, true) => arch_segs,
        (true, false) => graph_segs,
        (false, false) => format!("{arch_segs}\n{graph_segs}"),
    };
    Some(format!(
        "acceptance failed outside quality-mech checks (all checks passed; \
         stdout carries diagnostics-first failure markers):\n{}",
        head_bytes(&combined, max_bytes)
    ))
}

/// One actionable rework message per FAILING check in a `quality-mech`
/// acceptance report. quality-mech prints `{"checks":[{"name","ok","stderr",
/// "stdout"}]}`; this returns, for each check with `ok == false`, a message
/// pairing the check name with its captured `stderr` (or `stdout` when stderr
/// is empty), each detail tail-trimmed to `max_detail_bytes`.
///
/// Returns empty when `text` carries no parseable quality-mech report (a custom
/// acceptance command, or unparseable output) — the caller then falls back to
/// the raw combined err/out tail.
///
/// This is the #1530 code-quality fix (`docs/rca/brf_work_1530_forge_port_extraction.md`):
/// the reviewer-mechanical Blocker finding handed back on rework must be the
/// SPECIFIC failing check (e.g. the clippy `error:` + file:line), not a
/// byte-tail of the whole JSON report in which the one actionable error is
/// buried among passing checks and test stdout.
#[must_use]
pub fn quality_mech_failure_messages(text: &str, max_detail_bytes: usize) -> Vec<String> {
    let Some(obj) = slice_json_object(text) else {
        return Vec::new();
    };
    let Ok(report) = serde_json::from_str::<serde_json::Value>(obj) else {
        return Vec::new();
    };
    let Some(checks) = report.get("checks").and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for c in checks {
        if c.get("ok")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true)
        {
            continue;
        }
        let name = c
            .get("name")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("check");
        let stderr = c
            .get("stderr")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .trim();
        let stdout = c
            .get("stdout")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .trim();
        let detail = if stderr.is_empty() { stdout } else { stderr };
        out.push(format!(
            "acceptance check `{name}` FAILED:\n{}",
            tail_bytes(detail.as_bytes(), max_detail_bytes)
        ));
    }
    out
}
