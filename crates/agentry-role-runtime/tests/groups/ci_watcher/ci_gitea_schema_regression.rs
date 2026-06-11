//! Regression tests pinning the production-observed Gitea commit-status schema.
//!
//! Verified live 2026-06-11 against GET /repos/yg/agentry/commits/{sha}/status:
//! per-entry keys are [context, created_at, creator, description, id, status,
//! target_url, updated_at, url] — entries carry `status`, NOT `state`.
//! `state` appears only on the top-level combined object.
//!
//! Prior to this fix every red CI poll enumerated zero failing contexts because
//! the predicate filtered on `state` (absent from entries), causing the
//! classifier to receive no text and silently default to Code (#1781).

use agentry_role_runtime::ci_watcher_runner::{
    all_failing_contexts, classify_ci_failure, CiFailureKind,
};
use serde_json::json;

/// Build a response using the production-observed Gitea entry schema:
/// per-entry `status` field, no `state` on entries, `description` carries
/// the failure text.
fn gitea_resp(overall: &str, entries: &[(&str, &str, &str)]) -> serde_json::Value {
    json!({
        "state": overall,
        "statuses": entries.iter().map(|(status, context, description)| json!({
            "context": context,
            "description": description,
            "status": status,
        })).collect::<Vec<_>>(),
    })
}

#[test]
fn status_only_entry_enumerates_as_failing_context() {
    // A red response whose entries carry their conclusion ONLY in `status`
    // (no `state` field on entries) must yield non-empty failing contexts.
    let resp = gitea_resp(
        "failure",
        &[
            ("failure", "CI / test", "Has been cancelled"),
            ("success", "CI / fmt", ""),
        ],
    );
    let statuses = resp["statuses"]
        .as_array()
        .expect("statuses must be an array");
    let failing = all_failing_contexts(statuses);
    assert!(
        !failing.is_empty(),
        "a `status`-keyed failing entry must enumerate as a failing context"
    );
    assert_eq!(failing, vec!["CI / test".to_string()]);
}

#[test]
fn status_only_entry_with_infra_description_classifies_infrastructure() {
    // An entry with `status: failure` and a description matching an infra
    // signature must classify Infrastructure, routing to `infra_ci` cause.
    let resp = gitea_resp("failure", &[("failure", "CI / test", "runner cancelled")]);
    assert_eq!(
        classify_ci_failure(&resp),
        CiFailureKind::Infrastructure,
        "a `status`-keyed infra entry must classify Infrastructure"
    );
}

#[test]
fn status_success_entry_is_ignored_in_enumeration() {
    // A passing entry (status=success) must not appear in the failing list.
    let resp = gitea_resp(
        "failure",
        &[
            ("success", "CI / fmt", ""),
            ("failure", "CI / build", "compilation failed"),
        ],
    );
    let statuses = resp["statuses"]
        .as_array()
        .expect("statuses must be an array");
    let failing = all_failing_contexts(statuses);
    assert_eq!(failing, vec!["CI / build".to_string()]);
}

#[test]
fn status_only_code_failure_classifies_code() {
    // A genuine code failure (status=failure, no infra signature) must
    // classify Code, not Infrastructure — conservative default preserved.
    let resp = gitea_resp(
        "failure",
        &[("failure", "CI / test", "test assertion failed")],
    );
    assert_eq!(
        classify_ci_failure(&resp),
        CiFailureKind::Code,
        "a `status`-keyed code failure must classify Code"
    );
}
