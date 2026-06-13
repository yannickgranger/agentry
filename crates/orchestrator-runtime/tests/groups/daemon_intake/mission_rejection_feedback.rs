//! Integration tests for INV-mission-rejection-feedback:
//! - Intake reject path records an `ObjectiveRejectionRecord` to the
//!   objective-keyed Redis list when the brief carries `issue_number`.
//! - Intake accept path (`reset_objective_rejection_run`) deletes that list.
//! - Non-mission briefs (no `issue_number`) leave the list untouched.
//!
//! Live-Redis: gates on `AGENTRY_TEST_REDIS_URL` and is `#[ignore]`
//! so the workspace-wide `cargo test` pass stays green without Redis.

use chrono::Utc;
use orchestrator_infra::redis_io::connect;
use orchestrator_infra::RedisConfig;
use orchestrator_runtime::intake_validation::{
    emit_brief_rejected, reset_objective_rejection_run, IntakeError,
};
use orchestrator_types::mission::{objective_rejections_key, ObjectiveRejectionRecord};
use orchestrator_types::{Brief, BriefId, Budget, EscalationMode, VersionedRef};
use redis::AsyncCommands;
use std::str::FromStr;

fn test_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

fn brief_slug(tag: &str) -> String {
    format!(
        "brf_test_mission_rej_{tag}_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    )
}

fn make_mission_brief(id: &str, issue_number: u64) -> Brief {
    Brief {
        id: BriefId(id.into()),
        project: None,
        topology: VersionedRef::new("zz-test-topo", 1),
        payload: serde_json::json!({
            "target_repo": "yg/agentry",
            "issue_number": issue_number,
            "mission_advance": true,
        }),
        kind: None,
        contract: None,
        budget: Budget::default(),
        escalation: EscalationMode::default(),
        parent_brief: None,
        cohort_labels: vec![],
        redeploy_required: vec![],
        submitted_by: "test".into(),
        submitted_at: Utc::now(),
    }
}

fn make_non_mission_brief(id: &str) -> Brief {
    Brief {
        id: BriefId(id.into()),
        project: None,
        topology: VersionedRef::new("zz-test-topo", 1),
        payload: serde_json::json!({ "target_repo": "yg/agentry" }),
        kind: None,
        contract: None,
        budget: Budget::default(),
        escalation: EscalationMode::default(),
        parent_brief: None,
        cohort_labels: vec![],
        redeploy_required: vec![],
        submitted_by: "test".into(),
        submitted_at: Utc::now(),
    }
}

/// emit_brief_rejected on a mission brief appends an ObjectiveRejectionRecord
/// to the objective-keyed Redis list.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn reject_appends_rejection_record_for_mission_brief() {
    let Some(url) = test_redis_url() else { return };
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");

    let id = brief_slug("reject_mission");
    let issue_number = 88_800u64;
    let slug = "yg_agentry";
    let list_key = objective_rejections_key(slug, issue_number);

    let _: () = conn.del(&list_key).await.expect("pre-clean list");
    let state_key = format!("agentry:brief:{id}:state");
    let _: () = conn.del(&state_key).await.expect("pre-clean state");

    let brief = make_mission_brief(&id, issue_number);
    let target =
        orchestrator_types::TargetRepo::from_str("yg/agentry").expect("valid target repo");
    emit_brief_rejected(
        &mut conn,
        &brief,
        &IntakeError::TopologyMissingVerifier {
            topology: "zz-test-topo v1".into(),
            anchor_kind: orchestrator_types::AnchorKind::Behavior,
        },
        Some(&target),
    )
    .await;

    let len: i64 = conn.llen(&list_key).await.expect("llen");
    assert_eq!(len, 1, "one record must be appended after one rejection");

    let raw: Vec<String> = conn.lrange(&list_key, 0, -1).await.expect("lrange");
    let record: ObjectiveRejectionRecord =
        serde_json::from_str(&raw[0]).expect("deserialize record");
    assert_eq!(
        record.brief_id.0, id,
        "record carries the rejected brief id"
    );
    assert_eq!(
        record.reason_kind, "TopologyMissingVerifier",
        "record carries the reason_kind matching the IntakeError variant"
    );

    let _: () = conn.del(&list_key).await.expect("cleanup list");
    let _: () = conn.del(&state_key).await.expect("cleanup state");
}

/// emit_brief_rejected on a non-mission brief (no issue_number) leaves any
/// objective rejections list untouched.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn reject_non_mission_brief_does_not_write_record() {
    let Some(url) = test_redis_url() else { return };
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");

    let id = brief_slug("reject_nonmission");
    let slug = "yg_agentry";
    let sentinel_issue = 88_801u64;
    let list_key = objective_rejections_key(slug, sentinel_issue);

    let _: () = conn.del(&list_key).await.expect("pre-clean list");
    let state_key = format!("agentry:brief:{id}:state");
    let _: () = conn.del(&state_key).await.expect("pre-clean state");

    let brief = make_non_mission_brief(&id);
    emit_brief_rejected(&mut conn, &brief, &IntakeError::MissingTargetRepo, None).await;

    let len: i64 = conn.llen(&list_key).await.expect("llen");
    assert_eq!(
        len, 0,
        "no record appended for a brief without issue_number"
    );

    let _: () = conn.del(&state_key).await.expect("cleanup state");
}

/// Multiple rejections for the same objective accumulate consecutively.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn consecutive_rejections_accumulate() {
    let Some(url) = test_redis_url() else { return };
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");

    let slug = "yg_agentry";
    let issue_number = 88_802u64;
    let list_key = objective_rejections_key(slug, issue_number);
    let _: () = conn.del(&list_key).await.expect("pre-clean list");

    let target =
        orchestrator_types::TargetRepo::from_str("yg/agentry").expect("valid target repo");
    for i in 0..3u64 {
        let id = brief_slug(&format!("consecutive_{i}"));
        let brief = make_mission_brief(&id, issue_number);
        let state_key = format!("agentry:brief:{id}:state");
        emit_brief_rejected(
            &mut conn,
            &brief,
            &IntakeError::MissingTargetRepo,
            Some(&target),
        )
        .await;
        let _: () = conn.del(&state_key).await.expect("cleanup state");
    }

    let len: i64 = conn.llen(&list_key).await.expect("llen");
    assert_eq!(len, 3, "three consecutive rejections must accumulate");

    let _: () = conn.del(&list_key).await.expect("cleanup list");
}

/// reset_objective_rejection_run deletes the list, resetting the consecutive run.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn accept_resets_consecutive_run() {
    let Some(url) = test_redis_url() else { return };
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");

    let slug = "yg_agentry";
    let issue_number = 88_803u64;
    let list_key = objective_rejections_key(slug, issue_number);
    let _: () = conn.del(&list_key).await.expect("pre-clean list");

    let target =
        orchestrator_types::TargetRepo::from_str("yg/agentry").expect("valid target repo");
    for i in 0..2u64 {
        let id = brief_slug(&format!("pre_reject_{i}"));
        let brief = make_mission_brief(&id, issue_number);
        let state_key = format!("agentry:brief:{id}:state");
        emit_brief_rejected(
            &mut conn,
            &brief,
            &IntakeError::MissingTargetRepo,
            Some(&target),
        )
        .await;
        let _: () = conn.del(&state_key).await.expect("cleanup state");
    }

    let before: i64 = conn.llen(&list_key).await.expect("llen before reset");
    assert_eq!(before, 2, "two records pre-populated");

    let accept_id = brief_slug("accept_reset");
    let accept_brief = make_mission_brief(&accept_id, issue_number);
    reset_objective_rejection_run(&mut conn, &accept_brief).await;

    let after: i64 = conn.llen(&list_key).await.expect("llen after reset");
    assert_eq!(after, 0, "reset must delete the list (consecutive run = 0)");

    let _: () = conn.del(&list_key).await.expect("cleanup list");
}

/// reset_objective_rejection_run is a no-op for a brief with no issue_number.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn accept_non_mission_brief_does_not_reset_any_run() {
    let Some(url) = test_redis_url() else { return };
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");

    let slug = "yg_agentry";
    let sentinel_issue = 88_804u64;
    let list_key = objective_rejections_key(slug, sentinel_issue);
    let _: () = conn.del(&list_key).await.expect("pre-clean list");

    // Pre-populate one record.
    let target =
        orchestrator_types::TargetRepo::from_str("yg/agentry").expect("valid target repo");
    let reject_id = brief_slug("pre_reject_nomission");
    let reject_brief = make_mission_brief(&reject_id, sentinel_issue);
    let state_key = format!("agentry:brief:{reject_id}:state");
    emit_brief_rejected(
        &mut conn,
        &reject_brief,
        &IntakeError::MissingTargetRepo,
        Some(&target),
    )
    .await;
    let _: () = conn.del(&state_key).await.expect("cleanup state");

    let before: i64 = conn.llen(&list_key).await.expect("llen before");
    assert_eq!(before, 1, "one record pre-populated");

    // Accept a non-mission brief — must not touch the list.
    let accept_id = brief_slug("accept_nonmission");
    let accept_brief = make_non_mission_brief(&accept_id);
    reset_objective_rejection_run(&mut conn, &accept_brief).await;

    let after: i64 = conn.llen(&list_key).await.expect("llen after");
    assert_eq!(
        after, 1,
        "no-issue_number brief must not reset any objective's run"
    );

    let _: () = conn.del(&list_key).await.expect("cleanup list");
}
