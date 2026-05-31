//! Integration tests for the intake-reject `:state` write.
//!
//! Brief 633 fix: `emit_brief_rejected` now writes a terminal
//! `BriefStateRecord` to `agentry:brief:<id>:state` so the orphan-detector
//! and `cleanup_brief_at` treat intake-reject uniformly with FSM-terminal
//! failures. Prior to this fix the intake-reject path emitted a Failed
//! verdict + BriefRejected trace event but never wrote `:state`, which
//! left the brief flagged indefinitely by orphan detection.
//!
//! Live-Redis: gates on `AGENTRY_TEST_REDIS_URL` and is `#[ignore]` so the
//! workspace-wide `cargo test` pass stays green without a Redis dependency
//! (matches the pattern in `tests/dream_listener_test.rs` and
//! `tests/daemon_intake_body_backfill.rs`).

use chrono::Utc;
use orchestrator_infra::redis_io::connect;
use orchestrator_infra::RedisConfig;
use orchestrator_runtime::intake_validation::emit_brief_rejected;
use orchestrator_runtime::intake_validation::IntakeError;
use orchestrator_types::lifecycle::{BriefState, BriefStateRecord, Reason};
use orchestrator_types::{Brief, BriefId, Budget, EscalationMode, TargetRepo, VersionedRef};
use redis::AsyncCommands;
use std::str::FromStr;

fn test_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

fn brief_slug(tag: &str) -> String {
    format!(
        "brf_test_intake_reject_{tag}_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    )
}

fn make_brief(id: &str, payload: serde_json::Value) -> Brief {
    Brief {
        id: BriefId(id.into()),
        project: None,
        topology: VersionedRef::new("zz-test-topo", 1),
        payload,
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

/// Brief lacking `payload.target_repo`: `emit_brief_rejected` with
/// `IntakeError::MissingTargetRepo` must write a terminal `:state` record
/// carrying `Reason::IntakeRejected { kind: "MissingTargetRepo" }`.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn intake_reject_writes_terminal_state_missing_target_repo() {
    let Some(url) = test_redis_url() else { return };
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let id = brief_slug("missing");
    let state_key = format!("agentry:brief:{id}:state");
    let _: () = conn.del(&state_key).await.expect("pre-clean");

    let brief = make_brief(&id, serde_json::json!({}));
    emit_brief_rejected(&mut conn, &brief, &IntakeError::MissingTargetRepo, None).await;

    let raw: Option<String> = conn.get(&state_key).await.expect("get :state");
    let raw = raw.expect("intake-reject must write :state");
    assert!(!raw.is_empty(), ":state record must be non-empty");
    let record: BriefStateRecord =
        serde_json::from_str(&raw).expect("deserialize BriefStateRecord");
    assert_eq!(
        record.brief_id.0, id,
        "record carries the rejected brief id"
    );
    match record.state {
        BriefState::Failed {
            reason: Reason::IntakeRejected { kind },
        } => {
            assert_eq!(
                kind, "MissingTargetRepo",
                "kind discriminant carries the IntakeError variant name"
            );
        }
        other => panic!("expected Failed/IntakeRejected, got {other:?}"),
    }

    let _: () = conn.del(&state_key).await.expect("cleanup");
}

/// Brief whose `target_repo.owner()` is not in `cfg.forge.allowed_owners`:
/// `emit_brief_rejected` with `IntakeError::OwnerNotAllowed` must write a
/// terminal `:state` record carrying `Reason::IntakeRejected { kind:
/// "OwnerNotAllowed" }`.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn intake_reject_writes_terminal_state_owner_not_allowed() {
    let Some(url) = test_redis_url() else { return };
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let id = brief_slug("ownerdenied");
    let state_key = format!("agentry:brief:{id}:state");
    let _: () = conn.del(&state_key).await.expect("pre-clean");

    let target_repo = TargetRepo::from_str("gitea:strangeowner/somerepo").expect("parse target");
    let brief = make_brief(
        &id,
        serde_json::json!({"target_repo": "gitea:strangeowner/somerepo"}),
    );
    let err = IntakeError::OwnerNotAllowed {
        owner: target_repo.owner().to_string(),
    };
    emit_brief_rejected(&mut conn, &brief, &err, Some(&target_repo)).await;

    let raw: Option<String> = conn.get(&state_key).await.expect("get :state");
    let raw = raw.expect("intake-reject must write :state");
    let record: BriefStateRecord =
        serde_json::from_str(&raw).expect("deserialize BriefStateRecord");
    assert_eq!(record.brief_id.0, id);
    match record.state {
        BriefState::Failed {
            reason: Reason::IntakeRejected { kind },
        } => {
            assert_eq!(kind, "OwnerNotAllowed");
        }
        other => panic!("expected Failed/IntakeRejected, got {other:?}"),
    }

    let _: () = conn.del(&state_key).await.expect("cleanup");
}
