//! Behavior tests for the daemon-liveness redis operations (#1968).
//!
//! Live-Redis: gates on `AGENTRY_TEST_REDIS_URL` and is `#[ignore]` so the
//! workspace-wide `cargo test` compiles it but never runs it without a Redis
//! dependency. Each case flushes its own dedicated DB index so tests are
//! isolation-safe when run in parallel.
//!
//! Run with:
//! `cargo test --package orchestrator-infra --test daemon_liveness_redis_test -- --ignored`

use orchestrator_infra::redis_io::{connect, read_daemon_liveness, write_daemon_liveness};
use orchestrator_infra::RedisConfig;
use orchestrator_types::{now, DaemonLiveness, LivenessState};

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

/// write_then_read: writing a heartbeat and reading it back returns the same record.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn write_then_read_returns_heartbeat() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 13);
    let mut control = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut control).await;

    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let liveness = DaemonLiveness::new(LivenessState::Idle, "1781285794728-0", now());
    write_daemon_liveness(&mut conn, &liveness)
        .await
        .expect("write");

    let got = read_daemon_liveness(&mut conn).await.expect("read");
    let got = got.expect("heartbeat should be present after write");
    assert_eq!(got, liveness);
}

/// read_absent_returns_none: reading before the first heartbeat returns None
/// (the daemon-not-yet-ticked case the boot announce must tolerate).
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn read_absent_returns_none() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 14);
    let mut control = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut control).await;

    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let got = read_daemon_liveness(&mut conn)
        .await
        .expect("read with no heartbeat");
    assert!(
        got.is_none(),
        "no heartbeat written — read must return None, got: {got:?}"
    );
}

/// overwrite_is_last_writer_wins: the heartbeat is cardinality-1 — a second
/// write replaces the first (each intake tick overwrites).
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn overwrite_is_last_writer_wins() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 15);
    let mut control = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut control).await;

    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    write_daemon_liveness(
        &mut conn,
        &DaemonLiveness::new(LivenessState::Idle, "1781285794728-0", now()),
    )
    .await
    .expect("first write");

    let second = DaemonLiveness::new(LivenessState::RedeployHold, "1781285794728-9", now());
    write_daemon_liveness(&mut conn, &second)
        .await
        .expect("second write");

    let got = read_daemon_liveness(&mut conn)
        .await
        .expect("read")
        .expect("present");
    assert_eq!(
        got, second,
        "the second heartbeat must replace the first (cardinality-1)"
    );
}
