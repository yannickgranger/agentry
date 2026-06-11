//! Smoke tests for the FSM merge-status rail's no-op paths.
//!
//! `publish_fsm_status` is best-effort: every dependency it needs
//! (forge config, GITEA_TOKEN, brief body in Redis, PR number) MAY be
//! absent in a test or operator-recovery environment. The rail's
//! correctness contract is that absence triggers a silent skip — never
//! a panic, never a long block, never an error propagation.
//!
//! These tests pin that contract for the rail-side state shapes the
//! daemon will see at runtime. Live-forge POST coverage lands as an
//! integration test against a real Gitea fixture once the host
//! `make test-integ-up` profile gains a forge container; until then,
//! the inline `Walking{ci-watcher-agentry}` and `Failed` branches are
//! exercised manually against the lab forge.
//!
//! `BRIEF_FSM_SHIPPED_CONTEXT` and `CI_WATCHER_NODE_NAME` are
//! deliberately asserted to fail-loud on rename: branch-protection
//! config on the forge side hardcodes "brief-fsm-shipped" and the
//! seed role JSON hardcodes "ci-watcher-agentry"; a silent change to
//! either constant would silently disable the rail.

use orchestrator_infra::config::ForgeConfig;
use orchestrator_runtime::fsm_merge_status::{
    publish_fsm_status, BRIEF_FSM_SHIPPED_CONTEXT, CI_WATCHER_NODE_NAME,
};
use orchestrator_types::lifecycle::{BriefState, Reason, RetryBudget};
use orchestrator_types::{BriefId, NodeId, RunData};
use redis::aio::ConnectionManager;
use std::sync::Arc;

fn fresh_retry() -> RetryBudget {
    RetryBudget { attempt: 1, max: 3 }
}

fn walking_at(node: &str, run_data: RunData) -> BriefState {
    BriefState::Walking {
        node_id: NodeId(node.into()),
        evidence: std::collections::BTreeMap::new(),
        run_data,
        retry: fresh_retry(),
        prior_round_findings: vec![],
        waived_findings: vec![],
    }
}

/// Open a Redis connection or return `None` if Redis is unreachable. The
/// rail's no-op skip paths are short-circuited before any Redis I/O, so
/// missing Redis is not a test failure — it just means the test exits
/// after the early-return check rather than after the connection-bound
/// branch. Per adversarial-review F7: `expect` on `ConnectionManager::new`
/// caused CI noise when local Redis was down.
async fn maybe_conn() -> Option<ConnectionManager> {
    let url = std::env::var("AGENTRY_TEST_REDIS_URL").ok()?;
    let client = redis::Client::open(url).ok()?;
    ConnectionManager::new(client).await.ok()
}

#[test]
fn brief_fsm_shipped_context_constant_is_stable() {
    assert_eq!(
        BRIEF_FSM_SHIPPED_CONTEXT, "brief-fsm-shipped",
        "branch-protection config hardcodes this string; changing it silently disables the rail"
    );
}

#[test]
fn ci_watcher_node_name_constant_matches_seed_role() {
    assert_eq!(
        CI_WATCHER_NODE_NAME, "ci-watcher-agentry",
        "seed/roles/ci-watcher-agentry-v1.json `name` field hardcodes this string; \
         changing it silently breaks status_from_state on the only rail-opening transition"
    );
}

#[tokio::test]
async fn publish_with_no_forge_config_is_a_silent_skip() {
    let Some(mut conn) = maybe_conn().await else {
        eprintln!("skipping: no Redis available at AGENTRY_TEST_REDIS_URL / 127.0.0.1:6380");
        return;
    };
    let brief_id = BriefId("brf_rail_test_no_forge".into());
    let state = walking_at(
        CI_WATCHER_NODE_NAME,
        RunData::PrTracking {
            pr_number: 1,
            head_sha: "deadbeef".into(),
        },
    );
    // forge = None — must return without panic, without I/O.
    publish_fsm_status(&mut conn, &brief_id, &state, None).await;
}

#[tokio::test]
async fn publish_with_unhandled_state_kind_is_a_silent_skip() {
    let Some(mut conn) = maybe_conn().await else {
        eprintln!("skipping: no Redis available at AGENTRY_TEST_REDIS_URL / 127.0.0.1:6380");
        return;
    };
    let brief_id = BriefId("brf_rail_test_submitted".into());
    let forge = Arc::new(ForgeConfig::default());
    // Submitted has no status mapping — early return on status_from_state.
    publish_fsm_status(&mut conn, &brief_id, &BriefState::Submitted, Some(&forge)).await;
    // Shipped: terminal but not failure — early return.
    publish_fsm_status(&mut conn, &brief_id, &BriefState::Shipped, Some(&forge)).await;
    // Walking at a non-ci-watcher node — early return.
    let state = walking_at(
        "shipper-agentry",
        RunData::PrTracking {
            pr_number: 1,
            head_sha: "deadbeef".into(),
        },
    );
    publish_fsm_status(&mut conn, &brief_id, &state, Some(&forge)).await;
}

#[tokio::test]
async fn publish_failed_state_with_default_host_skips_loudly() {
    let Some(mut conn) = maybe_conn().await else {
        eprintln!("skipping: no Redis available at AGENTRY_TEST_REDIS_URL / 127.0.0.1:6380");
        return;
    };
    let brief_id = BriefId("brf_rail_test_failed_no_host".into());
    let forge = Arc::new(ForgeConfig::default()); // default_host = None
    let state = BriefState::Failed {
        reason: Reason::DaemonError {
            detail: "unit test".into(),
        },
    };
    // Status mapping resolves (failure), forge present, but default_host
    // is unset — must warn and return without panic.
    publish_fsm_status(&mut conn, &brief_id, &state, Some(&forge)).await;
}
