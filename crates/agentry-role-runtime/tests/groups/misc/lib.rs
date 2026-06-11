//! Public-surface tests migrated from `src/lib.rs`'s prior inline
//! `#[cfg(test)] mod tests` block.
//!
//! Tests that exercised crate-private helpers (`verdict_to_str`,
//! `DONE_EMITTED`, `REFUSAL_COUNT`, `DoneGuard` flag inspection,
//! `column_for_name_at_line`, `difference`, `classify_new_pub_items`,
//! `callers_zero_finding`, `callers_unresolved_finding`, the `PubItem`
//! struct) are dropped here — the migration recipe forbids promoting
//! their visibility, and the behaviour is exercised end-to-end by the
//! synthetic-repo integration tests in `tests/run_fence_test.rs`.

use agentry_role_runtime::bundle::{parse_allowed_tools, pointer_str_or};
use agentry_role_runtime::git_diff::changed_rs_files;
use agentry_role_runtime::parse_util::{
    acceptance_outside_checks_msg, arch_check_failure_segments, head_bytes,
    quality_mech_failure_messages, quality_mech_report_is_green, slice_json_array,
    slice_last_json_array, strip_fences, tail_bytes, tail_lines,
};
use agentry_role_runtime::precommit_gate::{
    drop_empty_blocker_findings, drop_ungrounded_model_blockers, parse_findings, parse_severity,
};
use agentry_role_runtime::prompt::build_reviewer_combined;
use agentry_role_runtime::trace::mech_finding;
use chrono::Utc;
use orchestrator_types::{Event, EventKind, FindingOrigin, ReviewFinding, Severity};
use serde_json::{json, Value};

#[test]
fn pointer_str_or_uses_default_when_missing_or_empty() {
    let v = json!({"a": "value", "b": ""});
    assert_eq!(pointer_str_or(&v, "/missing", "default"), "default");
    assert_eq!(pointer_str_or(&v, "/a", "default"), "value");
    assert_eq!(pointer_str_or(&v, "/b", "default"), "default");
}

#[test]
fn parse_severity_known_blocker() {
    assert_eq!(parse_severity(Some("blocker")), Severity::Blocker);
}

#[test]
fn parse_severity_unknown_defaults_to_warn() {
    assert_eq!(parse_severity(Some("warn")), Severity::Warn);
    assert_eq!(parse_severity(Some("info")), Severity::Warn);
    assert_eq!(parse_severity(None), Severity::Warn);
}

#[test]
fn head_bytes_respects_char_boundary() {
    // Emoji is 4 bytes in UTF-8. Budget 5 should clamp to 4 (after the
    // emoji) or 0 (before), never split it.
    let s = "🚀x"; // 4 bytes + 1 byte = 5 bytes
    let h = head_bytes(s, 4);
    assert!(h.is_empty() || h == "🚀");
}

#[test]
fn tail_lines_returns_last_n() {
    let buf = b"a\nb\nc\nd\ne";
    assert_eq!(tail_lines(buf, 3), "c\nd\ne");
    assert_eq!(tail_lines(buf, 100), "a\nb\nc\nd\ne");
    assert_eq!(tail_lines(b"", 5), "");
}

#[test]
fn tail_bytes_returns_last_n() {
    let buf = b"abcdefgh";
    assert_eq!(tail_bytes(buf, 3), "fgh");
    assert_eq!(tail_bytes(buf, 100), "abcdefgh");
}

#[test]
fn strip_fences_drops_json_and_plain() {
    assert_eq!(strip_fences("```json\n{\"x\":1}\n```\n"), "{\"x\":1}\n");
}

#[test]
fn strip_fences_drops_json_and_plain_fences() {
    let raw = "```json\n[1,2]\n```\n";
    assert_eq!(strip_fences(raw), "[1,2]\n");
}

#[test]
fn strip_fences_drops_blank_lines() {
    let raw = "\n[1,2]\n\nmore\n";
    assert_eq!(strip_fences(raw), "[1,2]\nmore\n");
}

#[test]
fn emit_tool_refused_round_trips_into_event_kind_tool_refused() {
    // Build the same JSON object emit_tool_refused writes and parse it
    // through the typed Event enum — this exercises the wire shape
    // without touching stdout.
    let line = json!({
        "at": Utc::now().to_rfc3339(),
        "type": "tool_refused",
        "tool": "Bash",
        "command": "rm -rf /",
    });
    let s = serde_json::to_string(&line).expect("ser");
    let evt: Event = serde_json::from_str(&s).expect("de");
    match evt.kind {
        EventKind::ToolRefused { tool, command } => {
            assert_eq!(tool, "Bash");
            assert_eq!(command.as_deref(), Some("rm -rf /"));
        }
        other => panic!("expected ToolRefused, got {other:?}"),
    }
}

#[test]
fn emit_tool_refused_with_none_command_round_trips() {
    let line = json!({
        "at": Utc::now().to_rfc3339(),
        "type": "tool_refused",
        "tool": "Read",
        "command": Value::Null,
    });
    let s = serde_json::to_string(&line).expect("ser");
    let evt: Event = serde_json::from_str(&s).expect("de");
    match evt.kind {
        EventKind::ToolRefused { tool, command } => {
            assert_eq!(tool, "Read");
            assert!(command.is_none());
        }
        other => panic!("expected ToolRefused, got {other:?}"),
    }
}

#[test]
fn parse_allowed_tools_reads_string_array() {
    let bundle = json!({
        "permit": {"allowed_tools": ["Read", "Edit", "Bash(cargo fmt:*)"]},
    });
    assert_eq!(
        parse_allowed_tools(&bundle),
        vec![
            "Read".to_string(),
            "Edit".to_string(),
            "Bash(cargo fmt:*)".to_string()
        ]
    );
}

#[test]
fn parse_allowed_tools_returns_empty_when_missing() {
    let bundle = json!({"permit": {}});
    assert!(parse_allowed_tools(&bundle).is_empty());
}

#[test]
fn parse_allowed_tools_returns_empty_for_non_array() {
    let bundle = json!({"permit": {"allowed_tools": "not an array"}});
    assert!(parse_allowed_tools(&bundle).is_empty());
}

#[test]
fn parse_allowed_tools_drops_non_string_entries() {
    let bundle = json!({"permit": {"allowed_tools": ["Read", 42, null, "Edit"]}});
    assert_eq!(
        parse_allowed_tools(&bundle),
        vec!["Read".to_string(), "Edit".to_string()]
    );
}

#[test]
fn mech_finding_uses_blocker_severity() {
    let f = mech_finding("cargo-fmt", "fmt", "boom");
    assert!(matches!(f.severity, Severity::Blocker));
    match &f.origin {
        FindingOrigin::Mechanical { tool, rule } => {
            assert_eq!(tool, "cargo-fmt");
            assert!(rule.is_none());
        }
        _ => panic!("expected mechanical origin"),
    }
    assert_eq!(f.category, "fmt");
    assert_eq!(f.message, "boom");
}

#[test]
fn slice_json_array_picks_outermost() {
    assert_eq!(slice_json_array("prefix[1,2]suffix"), Some("[1,2]"));
    assert_eq!(
        slice_json_array("garbage [\"a\",\"b\"]"),
        Some("[\"a\",\"b\"]")
    );
}

#[test]
fn slice_json_array_returns_none_when_missing() {
    assert_eq!(slice_json_array("no brackets here"), None);
    assert_eq!(slice_json_array("] only closing"), None);
    assert_eq!(slice_json_array("[ only opening"), None);
}

#[test]
fn parse_findings_empty_array_yields_zero() {
    let v = parse_findings("[]", "agt-1");
    assert_eq!(v.len(), 0);
}

#[test]
fn parse_findings_extracts_blocker_with_constraints() {
    let response = r#"
    ```json
    [
      {
        "severity": "blocker",
        "category": "invariant",
        "message": "missing idempotency gate",
        "prohibitions": ["do not introduce a new abstraction"],
        "requirements": ["wrap emission in SETNX"]
      },
      {
        "severity": "warn",
        "category": "naming",
        "message": "function could be renamed"
      }
    ]
    ```
    "#;
    let v = parse_findings(response, "agt-2");
    assert_eq!(v.len(), 2);
    assert!(matches!(v[0].severity, Severity::Blocker));
    assert_eq!(v[0].category, "invariant");
    assert_eq!(v[0].prohibitions.len(), 1);
    assert_eq!(v[0].requirements.len(), 1);
    assert!(matches!(v[1].severity, Severity::Warn));
    assert_eq!(v[1].prohibitions.len(), 0);
    match &v[0].origin {
        FindingOrigin::Model { reviewer_agent_id } => {
            assert_eq!(reviewer_agent_id, "agt-2");
        }
        _ => panic!("expected Model origin"),
    }
}

#[test]
fn parse_findings_salvages_prose_only_reply() {
    let v = parse_findings("I think this looks fine actually.", "agt-3");
    assert_eq!(v.len(), 1);
    assert!(matches!(v[0].severity, Severity::Blocker));
    assert_eq!(v[0].category, "format_deviation");
    assert!(v[0].message.contains("looks fine"));
}

#[test]
fn parse_findings_salvages_when_brackets_dont_form_array() {
    // `]xyz[` has both brackets but slice_json_array returns None
    // because end < start.
    let v = parse_findings("] not actually an array [", "agt-4");
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].category, "format_deviation");
}

#[test]
fn parse_findings_salvages_when_sliced_text_is_not_array() {
    // First-bracket-to-last-bracket happens to slice an object instead
    // of an array — ensure salvage fires rather than panicking.
    let v = parse_findings("prelude [{\"x\":1}] postscript", "agt-5");
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].category, "other"); // {x:1} has no category — defaults
}

#[test]
fn parse_findings_handles_prose_with_brackets_then_empty_array() {
    // Brief 477 reproduction: prose containing literal `[]` brackets BEFORE
    // a clean trailing JSON array. The first-pass slice captures the whole
    // prose (which fails to parse); the line-anchored fallback finds the
    // trailing `[]` and the verdict correctly resolves to zero findings.
    let response = "[ignore]'d. `noeviction` is the correct policy.\nNo concerns triggered.\n[]";
    let v = parse_findings(response, "agt-477");
    assert_eq!(v.len(), 0);
}

#[test]
fn parse_findings_handles_prose_with_brackets_then_real_findings() {
    let response = "Some [ignored] prose mentioning [arrays] in text.\n\
        [{\"severity\":\"blocker\",\"category\":\"foo\",\"message\":\"bar\"}]";
    let v = parse_findings(response, "agt-fb-real");
    assert_eq!(v.len(), 1);
    assert!(matches!(v[0].severity, Severity::Blocker));
    assert_eq!(v[0].category, "foo");
    assert_eq!(v[0].message, "bar");
}

#[test]
fn parse_findings_unchanged_for_clean_array_at_start() {
    // Existing parse_findings_empty_array_yields_zero behavior preserved.
    let v = parse_findings("[]", "agt-clean");
    assert_eq!(v.len(), 0);
}

#[test]
fn parse_findings_unchanged_for_clean_array_with_fences() {
    // strip_fences runs first, so the fenced empty array still parses on
    // the primary path.
    let v = parse_findings("```json\n[]\n```", "agt-fenced");
    assert_eq!(v.len(), 0);
}

#[test]
fn slice_last_json_array_finds_trailing_array() {
    assert_eq!(
        slice_last_json_array("preamble [foo] more text\n[{\"x\":1}]"),
        Some("[{\"x\":1}]")
    );
    assert_eq!(slice_last_json_array("no array here"), None);
    // `[` at byte position 0 satisfies the line-anchored rule.
    assert_eq!(slice_last_json_array("[]"), Some("[]"));
}

#[test]
fn drop_empty_blocker_findings_drops_only_all_empty_blockers() {
    // #311 fence: a Blocker whose message+requirements+prohibitions are
    // all empty is a parse failure (no actionable signal), so the
    // reviewer must drop it; the surviving verdict downgrades to
    // Shipped because no real Blockers remain.
    let response = r#"
    [
      {
        "severity": "blocker",
        "category": "other",
        "message": "",
        "prohibitions": [],
        "requirements": []
      }
    ]
    "#;
    let mut findings = parse_findings(response, "agt-empty");
    assert_eq!(findings.len(), 1);
    assert!(matches!(findings[0].severity, Severity::Blocker));
    let dropped = drop_empty_blocker_findings(&mut findings);
    assert_eq!(dropped, 1, "the all-empty Blocker must be dropped");
    assert_eq!(findings.len(), 0, "no findings should survive");
    // With no surviving Blocker, the runner emits Shipped — pinning the
    // downgrade contract: empty Blocker -> ReworkNeeded -> Shipped.
    let still_has_blocker = findings
        .iter()
        .any(|f| matches!(f.severity, Severity::Blocker));
    assert!(
        !still_has_blocker,
        "Shipped path requires no surviving Blocker"
    );
}

#[test]
fn drop_empty_blocker_findings_keeps_real_blockers_and_warns() {
    // A Blocker with a non-empty message stays. A Warn with all-empty
    // fields stays — the fence only targets empty BLOCKERS, not Warns.
    let response = r#"
    [
      {
        "severity": "blocker",
        "category": "invariant",
        "message": "real defect",
        "prohibitions": [],
        "requirements": []
      },
      {
        "severity": "warn",
        "category": "naming",
        "message": "",
        "prohibitions": [],
        "requirements": []
      },
      {
        "severity": "blocker",
        "category": "other",
        "message": "",
        "prohibitions": [],
        "requirements": []
      }
    ]
    "#;
    let mut findings = parse_findings(response, "agt-mixed");
    assert_eq!(findings.len(), 3);
    let dropped = drop_empty_blocker_findings(&mut findings);
    assert_eq!(dropped, 1, "only the all-empty Blocker should be dropped");
    assert_eq!(findings.len(), 2);
    let still_has_blocker = findings
        .iter()
        .any(|f| matches!(f.severity, Severity::Blocker));
    assert!(still_has_blocker, "real Blocker must survive");
}

#[test]
fn drop_empty_blocker_findings_keeps_blocker_with_only_requirements() {
    // Any one of message / requirements / prohibitions being non-empty
    // is enough to keep the Blocker — only the all-three-empty case is
    // a parse failure.
    let response = r#"
    [
      {
        "severity": "blocker",
        "category": "other",
        "message": "",
        "prohibitions": [],
        "requirements": ["use SETNX"]
      }
    ]
    "#;
    let mut findings = parse_findings(response, "agt-req-only");
    assert_eq!(findings.len(), 1);
    let dropped = drop_empty_blocker_findings(&mut findings);
    assert_eq!(dropped, 0);
    assert_eq!(findings.len(), 1);
}

// --- drop_ungrounded_model_blockers (#1661): a subjective verifier must
//     ground a rework blocker with a comment + file:line, else it is dropped. ---

fn finding(
    severity: Severity,
    origin: FindingOrigin,
    message: &str,
    file: Option<&str>,
) -> ReviewFinding {
    ReviewFinding {
        file: file.map(str::to_string),
        line: None,
        severity,
        origin,
        category: "ac-violation".to_string(),
        message: message.to_string(),
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }
}

fn model() -> FindingOrigin {
    FindingOrigin::Model {
        reviewer_agent_id: "ac-verifier-grok".to_string(),
    }
}

fn mechanical() -> FindingOrigin {
    FindingOrigin::Mechanical {
        tool: "cargo".to_string(),
        rule: None,
    }
}

#[test]
fn ungrounded_model_blocker_is_dropped() {
    // The grok scar: a model blocker with a message but no file is a
    // position-less opinion — the coder can only no-op it. Dropped.
    let mut findings = vec![finding(Severity::Blocker, model(), "AC not met", None)];
    let dropped = drop_ungrounded_model_blockers(&mut findings);
    assert_eq!(dropped, 1);
    assert!(findings.is_empty());

    // Comment-less but located: also dropped (needs BOTH).
    let mut findings = vec![finding(Severity::Blocker, model(), "  ", Some("foo.rs"))];
    assert_eq!(drop_ungrounded_model_blockers(&mut findings), 1);
}

#[test]
fn grounded_model_blocker_survives() {
    // Comment + file → actionable, kept.
    let mut findings = vec![finding(
        Severity::Blocker,
        model(),
        "AC not met: handler unregistered",
        Some("crates/foo/src/lib.rs"),
    )];
    let dropped = drop_ungrounded_model_blockers(&mut findings);
    assert_eq!(dropped, 0);
    assert_eq!(findings.len(), 1);
}

#[test]
fn mechanical_blocker_and_warns_are_exempt() {
    // Cargo (Mechanical) blocker carries its indication in the message and
    // legitimately has file:None — exempt. A Model Warn is not a rework
    // blocker — untouched.
    let mut findings = vec![
        finding(
            Severity::Blocker,
            mechanical(),
            "error[E0599]: no method `foo`",
            None,
        ),
        finding(Severity::Warn, model(), "nit, no location", None),
    ];
    let dropped = drop_ungrounded_model_blockers(&mut findings);
    assert_eq!(
        dropped, 0,
        "mechanical blocker + model warn are both exempt"
    );
    assert_eq!(findings.len(), 2);
}

#[test]
fn changed_rs_files_picks_only_rust() {
    let diff = "diff --git a/src/lib.rs b/src/lib.rs\n\
                --- a/src/lib.rs\n\
                +++ b/src/lib.rs\n\
                @@ -1 +1 @@\n\
                -old\n\
                +new\n\
                diff --git a/notes.md b/notes.md\n\
                --- a/notes.md\n\
                +++ b/notes.md\n\
                @@ -1 +1 @@\n\
                -a\n\
                +b\n";
    let v = changed_rs_files(diff);
    assert_eq!(v, vec!["src/lib.rs"]);
}

// #1530 code-quality fix — quality_mech_failure_messages extracts the SPECIFIC
// failing check from a quality-mech JSON report, so the coder reworks against
// the actual error instead of a byte-tail of the whole JSON
// (docs/rca/brf_work_1530_forge_port_extraction.md).

#[test]
fn quality_mech_failure_messages_surfaces_only_failing_checks() {
    // Mirrors the #1530 report shape: fmt ok, clippy FAILED, test ok.
    let report = json!({
        "changed_crates": ["orchestrator-runtime"],
        "checks": [
            {"name": "fmt", "ok": true, "stderr": "", "stdout": ""},
            {"name": "clippy[orchestrator-runtime]", "ok": false,
             "stderr": "error: used `unwrap()` on an `Option` value\n  --> tests/groups/daemon_intake/forge_port_substitution.rs:99:16",
             "stdout": ""},
            {"name": "test[orchestrator-runtime]", "ok": true, "stderr": "lots of passing output", "stdout": ""}
        ]
    })
    .to_string();
    let msgs = quality_mech_failure_messages(&report, 8000);
    assert_eq!(
        msgs.len(),
        1,
        "only the failing check yields a message: {msgs:?}"
    );
    assert!(
        msgs[0].contains("clippy[orchestrator-runtime]"),
        "names the failing check"
    );
    assert!(
        msgs[0].contains("used `unwrap()`"),
        "carries the actionable clippy error"
    );
    assert!(
        msgs[0].contains("forge_port_substitution.rs:99"),
        "carries the file:line"
    );
    assert!(
        !msgs[0].contains("passing output"),
        "does not bury the error under passing checks"
    );
}

#[test]
fn quality_mech_failure_messages_empty_for_non_report_output() {
    // A custom acceptance command's raw output (no quality-mech JSON) → empty,
    // so the caller falls back to the combined err/out tail.
    assert!(quality_mech_failure_messages("cargo test failed: 3 failures", 8000).is_empty());
    assert!(quality_mech_failure_messages("", 8000).is_empty());
}

#[test]
fn quality_mech_failure_messages_falls_back_to_stdout_when_stderr_empty() {
    let report = json!({
        "checks": [{"name": "custom", "ok": false, "stderr": "", "stdout": "panic at line 7"}]
    })
    .to_string();
    let msgs = quality_mech_failure_messages(&report, 8000);
    assert_eq!(msgs.len(), 1);
    assert!(msgs[0].contains("panic at line 7"));
}

// --- INV-review-mechanical-blocker-actionable guarantee (2): the reviewer-
//     mechanical fallback path correctly routes green-parsing reports vs.
//     marker-less captures. ---

#[test]
fn quality_mech_report_is_green_true_for_all_passing_checks() {
    // INV-review-mechanical-blocker-actionable (2b): a green-parsing report
    // (ok: true) must be detectable so the runner can route to the
    // outside-checks Blocker path rather than the per-check path.
    let report = json!({
        "ok": true,
        "changed_crates": ["foo"],
        "checks": [
            {"name": "fmt", "ok": true, "stderr": "", "stdout": ""},
            {"name": "clippy[foo]", "ok": true, "stderr": "", "stdout": ""},
            {"name": "test[foo]", "ok": true, "stderr": "running 3 tests\ntest result: ok", "stdout": ""}
        ]
    })
    .to_string();
    assert!(
        quality_mech_report_is_green(&report),
        "all-passing report must be identified as green"
    );
}

#[test]
fn quality_mech_report_is_green_false_for_failing_report() {
    let report = json!({
        "ok": false,
        "checks": [
            {"name": "clippy[foo]", "ok": false, "stderr": "error: unused", "stdout": ""}
        ]
    })
    .to_string();
    assert!(!quality_mech_report_is_green(&report));
}

#[test]
fn quality_mech_report_is_green_false_for_non_json() {
    assert!(!quality_mech_report_is_green("not json at all"));
    assert!(!quality_mech_report_is_green(""));
    assert!(!quality_mech_report_is_green("some output without braces"));
}

// INV-review-mechanical-blocker-actionable guarantee (2a): a green-parsing
// report plus non-zero compound acceptance plus non-empty stderr yields a
// Blocker naming the outside-checks failure and carrying the stderr tail.
#[test]
fn green_report_with_stderr_yields_outside_checks_message() {
    let green_report = json!({
        "ok": true,
        "checks": [
            {"name": "fmt", "ok": true, "stderr": "", "stdout": ""},
            {"name": "clippy[foo]", "ok": true, "stderr": "", "stdout": ""}
        ]
    })
    .to_string();

    assert!(quality_mech_report_is_green(&green_report));
    // quality_mech_failure_messages returns empty for a green report.
    assert!(quality_mech_failure_messages(&green_report, 8000).is_empty());

    let stderr_content =
        "arch-check: violation at crates/foo/src/lib.rs:10\npub struct Bar has no spec heading";
    let msg = acceptance_outside_checks_msg(stderr_content, 8000);
    assert!(
        msg.is_some(),
        "non-empty stderr must yield an outside-checks message"
    );
    let msg = msg.expect("non-empty stderr must yield a Some message");
    assert!(
        msg.contains("outside quality-mech checks"),
        "message must name the outside-checks failure: {msg}"
    );
    assert!(
        msg.contains("arch-check: violation"),
        "message must carry the stderr tail: {msg}"
    );
}

// INV-review-mechanical-blocker-actionable guarantee (2b) + INV-InfraBlockerNoBump:
// a green-parsing report plus non-zero compound acceptance and no stderr content
// signals the infra path — acceptance_outside_checks_msg returns None so the
// runner emits infra_blocker + Failed rather than a budget-consuming code-rework
// Blocker.
#[test]
fn green_report_with_empty_stderr_signals_infra_path_not_rework_blocker() {
    let green_report = json!({
        "ok": true,
        "checks": [{"name": "fmt", "ok": true, "stderr": "", "stdout": ""}]
    })
    .to_string();

    assert!(quality_mech_report_is_green(&green_report));
    assert!(quality_mech_failure_messages(&green_report, 8000).is_empty());

    // Blank stderr → None: the runner must NOT emit a code-rework Blocker.
    assert_eq!(
        acceptance_outside_checks_msg("", 8000),
        None,
        "empty stderr must yield None (infra path)"
    );
    assert_eq!(
        acceptance_outside_checks_msg("   \n  \t  ", 8000),
        None,
        "whitespace-only stderr must yield None (infra path)"
    );
}

// --- arch-check diagnostics-first capture (#1820) ---
// INV-review-mechanical-blocker-actionable: a Blocker must carry an identifiable
// failure marker, never a byte-tail of passing output.  arch-check lists ~30 ban
// rules alphabetically; an early-alphabet FAIL rule is trimmed by the last-N-lines
// tail so the coder receives only trailing ok lines and the bare ==> trailer.
// The fix: extract failure-marked segments and prepend them before the tail.

#[test]
fn arch_check_fail_in_early_rule_surfaces_in_blocker_not_trimmed() {
    // Synthetic arch-check stdout: one early-alphabet FAIL rule with violation rows,
    // then 25 passing ok rules (enough to overflow the STDOUT_TAIL_LINES=20 window),
    // then the failure trailer.
    let mut stdout = String::new();
    stdout.push_str("  rule: arch-ban-auto-branch-literal.cypher ... FAIL\n");
    stdout.push_str("violations: 2\n");
    stdout.push_str("match: crate::foo::auto_branch at src/lib.rs:10\n");
    for i in 1..=25u32 {
        stdout.push_str(&format!(
            "  rule: arch-ban-zzz-passing-{i:02}.cypher ... ok\n"
        ));
    }
    stdout.push_str("==> one or more ban rules triggered\n");

    // Simulate the runner's current out_tail (last 20 lines): the FAIL rule is gone.
    let out_tail = tail_lines(stdout.as_bytes(), 20);
    assert!(
        !out_tail.contains("arch-ban-auto-branch-literal.cypher"),
        "sanity: the FAIL rule is trimmed by the 20-line tail — this is the bug we fix"
    );

    // arch_check_failure_segments must extract the FAIL rule and its violations.
    let fail_segs = arch_check_failure_segments(&stdout);
    assert!(
        !fail_segs.is_empty(),
        "failure segments must be non-empty when a FAIL rule is present"
    );
    assert!(
        fail_segs.contains("arch-ban-auto-branch-literal.cypher"),
        "failure segments must name the failing rule: {fail_segs}"
    );
    assert!(
        fail_segs.contains("match: crate::foo::auto_branch"),
        "failure segments must carry at least one violation row: {fail_segs}"
    );
    assert!(
        fail_segs.contains("one or more ban rules triggered"),
        "failure segments must carry the failure trailer: {fail_segs}"
    );
    assert!(
        !fail_segs.contains("arch-ban-zzz-passing"),
        "failure segments must not include passing ok rules: {fail_segs}"
    );

    // The diagnostics-first combined snippet (simulating the runner's fixed path 3)
    // must contain the failing rule name and violation row so the coder can act.
    let out_snippet = format!("{fail_segs}\n{out_tail}");
    let combined = build_reviewer_combined("", &out_snippet, 8000);
    assert!(
        combined.contains("arch-ban-auto-branch-literal.cypher"),
        "Blocker message must name the failing rule: {combined}"
    );
    assert!(
        combined.contains("match: crate::foo::auto_branch"),
        "Blocker message must carry the violation row: {combined}"
    );
}

#[test]
fn arch_check_failure_segments_empty_for_all_passing_preserves_tail_behaviour() {
    // No FAIL markers → arch_check_failure_segments returns empty → runner uses
    // out_tail unchanged (today's tail behaviour preserved for non-failing runs
    // and for non-arch-check acceptance commands).
    let mut stdout = String::new();
    for i in 1..=25u32 {
        stdout.push_str(&format!("  rule: arch-ban-foo-{i:02}.cypher ... ok\n"));
    }
    stdout.push_str("==> arch check passed\n");

    assert!(
        arch_check_failure_segments(&stdout).is_empty(),
        "must return empty when no FAIL markers — caller keeps today's tail behaviour"
    );
}
