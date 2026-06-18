//! Behavior test for the topology-apply parked-brief drain
//! (`brief_sequencer::drain_topology_parked`), invoked by `captain quiesce
//! release`.
//!
//! Exercises the drain end-to-end against live test-redis: parked briefs are
//! re-submitted to `agentry:briefs` (their body keys reappear, proving
//! `submit_brief` ran) and the parked list is cleared; an empty list drains to
//! zero without error.
//!
//! Live-Redis: gates on `AGENTRY_TEST_REDIS_URL`, stays `#[ignore]` so the
//! workspace-wide `cargo test` pass stays green without a Redis dependency.

use orchestrator_infra::redis_io::{
    connect, fetch_brief_body, push_topology_parked, read_topology_parked,
};
use orchestrator_infra::RedisConfig;
use orchestrator_runtime::brief_sequencer::drain_topology_parked;
use orchestrator_types::{Brief, Payload, ProjectSlug, VersionedRef};

fn test_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

fn brief_for(project: &str, title: &str) -> Brief {
    let payload: Payload = serde_json::json!({ "issue_title": title });
    Brief::new("test-session", VersionedRef::new("topo", 1), payload).with_project(project)
}

/// Parked briefs are re-admitted (body keys reappear) and the list is cleared.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn drain_readmits_and_clears() {
    let Some(url) = test_redis_url() else { return };
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let p = ProjectSlug("topodrain-readmit".to_string());

    let first = brief_for("topodrain-readmit", "first");
    let second = brief_for("topodrain-readmit", "second");
    push_topology_parked(&mut conn, &p, &first)
        .await
        .expect("park first");
    push_topology_parked(&mut conn, &p, &second)
        .await
        .expect("park second");

    let drained = drain_topology_parked(&mut conn, &p).await.expect("drain");
    assert_eq!(drained, 2, "both parked briefs must be re-admitted");

    let still_parked = read_topology_parked(&mut conn, &p)
        .await
        .expect("read parked after drain");
    assert!(
        still_parked.is_empty(),
        "the parked list must be cleared after drain"
    );

    // submit_brief stashes the body key — its presence proves re-admission.
    fetch_brief_body(&mut conn, &first.id.0)
        .await
        .expect("first brief must be re-submitted (body key present)");
    fetch_brief_body(&mut conn, &second.id.0)
        .await
        .expect("second brief must be re-submitted (body key present)");
}

/// Draining an empty parked list returns zero and does not error (idempotent).
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn drain_empty_is_zero() {
    let Some(url) = test_redis_url() else { return };
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let p = ProjectSlug("topodrain-empty".to_string());

    let drained = drain_topology_parked(&mut conn, &p)
        .await
        .expect("drain on empty list must not error");
    assert_eq!(drained, 0, "an empty parked list drains to zero");
}
