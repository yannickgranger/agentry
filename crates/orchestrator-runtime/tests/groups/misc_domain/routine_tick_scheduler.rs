//! Peer tests for `routine_tick_scheduler` — covers cron-spec parsing
//! (happy path + reject contract) and an end-to-end XADD against a live
//! Redis (gated behind `AGENTRY_TEST_REDIS_URL`, `#[ignore]`).

use chrono::{TimeZone, Utc};
use orchestrator_infra::redis_io::connect;
use orchestrator_infra::RedisConfig;
use orchestrator_runtime::routine_tick_scheduler::{
    compute_next_occurrence, parse_cron_spec, run_routine_tick_scheduler,
};
use std::time::Duration;

#[test]
fn cron_spec_parses_nightly_02_00_utc() {
    let schedule = parse_cron_spec("0 2 * * *").expect("parse nightly 02:00 cron");
    let anchor = Utc
        .with_ymd_and_hms(2026, 5, 19, 12, 0, 0)
        .single()
        .expect("anchor 2026-05-19T12:00:00Z");
    let next = compute_next_occurrence(&schedule, anchor).expect("next occurrence");
    let expected = Utc
        .with_ymd_and_hms(2026, 5, 20, 2, 0, 0)
        .single()
        .expect("expected 2026-05-20T02:00:00Z");
    assert_eq!(
        next, expected,
        "nightly 02:00 UTC must produce next-day 02:00:00Z"
    );
}

#[test]
fn cron_spec_parser_rejects_garbage_input() {
    assert!(
        parse_cron_spec("not a cron").is_err(),
        "free-form text must be rejected"
    );
    assert!(
        parse_cron_spec("").is_err(),
        "empty pattern must be rejected"
    );
    assert!(
        parse_cron_spec("61 * * * *").is_err(),
        "minute=61 must be rejected (out of 0..=59 range)"
    );
}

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

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn scheduler_pushes_routine_tick_to_triggers_stream() {
    let Some(base) = base_redis_url() else { return };
    // DB 10: clear of the DB 4-9 range that dream_listener_storm_guard
    // FLUSHDBs, so a concurrent storm-guard test cannot wipe the trigger
    // entry this test is waiting on.
    let url = url_for_db(&base, 10);
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let _: redis::Value = redis::cmd("DEL")
        .arg("agentry:dreaming:triggers")
        .query_async(&mut conn)
        .await
        .expect("DEL pre-test");

    let scheduler_conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let scheduler = tokio::spawn(run_routine_tick_scheduler(
        scheduler_conn,
        "* * * * *".to_string(),
    ));

    // 120s: the scheduler fires at the next minute boundary (≤60s away) and
    // the timeout gives 60s of slack for system load and tokio sleep jitter.
    let xread_reply = tokio::time::timeout(Duration::from_secs(120), async {
        loop {
            let reply: redis::Value = redis::cmd("XREAD")
                .arg("COUNT")
                .arg(1)
                .arg("BLOCK")
                .arg(30000u64)
                .arg("STREAMS")
                .arg("agentry:dreaming:triggers")
                .arg("0")
                .query_async::<redis::Value>(&mut conn)
                .await
                .expect("XREAD BLOCK on agentry:dreaming:triggers");
            if let redis::Value::Array(streams) = reply {
                if let Some(redis::Value::Array(stream_entry)) = streams.into_iter().next() {
                    if let Some(redis::Value::Array(entries)) = stream_entry.into_iter().nth(1) {
                        if let Some(redis::Value::Array(entry)) = entries.into_iter().next() {
                            if let Some(redis::Value::Array(fields)) = entry.into_iter().nth(1) {
                                let mut i = 0;
                                while i + 1 < fields.len() {
                                    if let (
                                        redis::Value::BulkString(name),
                                        redis::Value::BulkString(value),
                                    ) = (&fields[i], &fields[i + 1])
                                    {
                                        if name == b"trigger" {
                                            return std::str::from_utf8(value)
                                                .ok()
                                                .map(str::to_string);
                                        }
                                    }
                                    i += 2;
                                }
                            }
                        }
                    }
                }
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("scheduler did not push to agentry:dreaming:triggers within 120s"));

    let body = xread_reply.expect("XREAD entry has a trigger field");
    let parsed: serde_json::Value = serde_json::from_str(&body).expect("payload is JSON");
    assert_eq!(
        parsed.get("trigger").and_then(|v| v.as_str()),
        Some("routine_tick"),
        "latest entry's trigger field must be routine_tick"
    );
    scheduler.abort();

    let _: redis::Value = redis::cmd("DEL")
        .arg("agentry:dreaming:triggers")
        .query_async(&mut conn)
        .await
        .expect("DEL post-test");
}
