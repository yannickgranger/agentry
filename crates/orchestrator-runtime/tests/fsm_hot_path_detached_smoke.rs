//! Behavior anchor for the FSM hot-path purity refactor (issue #1083).
//!
//! `publish_fsm_status` is fire-and-forget from the FSM driver after the
//! detach refactor (slice A1). This test verifies that `projector_task`
//! — which internally calls `apply_ok_transition` — completes within
//! 100 ms even when the forge is configured with an unroutable address,
//! confirming that the publisher is spawned detached and does not block
//! the FSM driver.
//!
//! The test skips with a clear message if a Redis `ConnectionManager`
//! cannot be constructed (CI without Redis). A live `ConnectionManager`
//! is required so that `verdict_conn = Some(conn)` exercises the
//! `publish_fsm_status` spawn path inside `apply_ok_transition`.

use async_trait::async_trait;
use orchestrator_infra::config::ForgeConfig;
use orchestrator_runtime::lifecycle_driver::projector_task;
use orchestrator_runtime::lifecycle_ports::{
    EventSource, EventSourceError, StateProjector, StateProjectorError,
};
use orchestrator_types::lifecycle::{
    BriefEvent, BriefStateRecord, GatePolicy, NodeConfig, WalkConfig,
};
use orchestrator_types::team::{NodeClass, NodeId};
use orchestrator_types::{now, BriefId};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

async fn maybe_conn() -> Option<ConnectionManager> {
    let url = std::env::var("AGENTRY_TEST_REDIS_URL").ok()?;
    let client = redis::Client::open(url).ok()?;
    ConnectionManager::new(client).await.ok()
}

struct MemEventSource {
    events: VecDeque<BriefEvent>,
}

#[async_trait]
impl EventSource for MemEventSource {
    async fn next(&mut self) -> Result<Option<BriefEvent>, EventSourceError> {
        Ok(self.events.pop_front())
    }
}

struct MemStateProjector;

#[async_trait]
impl StateProjector for MemStateProjector {
    async fn write(
        &mut self,
        _record: &BriefStateRecord,
        _last_trace_id: &str,
    ) -> Result<(), StateProjectorError> {
        Ok(())
    }
}

fn ci_watcher_single_node_walk() -> (Arc<WalkConfig>, Arc<NodeId>) {
    let node = NodeId("ci-watcher-agentry".into());
    let mut node_configs = HashMap::new();
    node_configs.insert(
        node.clone(),
        NodeConfig {
            class: NodeClass("container_bound".into()),
            expected_inbound: vec![],
            policy: GatePolicy::AllMustPass,
        },
    );
    let walk_config = WalkConfig {
        adjacency: HashMap::new(),
        node_configs,
        max_attempts: orchestrator_types::lifecycle::DEFAULT_ATTEMPT_CAP,
    };
    (Arc::new(walk_config), Arc::new(node))
}

/// `projector_task` must complete within 100 ms when forge is unroutable.
///
/// Before the detach refactor, `apply_ok_transition` awaited
/// `publish_fsm_status` inline. With `GITEA_TOKEN` set and a brief body
/// carrying `target_repo` + `pr_number` in Redis, `publish_fsm_status`
/// proceeds past every early-return guard and attempts an HTTP GET to
/// the forge. Against an unroutable address this blocks for up to
/// `FORGE_HTTP_TIMEOUT_SECONDS` (5 s). The 100 ms timeout would fire.
///
/// After the refactor, `publish_fsm_status` is spawned via `tokio::spawn`
/// (fire-and-forget). The FSM driver returns immediately; the spawned
/// task eventually fails on the unreachable forge, but the test is
/// already done.
#[tokio::test]
async fn fsm_hot_path_not_blocked_on_unreachable_forge() {
    let Some(conn) = maybe_conn().await else {
        eprintln!(
            "skipping: no Redis available at AGENTRY_TEST_REDIS_URL / \
             127.0.0.1:6380 — FSM hot path detach smoke requires a live \
             ConnectionManager"
        );
        return;
    };

    let brief_id = BriefId("brf_fsm_hot_path_detach_smoke".into());
    let body_key = format!("agentry:brief:{}:body", brief_id.0);

    // Write a brief body so publish_fsm_status proceeds past the body-read
    // early-return and reaches the HTTP layer (where the unroutable forge
    // proves the detachment).
    {
        let mut conn_w = conn.clone();
        let body = serde_json::json!({
            "payload": {
                "target_repo": "yg/agentry-smoke-test",
                "pr_number": 99999
            }
        })
        .to_string();
        let _: () = conn_w
            .set_ex(&body_key, body, 60u64)
            .await
            .expect("write brief body for detach smoke test");
    }

    // Set GITEA_TOKEN so publish_fsm_status doesn't early-return at the
    // token check. The value is intentionally bogus — the forge at
    // 127.0.0.1:1 is unroutable; auth is never presented to a real server.
    let prev_token = std::env::var("GITEA_TOKEN").ok();
    std::env::set_var("GITEA_TOKEN", "test-smoke-token-not-real");

    // Forge config points to an unroutable address. A blocking inline
    // await on publish_fsm_status would stall here for up to 5 seconds.
    let forge = Arc::new(ForgeConfig {
        default_host: Some("127.0.0.1:1".into()),
        ..ForgeConfig::default()
    });

    // Single-node topology: ci-watcher-agentry is the entry node.
    // BriefEvent::RoleStarted drives Submitted → Walking { ci-watcher-agentry },
    // the one FSM state that triggers publish_fsm_status's HTTP path.
    let (walk_config, entry_node) = ci_watcher_single_node_walk();
    let source: Box<dyn EventSource + Send> = Box::new(MemEventSource {
        events: VecDeque::from([BriefEvent::RoleStarted {
            agent_id: "ci-watcher-smoke".into(),
            role_name: "ci-watcher-agentry".into(),
            started_at: now(),
        }]),
    });
    let projector: Box<dyn StateProjector + Send> = Box::new(MemStateProjector);

    let result = tokio::time::timeout(
        Duration::from_millis(100),
        projector_task(
            brief_id.clone(),
            source,
            projector,
            Some(conn.clone()),
            walk_config,
            entry_node,
            Some(forge),
            None,
            None,
        ),
    )
    .await;

    // Restore GITEA_TOKEN.
    match prev_token {
        Some(t) => std::env::set_var("GITEA_TOKEN", t),
        None => std::env::remove_var("GITEA_TOKEN"),
    }

    // Cleanup brief body key (best-effort).
    {
        let mut conn_c = conn.clone();
        let _: () = conn_c.del(&body_key).await.unwrap_or(());
    }

    assert!(
        result.is_ok(),
        "FSM driver blocked on unreachable forge: projector_task did not \
         complete within 100 ms. publish_fsm_status must be spawned \
         detached via tokio::spawn in apply_ok_transition, not awaited \
         inline (issue #1083 slice A1)."
    );
    result
        .expect("timeout did not fire")
        .expect("projector_task returned Ok");
}
