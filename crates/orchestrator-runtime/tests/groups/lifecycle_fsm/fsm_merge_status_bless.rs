//! Regression tests for the captain-direct blessing path in
//! `fsm_merge_status`.
//!
//! These tests pin two invariants:
//!
//! 1. **Classification**: a PR head on a non-auto/* branch is classified
//!    as captain-direct (blessable); an auto/<brief_id> head is classified
//!    as NOT blessable and the blessing path emits nothing for it.
//!
//! 2. **Payload shape**: the synthesised status payload for a blessable PR
//!    carries `state = "success"`, `context = BRIEF_FSM_SHIPPED_CONTEXT`,
//!    and a description that names "captain-direct".
//!
//! No live HTTP is exercised here — the pure functions under test have no
//! I/O dependency.

use orchestrator_runtime::fsm_merge_status::{
    captain_direct_status_payload, is_captain_direct_head, is_shipped_pr_merge_candidate,
    BRIEF_FSM_SHIPPED_CONTEXT,
};
use orchestrator_types::lifecycle::{BriefState, RetryBudget};
use orchestrator_types::run_data::RunData;
use orchestrator_types::team::NodeId;

// --- head-branch classification ---

#[test]
fn work_branch_is_classified_as_captain_direct() {
    assert!(is_captain_direct_head("work/some-feature"));
}

#[test]
fn fix_branch_is_classified_as_captain_direct() {
    assert!(is_captain_direct_head("fix/my-bug"));
}

#[test]
fn docs_branch_is_classified_as_captain_direct() {
    assert!(is_captain_direct_head("docs/update-readme"));
}

#[test]
fn auto_brief_branch_is_not_classified_as_captain_direct() {
    assert!(!is_captain_direct_head(
        "auto/brf_work_1829_captain_direct_v1"
    ));
}

#[test]
fn bare_auto_prefix_branch_is_not_classified_as_captain_direct() {
    assert!(!is_captain_direct_head("auto/some_brief_id"));
}

#[test]
fn empty_head_branch_is_not_classified_as_captain_direct() {
    assert!(!is_captain_direct_head(""));
}

// --- status payload shape ---

#[test]
fn captain_direct_payload_state_is_success() {
    let payload = captain_direct_status_payload();
    assert_eq!(payload["state"], "success");
}

#[test]
fn captain_direct_payload_context_matches_brief_fsm_shipped_context() {
    let payload = captain_direct_status_payload();
    assert_eq!(payload["context"], BRIEF_FSM_SHIPPED_CONTEXT);
}

#[test]
fn captain_direct_payload_description_names_captain_direct() {
    let payload = captain_direct_status_payload();
    let description = payload["description"].as_str().unwrap_or_default();
    assert!(
        description.contains("captain-direct"),
        "description must name captain-direct for audit trail; got {description:?}"
    );
}

// --- shipped-PR merge sweep candidate predicate (1943a scenario) ---

#[test]
fn shipped_brief_on_auto_branch_is_sweep_candidate() {
    assert!(is_shipped_pr_merge_candidate(
        "auto/brf_work_1943a_v1",
        &BriefState::Shipped
    ));
}

#[test]
fn walking_brief_on_auto_branch_is_not_sweep_candidate() {
    let walking = BriefState::Walking {
        node_id: NodeId("ci-watcher-agentry".into()),
        evidence: Default::default(),
        run_data: RunData::None,
        retry: RetryBudget { attempt: 1, max: 3 },
        prior_round_findings: vec![],
        waived_findings: vec![],
    };
    assert!(!is_shipped_pr_merge_candidate(
        "auto/brf_work_1943a_v1",
        &walking
    ));
}

#[test]
fn shipped_brief_on_non_auto_branch_is_not_sweep_candidate() {
    assert!(!is_shipped_pr_merge_candidate(
        "work/some-feature",
        &BriefState::Shipped
    ));
    assert!(!is_shipped_pr_merge_candidate(
        "fix/bug",
        &BriefState::Shipped
    ));
    assert!(!is_shipped_pr_merge_candidate("", &BriefState::Shipped));
}
