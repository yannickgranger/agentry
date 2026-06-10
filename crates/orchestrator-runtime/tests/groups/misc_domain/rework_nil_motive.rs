//! Behavior tests for the nil-motive rework guard.
//!
//! `partition_reworks_by_motive` enforces the invariant that a rework round
//! with no findings is never dispatched — the same nil-motive policy the DOL
//! path enforces via `downgrade_empty_rework` (per
//! `orchestration.md ## DispatchOnLanding`). Three scenarios pin the
//! partition's correctness; no Redis, no fixtures.

use orchestrator_runtime::rework_dispatch::partition_reworks_by_motive;
use orchestrator_types::role::RoleName;
use orchestrator_types::{FindingOrigin, ReviewFinding, RoleRef, Severity};

fn role(name: &str) -> RoleRef {
    RoleRef {
        name: RoleName(name.to_string()),
        version: 1,
    }
}

fn finding() -> ReviewFinding {
    ReviewFinding {
        file: None,
        line: None,
        severity: Severity::Blocker,
        origin: FindingOrigin::Model {
            reviewer_agent_id: "test-agent".into(),
        },
        category: "correctness".into(),
        message: "fix this".into(),
        suggested_fix: None,
        prohibitions: vec![],
        requirements: vec![],
    }
}

/// An empty-findings rework request is nil-motive: it must appear in the
/// skipped set and must not appear in the dispatched set. No findings message
/// is written for it, so no coder round is dispatched.
#[test]
fn empty_findings_rework_is_nil_motive() {
    let reworks = vec![(role("reviewer-claude-agentry"), vec![])];
    let (motived, nil_motive) = partition_reworks_by_motive(reworks);
    assert!(
        motived.is_empty(),
        "empty findings must yield no motived rework — no coder round dispatched"
    );
    assert_eq!(nil_motive.len(), 1, "one nil-motive role expected");
    assert_eq!(
        nil_motive[0].name.0, "reviewer-claude-agentry",
        "nil-motive set must name the requesting role"
    );
}

/// A non-empty findings request is motived and must dispatch exactly as before:
/// it appears in the dispatched set and not in the skipped set.
#[test]
fn non_empty_findings_rework_dispatches_as_before() {
    let reworks = vec![(role("reviewer-claude-agentry"), vec![finding()])];
    let (motived, nil_motive) = partition_reworks_by_motive(reworks);
    assert_eq!(
        motived.len(),
        1,
        "non-empty findings must dispatch exactly as before"
    );
    assert_eq!(
        motived[0].0.name.0, "reviewer-claude-agentry",
        "dispatched role identity must be preserved"
    );
    assert_eq!(
        motived[0].1.len(),
        1,
        "findings must be preserved byte-for-byte in the dispatched entry"
    );
    assert!(
        nil_motive.is_empty(),
        "non-empty findings must not appear in the nil-motive set"
    );
}

/// In a mixed batch (one empty, one non-empty), only the non-empty request is
/// dispatched. The empty one is nil-motive and names the requesting role.
#[test]
fn mixed_batch_dispatches_only_non_empty() {
    let reworks = vec![
        (role("reviewer-a"), vec![]),
        (role("reviewer-b"), vec![finding()]),
    ];
    let (motived, nil_motive) = partition_reworks_by_motive(reworks);
    assert_eq!(
        motived.len(),
        1,
        "mixed batch: only the non-empty request is dispatched"
    );
    assert_eq!(
        motived[0].0.name.0, "reviewer-b",
        "dispatched entry must be the non-empty request"
    );
    assert_eq!(
        nil_motive.len(),
        1,
        "mixed batch: one nil-motive role expected"
    );
    assert_eq!(
        nil_motive[0].name.0, "reviewer-a",
        "nil-motive set must name the empty-findings requester"
    );
}
