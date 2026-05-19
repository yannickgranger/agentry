//! Peer tests for `fleet_idle_tracker` — drives the tracker against a
//! live Redis and asserts (a) exactly one `fleet_idle` event lands on
//! `agentry:dreaming:triggers` per idle window and (b) an in-flight
//! brief observation suppresses emission.
//!
//! Live-Redis: gates on `AGENTRY_TEST_REDIS_URL` and is `#[ignore]` so
//! the workspace-wide `cargo test` pass stays green without a Redis
//! dependency. Each test pins itself to its own logical DB index so the
//! pair may run in parallel without colliding on the shared stream key.

use orchestrator_runtime::fleet_idle_tracker::run_fleet_idle_tracker;
use orchestrator_runtime::redis_io::connect;
use orchestrator_runtime::RedisConfig;
use redis::AsyncCommands;
use std::time::Duration;

const TRIGGERS_STREAM: &str = "agentry:dreaming:triggers";
const PENDING_FLAG: &str = "agentry:dreaming:fleet_idle_pending";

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

async fn xlen(conn: &mut redis::aio::ConnectionManager, key: &str) -> i64 {
    redis::cmd("XLEN")
        .arg(key)
        .query_async::<i64>(conn)
        .await
        .unwrap_or(0)
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn idle_window_emits_exactly_one_fleet_idle_event() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 6);
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut conn).await;

    let tracker_conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let tracker = tokio::spawn(run_fleet_idle_tracker(tracker_conn, 2));

    // idle_seconds=2 with the tracker's probe-interval=min(30, idle_seconds)=2:
    //   T=2 first probe sets idle_since,
    //   T=4 second probe observes elapsed>=2 and emits,
    //   T=6+ probes hit the in-process dedup latch.
    tokio::time::sleep(Duration::from_secs(8)).await;
    tracker.abort();

    let len = xlen(&mut conn, TRIGGERS_STREAM).await;
    assert_eq!(
        len, 1,
        "fleet_idle_tracker must emit exactly one fleet_idle event per idle window (xlen={len})"
    );

    let reply: redis::Value = redis::cmd("XREVRANGE")
        .arg(TRIGGERS_STREAM)
        .arg("+")
        .arg("-")
        .arg("COUNT")
        .arg(1)
        .query_async(&mut conn)
        .await
        .expect("XREVRANGE");
    let mut latest: Option<String> = None;
    if let redis::Value::Array(entries) = reply {
        if let Some(redis::Value::Array(parts)) = entries.into_iter().next() {
            if let Some(redis::Value::Array(fields)) = parts.into_iter().nth(1) {
                let mut i = 0;
                while i + 1 < fields.len() {
                    if let (redis::Value::BulkString(name), redis::Value::BulkString(value)) =
                        (&fields[i], &fields[i + 1])
                    {
                        if name == b"trigger" {
                            latest = std::str::from_utf8(value).ok().map(str::to_string);
                        }
                    }
                    i += 2;
                }
            }
        }
    }
    let body = latest.expect("latest entry has a trigger field");
    let parsed: serde_json::Value = serde_json::from_str(&body).expect("payload is JSON");
    assert_eq!(
        parsed.get("trigger").and_then(|v| v.as_str()),
        Some("fleet_idle"),
        "latest entry's trigger field must be fleet_idle"
    );
    assert!(
        parsed
            .get("idle_seconds_observed")
            .and_then(|v| v.as_u64())
            .is_some(),
        "payload must carry idle_seconds_observed"
    );

    let _: redis::Value = redis::cmd("DEL")
        .arg(TRIGGERS_STREAM)
        .arg(PENDING_FLAG)
        .query_async(&mut conn)
        .await
        .expect("DEL post-test");
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn in_flight_brief_resets_idle_timer() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 7);
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut conn).await;

    // Plant a submitted brief-state record so the tracker's probe sees
    // an in-flight brief every iteration.
    let state_key = "agentry:brief:test_fake:state";
    let record = serde_json::json!({
        "brief_id": "test_fake",
        "state": { "kind": "submitted" },
        "at": "2026-05-19T12:00:00Z",
    })
    .to_string();
    let _: () = conn
        .set(state_key, record.as_str())
        .await
        .expect("SET fake state record");

    let tracker_conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let tracker = tokio::spawn(run_fleet_idle_tracker(tracker_conn, 2));

    tokio::time::sleep(Duration::from_secs(8)).await;
    tracker.abort();

    let len = xlen(&mut conn, TRIGGERS_STREAM).await;
    assert_eq!(
        len, 0,
        "in-flight brief must block fleet_idle emission (xlen={len})"
    );

    let _: redis::Value = redis::cmd("DEL")
        .arg(state_key)
        .arg(TRIGGERS_STREAM)
        .arg(PENDING_FLAG)
        .query_async(&mut conn)
        .await
        .expect("DEL post-test");
}
