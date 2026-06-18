//! Behavior tests for the topology-apply parked-brief list redis operations.
//!
//! Live-Redis: gates on `AGENTRY_TEST_REDIS_URL` and is `#[ignore]` so the
//! workspace-wide `cargo test` compiles it but never runs it without a Redis
//! dependency. Each case flushes its own dedicated DB index so tests are
//! isolation-safe when run in parallel.
//!
//! Run with:
//! `cargo test --package orchestrator-infra --test topology_parked_redis_test -- --ignored`

use orchestrator_infra::redis_io::{
    clear_topology_parked, connect, push_topology_parked, read_topology_parked,
};
use orchestrator_infra::RedisConfig;
use orchestrator_types::{Brief, Payload, ProjectSlug, VersionedRef};

fn base_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

fn url_for_db(base: &str, db: u8) -> String {
    let trimmed = base.trim_end_matches('/');
    let stripped = trimmed
        .rsplit_once('/')
        .filter(|(_, tail)| tail.chars().all(|c| c.is_ascii_digit()) && !tail.is_empty())
        .map_or(trimmed, |(head, _)| head);
    format!("{stripped}/{db}")
}

async fn flushdb(conn: &mut redis::aio::ConnectionManager) {
    let _: redis::Value = redis::cmd("FLUSHDB")
        .query_async(conn)
        .await
        .expect("FLUSHDB");
}

fn brief_for(project: &str, title: &str) -> Brief {
    let payload: Payload = serde_json::json!({ "issue_title": title });
    Brief::new("test-session", VersionedRef::new("topo", 1), payload).with_project(project)
}

/// push_then_read: parked briefs read back head-first in FIFO push order.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn push_then_read_returns_fifo_order() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 2);
    let mut control = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut control).await;

    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let p = ProjectSlug("qbot-core".to_string());
    let first = brief_for("qbot-core", "first");
    let second = brief_for("qbot-core", "second");
    push_topology_parked(&mut conn, &p, &first)
        .await
        .expect("push first");
    push_topology_parked(&mut conn, &p, &second)
        .await
        .expect("push second");

    let parked = read_topology_parked(&mut conn, &p).await.expect("read");
    assert_eq!(parked.len(), 2, "both parked briefs must be read back");
    assert_eq!(parked[0].id, first.id, "FIFO: first pushed is read first");
    assert_eq!(
        parked[1].id, second.id,
        "FIFO: second pushed is read second"
    );
}

/// clear_then_read: clearing the parked list returns empty on subsequent read.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn clear_then_read_returns_empty() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 3);
    let mut control = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut control).await;

    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let p = ProjectSlug("qbot-core".to_string());
    push_topology_parked(&mut conn, &p, &brief_for("qbot-core", "x"))
        .await
        .expect("push");

    clear_topology_parked(&mut conn, &p).await.expect("clear");

    let parked = read_topology_parked(&mut conn, &p)
        .await
        .expect("read after clear");
    assert!(parked.is_empty(), "parked list must be empty after clear");
}

/// per_project_isolation: a project's parked list is invisible to another, and
/// clearing one leaves the other intact.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn per_project_parked_lists_are_independent() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 4);
    let mut control = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut control).await;

    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let alpha = ProjectSlug("alpha".to_string());
    let beta = ProjectSlug("beta".to_string());
    push_topology_parked(&mut conn, &alpha, &brief_for("alpha", "a"))
        .await
        .expect("push alpha");
    push_topology_parked(&mut conn, &beta, &brief_for("beta", "b"))
        .await
        .expect("push beta");

    clear_topology_parked(&mut conn, &alpha)
        .await
        .expect("clear alpha");

    let alpha_parked = read_topology_parked(&mut conn, &alpha)
        .await
        .expect("read alpha");
    let beta_parked = read_topology_parked(&mut conn, &beta)
        .await
        .expect("read beta");
    assert!(alpha_parked.is_empty(), "alpha parked list must be cleared");
    assert_eq!(
        beta_parked.len(),
        1,
        "beta parked list must survive alpha's clear — lists are per-project"
    );
}
