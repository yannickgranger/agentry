//! Behavior tests for the pending-topology-apply redis operations.
//!
//! Live-Redis: gates on `AGENTRY_TEST_REDIS_URL` and is `#[ignore]` so the
//! workspace-wide `cargo test` compiles it but never runs it without a Redis
//! dependency. Each case flushes its own dedicated DB index so tests are
//! isolation-safe when run in parallel.
//!
//! Run with:
//! `cargo test --package orchestrator-infra --test pending_topology_apply_redis_test -- --ignored`

use orchestrator_infra::redis_io::{
    clear_pending_topology_apply, connect, read_pending_topology_apply,
    write_pending_topology_apply,
};
use orchestrator_infra::RedisConfig;
use orchestrator_types::{now, PendingTopologyApply, ProjectSlug};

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

fn sample_marker(project: &str) -> PendingTopologyApply {
    PendingTopologyApply {
        project: ProjectSlug(project.to_string()),
        requesting_session: "captain-cli".to_string(),
        requested_at: now(),
        quiesced_at: None,
    }
}

/// request_then_read: writing a marker and reading it back by project returns it.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn request_then_read_returns_marker() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 5);
    let mut control = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut control).await;

    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let marker = sample_marker("qbot-core");
    write_pending_topology_apply(&mut conn, &marker)
        .await
        .expect("write");

    let got = read_pending_topology_apply(&mut conn, &marker.project)
        .await
        .expect("read");
    let got = got.expect("marker should be present after write");
    assert_eq!(got.project, marker.project);
    assert_eq!(got.requesting_session, marker.requesting_session);
}

/// release_then_read: clearing the marker returns None on subsequent read.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn release_then_read_returns_none() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 6);
    let mut control = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut control).await;

    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let marker = sample_marker("qbot-core");
    write_pending_topology_apply(&mut conn, &marker)
        .await
        .expect("write");

    clear_pending_topology_apply(&mut conn, &marker.project)
        .await
        .expect("release");

    let got = read_pending_topology_apply(&mut conn, &marker.project)
        .await
        .expect("read after release");
    assert!(
        got.is_none(),
        "marker must be absent after release, got: {got:?}"
    );
}

/// read_absent_returns_none: reading when no marker has been written returns None.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn read_absent_returns_none() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 7);
    let mut control = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut control).await;

    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let got = read_pending_topology_apply(&mut conn, &ProjectSlug("qbot-core".to_string()))
        .await
        .expect("read with no marker");
    assert!(
        got.is_none(),
        "no marker written — read must return None, got: {got:?}"
    );
}

/// release_absent_is_idempotent: clearing when no marker exists does not error.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn release_absent_is_idempotent() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 8);
    let mut control = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut control).await;

    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    clear_pending_topology_apply(&mut conn, &ProjectSlug("qbot-core".to_string()))
        .await
        .expect("release on absent key must not error");
}

/// per_project_holds_are_independent: a hold on one project is invisible to
/// another, and releasing one leaves the other intact — the per-project key
/// invariant that lets one project quiesce while others keep flowing.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn per_project_holds_are_independent() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 9);
    let mut control = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut control).await;

    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let alpha = sample_marker("alpha");
    let beta = sample_marker("beta");
    write_pending_topology_apply(&mut conn, &alpha)
        .await
        .expect("write alpha");
    write_pending_topology_apply(&mut conn, &beta)
        .await
        .expect("write beta");

    // Releasing alpha must not touch beta.
    clear_pending_topology_apply(&mut conn, &alpha.project)
        .await
        .expect("release alpha");

    let alpha_got = read_pending_topology_apply(&mut conn, &alpha.project)
        .await
        .expect("read alpha");
    let beta_got = read_pending_topology_apply(&mut conn, &beta.project)
        .await
        .expect("read beta");
    assert!(alpha_got.is_none(), "alpha hold must be cleared");
    assert!(
        beta_got.is_some(),
        "beta hold must survive alpha's release — holds are per-project"
    );
}
