//! Unit tests for [`classify_ci_failure`] — infra vs code CI failure
//! classification. Per `brief_retry_budget.md` INV-InfraBlockerNoBump:
//! infrastructure signatures must NOT consume the rework budget; code
//! failures keep the existing rework path.
//!
//! Classification is conservative: only a positive infrastructure signature
//! diverts off the default [`CiFailureKind::Code`] path, so genuine code
//! failures are never mis-surfaced as infrastructure.

use agentry_role_runtime::ci_watcher_runner::{classify_ci_failure, CiFailureKind};
use serde_json::json;

/// Build a Gitea commit-status response with the given overall state and
/// a list of individual status entries `(conclusion, context, description)`.
///
/// Per-entry field is `"status"` — the field the deployed Gitea actually
/// emits on commit-status entries (verified live 2026-06-11). The top-level
/// combined object keeps `"state"`.
fn make_resp(overall: &str, statuses: &[(&str, &str, &str)]) -> serde_json::Value {
    json!({
        "state": overall,
        "statuses": statuses.iter().map(|(st, ctx, desc)| json!({
            "status": st,
            "context": ctx,
            "description": desc,
        })).collect::<Vec<_>>(),
    })
}

// ---- infrastructure signatures ----

#[test]
fn no_space_left_in_description_is_infra() {
    let resp = make_resp(
        "failure",
        &[("failure", "CI / test", "No space left on device")],
    );
    assert_eq!(classify_ci_failure(&resp), CiFailureKind::Infrastructure);
}

#[test]
fn mold_disk_full_in_description_is_infra() {
    let resp = make_resp("failure", &[("failure", "CI / build", "mold: Disk full")]);
    assert_eq!(classify_ci_failure(&resp), CiFailureKind::Infrastructure);
}

#[test]
fn disk_full_substring_in_description_is_infra() {
    let resp = make_resp("error", &[("error", "CI / build", "disk full: sccache")]);
    assert_eq!(classify_ci_failure(&resp), CiFailureKind::Infrastructure);
}

#[test]
fn could_not_create_temp_dir_is_infra() {
    let resp = make_resp(
        "failure",
        &[("error", "CI / clippy", "could not create a temp dir")],
    );
    assert_eq!(classify_ci_failure(&resp), CiFailureKind::Infrastructure);
}

#[test]
fn runner_offline_in_description_is_infra() {
    let resp = make_resp("failure", &[("failure", "CI / test", "runner offline")]);
    assert_eq!(classify_ci_failure(&resp), CiFailureKind::Infrastructure);
}

#[test]
fn runner_cancelled_in_description_is_infra() {
    let resp = make_resp("failure", &[("failure", "CI / test", "runner cancelled")]);
    assert_eq!(classify_ci_failure(&resp), CiFailureKind::Infrastructure);
}

#[test]
fn runner_canceled_us_spelling_is_infra() {
    let resp = make_resp("failure", &[("failure", "CI / test", "runner canceled")]);
    assert_eq!(classify_ci_failure(&resp), CiFailureKind::Infrastructure);
}

#[test]
fn cancelled_by_system_is_infra() {
    let resp = make_resp(
        "failure",
        &[("failure", "CI / test", "Cancelled by system")],
    );
    assert_eq!(classify_ci_failure(&resp), CiFailureKind::Infrastructure);
}

#[test]
fn system_error_in_description_is_infra() {
    let resp = make_resp(
        "error",
        &[(
            "error",
            "CI / build",
            "system error: runner lost connection",
        )],
    );
    assert_eq!(classify_ci_failure(&resp), CiFailureKind::Infrastructure);
}

#[test]
fn infra_signature_matching_is_case_insensitive() {
    // Signatures are normalised to lowercase before matching.
    let resp = make_resp(
        "failure",
        &[("failure", "CI / test", "NO SPACE LEFT ON DEVICE")],
    );
    assert_eq!(classify_ci_failure(&resp), CiFailureKind::Infrastructure);
}

// ---- code failure cases — must NOT classify as infrastructure ----

#[test]
fn test_suite_failure_is_code() {
    let resp = make_resp("failure", &[("failure", "CI / test", "Test suite failed")]);
    assert_eq!(classify_ci_failure(&resp), CiFailureKind::Code);
}

#[test]
fn clippy_error_is_code() {
    let resp = make_resp(
        "failure",
        &[("failure", "Arch / clippy", "Clippy found errors")],
    );
    assert_eq!(classify_ci_failure(&resp), CiFailureKind::Code);
}

#[test]
fn build_compilation_error_is_code() {
    let resp = make_resp(
        "failure",
        &[("failure", "CI / build", "compilation failed: E0308")],
    );
    assert_eq!(classify_ci_failure(&resp), CiFailureKind::Code);
}

#[test]
fn graph_specs_violation_is_code() {
    let resp = make_resp(
        "failure",
        &[("failure", "Arch / graph-specs", "4 violations found")],
    );
    assert_eq!(classify_ci_failure(&resp), CiFailureKind::Code);
}

#[test]
fn no_statuses_array_defaults_to_code() {
    // Missing `statuses` key: conservative default is Code.
    let resp = json!({"state": "failure"});
    assert_eq!(classify_ci_failure(&resp), CiFailureKind::Code);
}

#[test]
fn empty_statuses_array_defaults_to_code() {
    let resp = json!({"state": "failure", "statuses": []});
    assert_eq!(classify_ci_failure(&resp), CiFailureKind::Code);
}

#[test]
fn unknown_failure_description_defaults_to_code() {
    // Unrecognised signature must NOT be mis-classified as infrastructure.
    let resp = make_resp(
        "failure",
        &[("failure", "CI / test", "Something mysterious failed")],
    );
    assert_eq!(classify_ci_failure(&resp), CiFailureKind::Code);
}

#[test]
fn success_status_entries_are_ignored_in_classification() {
    // A mix: one success entry and one code-failure entry. Only the failing
    // entry participates; the result is Code.
    let resp = make_resp(
        "failure",
        &[
            ("success", "CI / fmt", ""),
            ("failure", "CI / test", "test assertion failed"),
        ],
    );
    assert_eq!(classify_ci_failure(&resp), CiFailureKind::Code);
}

#[test]
fn infra_signature_on_success_entry_does_not_trigger() {
    // An infra-sounding string in a SUCCESS entry must not divert to Infra —
    // only failing entries are scanned.
    let resp = make_resp(
        "failure",
        &[
            (
                "success",
                "CI / test",
                "no space left — but this job passed",
            ),
            ("failure", "CI / clippy", "clippy error"),
        ],
    );
    assert_eq!(classify_ci_failure(&resp), CiFailureKind::Code);
}
