//! Regression tests for the intake accept-path `target_repo` extraction
//! retired by #1856.
//!
//! `validate_intake_full`'s post-Accept gate-6 block previously panicked on
//! `brief.target_repo()` returning `None` via `.expect()`. The fix emits a
//! structured `IntakeError::MissingTargetRepo` rejection instead.
//!
//! `validate_intake_full` is `pub(crate)` and cannot be driven directly from
//! this peer crate. These tests cover the same structured-rejection path
//! through the public `validate_brief_contract_for_target` helper, which uses
//! the identical `brief.target_repo().ok_or(IntakeError::MissingTargetRepo)`
//! pattern:
//!
//! - A brief without `payload.target_repo` → `Err(IntakeError::MissingTargetRepo)`
//!   (non-panicking structured failure signal).
//! - A brief with a valid `payload.target_repo` → `Ok(...)` (success path
//!   is unaffected by the fix).
//!
//! Pure unit tests — no Redis, no `#[ignore]`.

use orchestrator_runtime::intake_validation::{validate_brief_contract_for_target, IntakeError};
use orchestrator_runtime::materialization::Materialization;
use orchestrator_types::brief::{Brief, BriefId};
use orchestrator_types::{now, Budget, CommitSha, EscalationMode, VersionedRef};
use std::path::PathBuf;
use std::str::FromStr;

const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

fn stub_materialization() -> Materialization {
    Materialization {
        commit_sha: CommitSha::from_str(SHA).expect("valid 40-char hex sha"),
        root: PathBuf::from("/nonexistent"),
        slug: "yg_agentry".into(),
    }
}

fn brief_without_target_repo() -> Brief {
    Brief {
        id: BriefId("brf_test_no_target_repo".into()),
        project: None,
        topology: VersionedRef::new("agentry-self-host-v0", 1),
        payload: serde_json::json!({}),
        kind: None,
        contract: None,
        budget: Budget::default(),
        escalation: EscalationMode::Autonomous,
        parent_brief: None,
        cohort_labels: vec![],
        redeploy_required: vec![],
        submitted_by: "test".into(),
        submitted_at: now(),
    }
}

fn brief_with_target_repo(repo: &str) -> Brief {
    Brief {
        id: BriefId("brf_test_with_target_repo".into()),
        project: None,
        topology: VersionedRef::new("agentry-self-host-v0", 1),
        payload: serde_json::json!({ "target_repo": repo }),
        kind: None,
        contract: None,
        budget: Budget::default(),
        escalation: EscalationMode::Autonomous,
        parent_brief: None,
        cohort_labels: vec![],
        redeploy_required: vec![],
        submitted_by: "test".into(),
        submitted_at: now(),
    }
}

#[test]
fn absent_target_repo_yields_missing_target_repo_not_panic() {
    let brief = brief_without_target_repo();
    let mat = stub_materialization();
    let result = validate_brief_contract_for_target(&brief, &mat);
    assert!(
        matches!(result, Err(IntakeError::MissingTargetRepo)),
        "brief without payload.target_repo must yield Err(MissingTargetRepo) \
         (structured rejection, not a panic); got {result:?}"
    );
}

#[test]
fn present_target_repo_does_not_yield_missing_target_repo() {
    let brief = brief_with_target_repo("yg/agentry");
    let mat = stub_materialization();
    let result = validate_brief_contract_for_target(&brief, &mat);
    assert!(
        !matches!(result, Err(IntakeError::MissingTargetRepo)),
        "brief with a valid payload.target_repo must not yield MissingTargetRepo; \
         got {result:?}"
    );
}
