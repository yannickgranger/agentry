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
use orchestrator_types::lifecycle::{BriefState, BriefStateRecord, Reason};
use orchestrator_types::{now, BriefId, Verdict, VerdictKind};
use redis::AsyncCommands;

const CURSOR_KEY: &str = "agentry:cursor:dreaming-listener";
const TRIGGERS_STREAM: &str = "agentry:dreaming:triggers";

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

async fn triggers_stream_len(conn: &mut redis::aio::ConnectionManager) -> usize {
    let len: usize = redis::cmd("XLEN")
        .arg(TRIGGERS_STREAM)
        .query_async(conn)
        .await
        .unwrap_or(0);
    len
}

/// Read the most-recent entry's `trigger` envelope off the triggers stream
/// and parse it as JSON. Returns `None` when the stream is empty or the
/// entry has no parseable `trigger` field.
async fn last_trigger_envelope(
    conn: &mut redis::aio::ConnectionManager,
) -> Option<serde_json::Value> {
    let reply: redis::Value = redis::cmd("XREVRANGE")
        .arg(TRIGGERS_STREAM)
        .arg("+")
        .arg("-")
        .arg("COUNT")
        .arg(1)
        .query_async(conn)
        .await
        .expect("XREVRANGE");
    if let redis::Value::Array(entries) = reply {
        for entry in entries {
            if let redis::Value::Array(parts) = entry {
                if let Some(redis::Value::Array(fields)) = parts.get(1) {
                    let mut i = 0;
                    while i + 1 < fields.len() {
                        if let (redis::Value::BulkString(name), redis::Value::BulkString(value)) =
                            (&fields[i], &fields[i + 1])
                        {
                            if name == b"trigger" {
                                if let Ok(s) = std::str::from_utf8(value) {
                                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(s) {
                                        return Some(v);
                                    }
                                }
                            }
                        }
                        i += 2;
                    }
                }
            }
        }
    }
    None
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

    let len_before = triggers_stream_len(&mut conn).await;

    let verdict = Verdict::new(BriefId("brf_dream_test_id".into()), VerdictKind::Failed);
    let stream_id = "1700000000000-0";
    let done = handle_verdict(&mut conn, &verdict, stream_id).await;
    assert!(done, "prefix-guard path must report Done, not Retry");

    let len_after = triggers_stream_len(&mut conn).await;
    assert_eq!(
        len_after, len_before,
        "prefix guard must NOT emit a trigger; triggers stream length changed"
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

    let len_before = triggers_stream_len(&mut conn).await;

    let verdict = Verdict::new(BriefId("brf_orphan_test".into()), VerdictKind::Failed);
    let stream_id = "1700000000001-0";
    let done = handle_verdict(&mut conn, &verdict, stream_id).await;
    assert!(done, "missing-body guard path must report Done, not Retry");

    let len_after = triggers_stream_len(&mut conn).await;
    assert_eq!(
        len_after, len_before,
        "missing-body guard must NOT emit a trigger; triggers stream length changed"
    );

    let cursor: Option<String> = conn.get(CURSOR_KEY).await.expect("GET cursor");
    assert_eq!(
        cursor.as_deref(),
        Some(stream_id),
        "cursor must be advanced to the handled stream id"
    );

    let _: () = conn.del(CURSOR_KEY).await.expect("cleanup cursor");
}

/// Plant a non-dream brief body so the dispatch path is reachable when the
/// reason-gate falls through. If the gate fails to fire, the listener would
/// parse this body and XADD a meta-brief — so its presence proves the gate
/// (not Fence 2's missing-body refusal) is what blocks dispatch.
async fn set_non_dream_body(conn: &mut redis::aio::ConnectionManager, brief_id: &str) {
    let body = serde_json::json!({
        "id": brief_id,
        "topology": { "name": "agentry-self-host-v0", "version": 1 },
        "payload": { "target_repo": "yg/agentry" },
    })
    .to_string();
    let key = format!("agentry:brief:{brief_id}:body");
    let _: () = conn.set(&key, body.as_str()).await.expect("SET brief body");
}

/// Write a terminal `Failed` `:state` record carrying `reason`.
async fn set_failed_state(
    conn: &mut redis::aio::ConnectionManager,
    brief_id: &str,
    reason: Reason,
) {
    let record = BriefStateRecord {
        brief_id: BriefId(brief_id.into()),
        state: BriefState::Failed { reason },
        parent_brief_id: None,
        composition_role: None,
        at: now(),
    };
    let raw = serde_json::to_string(&record).expect("serialize BriefStateRecord");
    let key = format!("agentry:brief:{brief_id}:state");
    let _: () = conn.set(&key, raw.as_str()).await.expect("SET brief state");
}

/// Reason-gate (a): an intake-reject terminal `:state` must skip dispatch.
/// The brief body is present and non-dream, so only the reason-gate can
/// prevent the XADD.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn dream_listener_skips_intake_reject_terminal() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 6);
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut conn).await;

    let brief_id = "brf_intake_reject_test";
    set_non_dream_body(&mut conn, brief_id).await;
    set_failed_state(
        &mut conn,
        brief_id,
        Reason::IntakeRejected {
            kind: "TopologyMissingVerifier".into(),
        },
    )
    .await;

    let len_before = triggers_stream_len(&mut conn).await;

    let verdict = Verdict::new(BriefId(brief_id.into()), VerdictKind::Failed);
    let stream_id = "1700000000002-0";
    let done = handle_verdict(&mut conn, &verdict, stream_id).await;
    assert!(done, "reason-gate path must report Done, not Retry");

    let len_after = triggers_stream_len(&mut conn).await;
    assert_eq!(
        len_after, len_before,
        "intake-reject terminal must NOT emit a trigger; triggers stream length changed"
    );

    let cursor: Option<String> = conn.get(CURSOR_KEY).await.expect("GET cursor");
    assert_eq!(
        cursor.as_deref(),
        Some(stream_id),
        "cursor must be advanced to the handled stream id"
    );
}

/// Reason-gate (b): a preflight-smell terminal `:state` must skip dispatch.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn dream_listener_skips_preflight_smell_terminal() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 7);
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut conn).await;

    let brief_id = "brf_preflight_smell_test";
    set_non_dream_body(&mut conn, brief_id).await;
    set_failed_state(&mut conn, brief_id, Reason::PreflightSmell).await;

    let len_before = triggers_stream_len(&mut conn).await;

    let verdict = Verdict::new(BriefId(brief_id.into()), VerdictKind::Failed);
    let stream_id = "1700000000003-0";
    let done = handle_verdict(&mut conn, &verdict, stream_id).await;
    assert!(done, "reason-gate path must report Done, not Retry");

    let len_after = triggers_stream_len(&mut conn).await;
    assert_eq!(
        len_after, len_before,
        "preflight-smell terminal must NOT emit a trigger; triggers stream length changed"
    );

    let cursor: Option<String> = conn.get(CURSOR_KEY).await.expect("GET cursor");
    assert_eq!(cursor.as_deref(), Some(stream_id), "cursor advanced");
}

/// Reason-gate (c): a genuine execution failure (`AcceptanceFailed`) must
/// fall through the gate and emit a `brief_failed` trigger (triggers stream
/// grows).
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn dream_listener_dispatches_on_execution_failure_terminal() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 8);
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut conn).await;

    let brief_id = "brf_exec_failure_test";
    set_non_dream_body(&mut conn, brief_id).await;
    set_failed_state(
        &mut conn,
        brief_id,
        Reason::AcceptanceFailed {
            detail: "ac-verifier rejected".into(),
        },
    )
    .await;

    let len_before = triggers_stream_len(&mut conn).await;

    let verdict = Verdict::new(BriefId(brief_id.into()), VerdictKind::Failed);
    let stream_id = "1700000000004-0";
    let done = handle_verdict(&mut conn, &verdict, stream_id).await;
    assert!(done, "execution-failure path must report Done");

    let len_after = triggers_stream_len(&mut conn).await;
    assert_eq!(
        len_after,
        len_before + 1,
        "execution-failure / absent :state must emit exactly one brief_failed trigger"
    );

    let envelope = last_trigger_envelope(&mut conn)
        .await
        .expect("a brief_failed trigger envelope on the triggers stream");
    assert_eq!(
        envelope.get("trigger").and_then(|v| v.as_str()),
        Some("brief_failed"),
        "emitted envelope inner trigger must be brief_failed"
    );
    assert_eq!(
        envelope.get("failed_brief_id").and_then(|v| v.as_str()),
        Some(brief_id),
        "emitted envelope failed_brief_id must match the failed brief"
    );
}

/// Reason-gate (d): a Failed verdict with NO `:state` key must fail open —
/// fall through to emit (existing behavior preserved). A non-dream body
/// is present so the emit path is reachable.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn dream_listener_fail_open_when_state_absent() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 9);
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut conn).await;

    let brief_id = "brf_no_state_test";
    set_non_dream_body(&mut conn, brief_id).await;

    let state_key = format!("agentry:brief:{brief_id}:state");
    let preexisting: Option<String> = conn.get(&state_key).await.expect("GET state");
    assert!(
        preexisting.is_none(),
        "precondition: :state must be absent so we exercise the fail-open arm"
    );

    let len_before = triggers_stream_len(&mut conn).await;

    let verdict = Verdict::new(BriefId(brief_id.into()), VerdictKind::Failed);
    let stream_id = "1700000000005-0";
    let done = handle_verdict(&mut conn, &verdict, stream_id).await;
    assert!(done, "fail-open path must report Done");

    let len_after = triggers_stream_len(&mut conn).await;
    assert_eq!(
        len_after,
        len_before + 1,
        "execution-failure / absent :state must emit exactly one brief_failed trigger"
    );

    let envelope = last_trigger_envelope(&mut conn)
        .await
        .expect("a brief_failed trigger envelope on the triggers stream");
    assert_eq!(
        envelope.get("trigger").and_then(|v| v.as_str()),
        Some("brief_failed"),
        "emitted envelope inner trigger must be brief_failed"
    );
    assert_eq!(
        envelope.get("failed_brief_id").and_then(|v| v.as_str()),
        Some(brief_id),
        "emitted envelope failed_brief_id must match the failed brief"
    );
}
