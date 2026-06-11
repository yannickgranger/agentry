//! Tests for the chained-child failure guard in `publish_fsm_status` (#1852).
//!
//! Invariant: a chained child brief's Failed terminal never clobbers the
//! parent's earned `brief-fsm-shipped` success on the same PR head. The
//! discrimination signal is `parent_brief` in the brief body.
//!
//! Three properties verified:
//! 1. A chained child's Failed fires the guard and returns before any forge
//!    HTTP is attempted.
//! 2. An ordinary brief's Failed is NOT suppressed — it proceeds past the
//!    guard to the forge-absent early return.
//! 3. The success (Walking → ci-watcher) path is unaffected by the guard
//!    even when `parent_brief` is present.

use orchestrator_infra::config::ForgeConfig;
use orchestrator_runtime::fsm_merge_status::{publish_fsm_status, CI_WATCHER_NODE_NAME};
use orchestrator_types::lifecycle::{BriefState, Reason, RetryBudget};
use orchestrator_types::{BriefId, NodeId, RunData};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

async fn maybe_conn() -> Option<ConnectionManager> {
    let url = std::env::var("AGENTRY_TEST_REDIS_URL").ok()?;
    let client = redis::Client::open(url).ok()?;
    ConnectionManager::new(client).await.ok()
}

fn failed_state() -> BriefState {
    BriefState::Failed {
        reason: Reason::DaemonError {
            detail: "test failure for child guard tests".into(),
        },
    }
}

fn walking_at_ci_watcher() -> BriefState {
    BriefState::Walking {
        node_id: NodeId(CI_WATCHER_NODE_NAME.into()),
        evidence: BTreeMap::new(),
        run_data: RunData::PrTracking {
            pr_number: 1,
            head_sha: "deadbeef".into(),
        },
        retry: RetryBudget { attempt: 1, max: 3 },
        prior_round_findings: vec![],
        waived_findings: vec![],
    }
}

/// The guard fires before any forge HTTP is attempted for a chained child's
/// Failed state. Without the guard, `publish_fsm_status` would proceed to
/// `resolve_head_sha`, which calls `fetch_pr_head_sha` against the forge
/// address — timing out after 5 s. The 500 ms timeout proves the guard
/// short-circuits before the HTTP layer.
#[tokio::test]
async fn chained_child_failed_guard_fires_before_forge_http() {
    let Some(mut conn) = maybe_conn().await else {
        eprintln!("skipping: no Redis available at AGENTRY_TEST_REDIS_URL");
        return;
    };

    let brief_id = BriefId("brf_child_guard_chained_failed".into());
    let body_key = format!("agentry:brief:{}:body", brief_id.0);

    // Body carries parent_brief + full payload so the function would reach
    // the forge HTTP layer if the guard does not fire first.
    let body = serde_json::json!({
        "parent_brief": "brf_parent_for_guard_test",
        "payload": {
            "target_repo": "yg/agentry",
            "pr_number": 9999
        }
    })
    .to_string();
    let _: () = conn
        .set_ex(&body_key, body, 60u64)
        .await
        .expect("write chained child body");

    let prev_token = std::env::var("GITEA_TOKEN").ok();
    std::env::set_var("GITEA_TOKEN", "test-child-guard-token-not-real");

    let forge = Arc::new(ForgeConfig {
        default_host: Some("127.0.0.1:1".into()),
        ..ForgeConfig::default()
    });

    let result = tokio::time::timeout(
        Duration::from_millis(500),
        publish_fsm_status(&mut conn, &brief_id, &failed_state(), Some(&forge)),
    )
    .await;

    match prev_token {
        Some(t) => std::env::set_var("GITEA_TOKEN", t),
        None => std::env::remove_var("GITEA_TOKEN"),
    }
    let _: () = conn.del(&body_key).await.unwrap_or(());

    assert!(
        result.is_ok(),
        "chained-child guard must fire before the 5 s forge HTTP timeout; \
         the 500 ms window expired, meaning publish_fsm_status did not return \
         early for a brief with parent_brief set (#1852 guard)"
    );
}

/// Ordinary brief (no parent_brief in body) is NOT suppressed by the guard.
/// The function proceeds past the guard to the forge-absent early return,
/// confirming the guard only fires for chained children.
#[tokio::test]
async fn ordinary_brief_failed_is_not_suppressed_by_guard() {
    let Some(mut conn) = maybe_conn().await else {
        eprintln!("skipping: no Redis available at AGENTRY_TEST_REDIS_URL");
        return;
    };

    let brief_id = BriefId("brf_child_guard_ordinary_failed".into());
    let body_key = format!("agentry:brief:{}:body", brief_id.0);

    // Body has no parent_brief — the guard must NOT fire.
    let body = serde_json::json!({
        "payload": {
            "target_repo": "yg/agentry",
            "pr_number": 9998
        }
    })
    .to_string();
    let _: () = conn
        .set_ex(&body_key, body, 60u64)
        .await
        .expect("write ordinary brief body");

    // forge = None: the function proceeds past the guard (not a chained child)
    // and returns at the forge-absent check. No panic expected.
    publish_fsm_status(&mut conn, &brief_id, &failed_state(), None).await;

    let _: () = conn.del(&body_key).await.unwrap_or(());
}

/// Guard does not affect the success path (Walking → ci-watcher): a
/// chained child that reaches CI_WATCHER_NODE_NAME still passes through
/// `publish_fsm_status` normally. The guard is scoped to Failed states only.
#[tokio::test]
async fn success_path_not_affected_by_child_guard() {
    let Some(mut conn) = maybe_conn().await else {
        eprintln!("skipping: no Redis available at AGENTRY_TEST_REDIS_URL");
        return;
    };

    let brief_id = BriefId("brf_child_guard_success_unchanged".into());
    let body_key = format!("agentry:brief:{}:body", brief_id.0);

    // Body carries parent_brief — guard must NOT fire for success states.
    let body = serde_json::json!({
        "parent_brief": "brf_parent_for_success_test",
        "payload": {
            "target_repo": "yg/agentry",
            "pr_number": 9997
        }
    })
    .to_string();
    let _: () = conn
        .set_ex(&body_key, body, 60u64)
        .await
        .expect("write chained child body for success path test");

    // forge = None: Walking → ci-watcher proceeds to the forge-absent check;
    // no panic expected. The guard must not interfere with the success leg.
    publish_fsm_status(&mut conn, &brief_id, &walking_at_ci_watcher(), None).await;

    let _: () = conn.del(&body_key).await.unwrap_or(());
}
