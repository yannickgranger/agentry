//! Behavior tests for the pending-redeploy redis operations.
//!
//! Live-Redis: gates on `AGENTRY_TEST_REDIS_URL` and is `#[ignore]` so the
//! workspace-wide `cargo test` compiles it but never runs it without a Redis
//! dependency. Each case flushes its own dedicated DB index so tests are
//! isolation-safe when run in parallel.
//!
//! Run with:
//! `cargo test --package orchestrator-infra --test pending_redeploy_redis_test -- --ignored`

use orchestrator_infra::redis_io::{
    clear_pending_redeploy, connect, read_pending_redeploy, write_pending_redeploy,
};
use orchestrator_infra::RedisConfig;
use orchestrator_types::{now, PendingRedeploy, RedeployTarget};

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

fn sample_marker() -> PendingRedeploy {
    PendingRedeploy {
        requesting_session: "captain-cli".to_string(),
        merged_base_sha: "abc123def456".to_string(),
        targets: vec![RedeployTarget::Daemon, RedeployTarget::OrchestratorCli],
        requested_at: now(),
        quiesced_at: None,
    }
}

/// request_then_read: writing a marker and reading it back returns the same marker.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn request_then_read_returns_marker() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 20);
    let mut control = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut control).await;

    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let marker = sample_marker();
    write_pending_redeploy(&mut conn, &marker)
        .await
        .expect("write");

    let got = read_pending_redeploy(&mut conn).await.expect("read");
    let got = got.expect("marker should be present after write");
    assert_eq!(got.requesting_session, marker.requesting_session);
    assert_eq!(got.merged_base_sha, marker.merged_base_sha);
    assert_eq!(got.targets, marker.targets);
}

/// cancel_then_read: clearing the marker returns None on subsequent read.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn cancel_then_read_returns_none() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 21);
    let mut control = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut control).await;

    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let marker = sample_marker();
    write_pending_redeploy(&mut conn, &marker)
        .await
        .expect("write");

    clear_pending_redeploy(&mut conn).await.expect("cancel");

    let got = read_pending_redeploy(&mut conn)
        .await
        .expect("read after cancel");
    assert!(
        got.is_none(),
        "marker must be absent after cancel, got: {got:?}"
    );
}

/// read_absent_returns_none: reading when no marker has been written returns None.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn read_absent_returns_none() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 22);
    let mut control = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut control).await;

    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let got = read_pending_redeploy(&mut conn)
        .await
        .expect("read with no marker");
    assert!(
        got.is_none(),
        "no marker written — read must return None, got: {got:?}"
    );
}

/// clear_absent_is_idempotent: clearing when no marker exists does not error.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn clear_absent_is_idempotent() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 23);
    let mut control = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut control).await;

    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    clear_pending_redeploy(&mut conn)
        .await
        .expect("clear on absent key must not error");
}
