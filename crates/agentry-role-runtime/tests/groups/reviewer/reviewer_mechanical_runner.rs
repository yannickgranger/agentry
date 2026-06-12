//! Tests for the reviewer-mechanical pure helpers (EPIC #161 Wave 2 final
//! slice). The runner binary itself spawns `sh`, redirects to /tmp, and
//! writes to stdout — all integration-level concerns. These tests cover the
//! pure parsing / truncation layer that lives in the lib crate.
//!
//! Per PR #295 (separate file per arch ban), these live outside `src/` so the
//! inline-cfg-test ban
//! (`.cfdb/queries/arch-ban-inline-cfg-test-in-src.cypher`) has nothing to
//! flag.

use agentry_role_runtime::bundle::pointer_str_or;
use agentry_role_runtime::parse_util::{
    quality_mech_failure_messages, quality_mech_report_is_green, stdout_failure_msg,
};
use agentry_role_runtime::prompt::build_reviewer_combined;
use serde_json::json;

const DEFAULT_BASE_BRANCH: &str = "develop";
const DEFAULT_ACCEPTANCE: &str = "cargo test --workspace";

#[test]
fn default_base_branch() {
    let bundle = json!({"brief": {"payload": {}}});
    let s = pointer_str_or(&bundle, "/brief/payload/base_branch", DEFAULT_BASE_BRANCH);
    assert_eq!(s, "develop");
}

#[test]
fn default_acceptance() {
    let bundle = json!({"brief": {"payload": {}}});
    let s = pointer_str_or(&bundle, "/brief/payload/acceptance", DEFAULT_ACCEPTANCE);
    assert_eq!(s, "cargo test --workspace");
}

#[test]
fn combined_truncation_2000_bytes() {
    let err = "e".repeat(1500);
    let out = "o".repeat(1500);
    let combined = build_reviewer_combined(&err, &out, 2000);
    assert_eq!(combined.len(), 2000);
    assert!(combined.starts_with(&"e".repeat(1500)));
    assert!(combined.contains("\n---stdout---\n"));
}

// --- Regression pins: INV-review-mechanical-blocker-actionable, path 2
//     (green quality-mech report + non-zero exit + blank stderr).
//
// (a) stdout carries arch-check FAIL segments → ReworkNeeded path (Some).
// (b) stdout carries graph-specs violation lines → ReworkNeeded path (Some).
// (c) stdout has no failure segments → infra path (None).
//
// These pin the `stdout_failure_msg` routing decision so that the
// green-report + blank-stderr path never silently regresses to infra_blocker
// when arch-check or graph-specs reject the diff's own pub surface
// (#1880, brf_work_1823a scar). The runner routes to ReworkNeeded iff
// stdout_failure_msg returns Some — these tests verify that contract.

#[test]
fn green_report_blank_stderr_arch_check_stdout_routes_to_rework() {
    // (a) green quality-mech + non-zero + blank stderr + stdout carrying arch-check FAIL.
    let green_report = json!({
        "ok": true,
        "checks": [{"name": "fmt", "ok": true, "stderr": "", "stdout": ""}]
    })
    .to_string();
    assert!(quality_mech_report_is_green(&green_report));
    assert!(quality_mech_failure_messages(&green_report, 8000).is_empty());

    let stdout_with_arch_fail =
        "  rule: arch-ban-unwrap.cypher ... FAIL\nmatch: foo::bar at src/lib.rs:5\n\
         ==> one or more ban rules triggered\n";

    let msg = stdout_failure_msg(stdout_with_arch_fail, 8000);
    assert!(
        msg.is_some(),
        "arch-check FAIL in stdout must route to a rework Blocker, not infra"
    );
    let msg = msg.expect("Some expected");
    assert!(
        msg.contains("arch-ban-unwrap.cypher"),
        "Blocker must carry the failing rule: {msg}"
    );
    assert!(
        msg.contains("one or more ban rules triggered"),
        "Blocker must carry the failure trailer: {msg}"
    );
}

#[test]
fn green_report_blank_stderr_graph_specs_stdout_routes_to_rework() {
    // (b) green quality-mech + non-zero + blank stderr + stdout carrying graph-specs violations.
    let green_report = json!({
        "ok": true,
        "checks": [{"name": "clippy[foo]", "ok": true, "stderr": "", "stdout": ""}]
    })
    .to_string();
    assert!(quality_mech_report_is_green(&green_report));
    assert!(quality_mech_failure_messages(&green_report, 8000).is_empty());

    // Simulate graph-specs 0.6.0 stdout for a diff that adds a pub type
    // without a matching spec heading.
    let stdout_with_graph_violations =
        "missing in specs: orchestrator_types::NewType\n\
         1 violation(s) found.\n";

    let msg = stdout_failure_msg(stdout_with_graph_violations, 8000);
    assert!(
        msg.is_some(),
        "graph-specs violation in stdout must route to a rework Blocker, not infra"
    );
    let msg = msg.expect("Some expected");
    assert!(
        msg.contains("missing in specs: orchestrator_types::NewType"),
        "Blocker must carry the violation line: {msg}"
    );
    assert!(
        msg.contains("1 violation(s) found."),
        "Blocker must carry the summary line: {msg}"
    );
}

#[test]
fn green_report_blank_stderr_no_stdout_segments_routes_to_infra() {
    // (c) green quality-mech + non-zero + blank stderr + stdout with NO failure segments
    //     → infra path (stdout_failure_msg returns None, INV-InfraBlockerNoBump).
    let green_report = json!({
        "ok": true,
        "checks": [{"name": "fmt", "ok": true, "stderr": "", "stdout": ""}]
    })
    .to_string();
    assert!(quality_mech_report_is_green(&green_report));

    // stdout carries only passing output — no FAIL lines, no violation prefixes,
    // no "N violation(s) found." summary.
    let passing_stdout =
        "  rule: arch-ban-unwrap.cypher ... ok\n  rule: arch-ban-todo.cypher ... ok\n\
         ==> arch check passed\n0 violations.\n";

    assert_eq!(
        stdout_failure_msg(passing_stdout, 8000),
        None,
        "stdout with no failure segments must yield None (infra path)"
    );
    // Also verify completely blank stdout stays on infra path.
    assert_eq!(
        stdout_failure_msg("", 8000),
        None,
        "empty stdout must yield None (infra path)"
    );
}
