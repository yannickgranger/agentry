//! Storm-guard regression tests for `dream_listener::handle_verdict`.
//!
//! Two fences guard the dispatch path against a re-entry loop:
//!
//! 1. Brief-id prefix check (`brf_dream_`) short-circuits before any
//!    Redis read of the body — covers the case where a dream meta-brief's
//!    `:body` key was rotated away or never persisted.
//! 2. Structurally-missing body (None from `GET`) refuses to dispatch —
//!    covers the intake fast-fail case where a Failed verdict is emitted
//!    before the brief body is ever written.
//!
//! Live-Redis: gates on `AGENTRY_TEST_REDIS_URL` and is `#[ignore]` so the
//! workspace-wide `cargo test` pass stays green without a Redis
//! dependency. Each test pins itself to a dedicated Redis DB index
//! (`/4`, `/5`) so both may run in parallel and so they do not collide
//! with the listener-loop tests in `dream_listener_test.rs`.
//!
//! Run with:
//! `cargo test --package orchestrator-runtime --test dream_listener_storm_guard_test -- --ignored`.

use orchestrator_runtime::dream_listener::handle_verdict;
use orchestrator_runtime::redis_io::connect;
use orchestrator_runtime::RedisConfig;
use orchestrator_types::{BriefId, Verdict, VerdictKind};
use redis::AsyncCommands;

const CURSOR_KEY: &str = "agentry:cursor:dreaming-listener";
const BRIEFS_STREAM: &str = "agentry:briefs";

fn base_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

/// Append `/<db>` to the base URL, replacing any existing trailing
/// `/<digits>` so each test owns its own logical DB namespace.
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

async fn briefs_stream_len(conn: &mut redis::aio::ConnectionManager) -> usize {
    let len: usize = redis::cmd("XLEN")
        .arg(BRIEFS_STREAM)
        .query_async(conn)
        .await
        .unwrap_or(0);
    len
}

/// Prove the prefix fence runs BEFORE the body fetch: we plant a
/// non-dream body at `agentry:brief:brf_dream_test_id:body`. If the
/// guard waited for the body parse, it would fall through to dispatch
/// because the body has no `topology.name == "agentry-self-dream-v0"`.
/// The prefix fence must short-circuit first.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn dream_listener_skips_when_failed_brief_id_has_dream_prefix() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 4);
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut conn).await;

    let body_key = "agentry:brief:brf_dream_test_id:body";
    let dummy_non_dream_body = serde_json::json!({
        "id": "brf_dream_test_id",
        "topology": { "name": "some-other-topology", "version": 1 },
        "payload": { "target_repo": "yg/agentry" },
    })
    .to_string();
    let _: () = conn
        .set(body_key, dummy_non_dream_body.as_str())
        .await
        .expect("SET brief body");

    let len_before = briefs_stream_len(&mut conn).await;

    let verdict = Verdict::new(BriefId("brf_dream_test_id".into()), VerdictKind::Failed);
    let stream_id = "1700000000000-0";
    let done = handle_verdict(&mut conn, &verdict, stream_id).await;
    assert!(done, "prefix-guard path must report Done, not Retry");

    let len_after = briefs_stream_len(&mut conn).await;
    assert_eq!(
        len_after, len_before,
        "prefix guard must NOT dispatch a meta-brief; briefs stream length changed"
    );

    let cursor: Option<String> = conn.get(CURSOR_KEY).await.expect("GET cursor");
    assert_eq!(
        cursor.as_deref(),
        Some(stream_id),
        "cursor must be advanced to the handled stream id"
    );

    let _: () = conn.del(body_key).await.expect("cleanup body");
    let _: () = conn.del(CURSOR_KEY).await.expect("cleanup cursor");
}

/// Prove the missing-body fence: we deliberately do NOT pre-populate
/// `agentry:brief:brf_orphan_test:body`. The brief id does NOT start
/// with `brf_dream_` so the prefix fence does not fire. The listener
/// must observe `None` from `GET ...:body` and refuse to dispatch.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn dream_listener_skips_when_failed_brief_body_missing() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 5);
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut conn).await;

    let body_key = "agentry:brief:brf_orphan_test:body";
    let preexisting: Option<String> = conn.get(body_key).await.expect("GET body");
    assert!(
        preexisting.is_none(),
        "precondition: body key must be absent so we exercise the None arm"
    );

    let len_before = briefs_stream_len(&mut conn).await;

    let verdict = Verdict::new(BriefId("brf_orphan_test".into()), VerdictKind::Failed);
    let stream_id = "1700000000001-0";
    let done = handle_verdict(&mut conn, &verdict, stream_id).await;
    assert!(done, "missing-body guard path must report Done, not Retry");

    let len_after = briefs_stream_len(&mut conn).await;
    assert_eq!(
        len_after, len_before,
        "missing-body guard must NOT dispatch a meta-brief; briefs stream length changed"
    );

    let cursor: Option<String> = conn.get(CURSOR_KEY).await.expect("GET cursor");
    assert_eq!(
        cursor.as_deref(),
        Some(stream_id),
        "cursor must be advanced to the handled stream id"
    );

    let _: () = conn.del(CURSOR_KEY).await.expect("cleanup cursor");
}
