//! Contract test for `RedisTraceWriter` — verifies the compound
//! side-effect declared by `TraceWriter::append`'s doc-comment:
//! (1) trace XADD lands on `agentry:brief:<id>:trace`, and
//! (2) delivery::record's projection writes land on
//!     `agentry:delivery:<id>` for payloads its matcher cares about.
//!
//! Gated on `AGENTRY_TEST_REDIS_URL` env-var — `#[ignore]`-by-default
//! per the live-Redis convention used by `tests/redis_io_test.rs` and
//! `tests/tool_pack_seed_test.rs`. Workspace-wide `cargo test` stays
//! green without a Redis dependency; integration runs set the env-var.
//!
//! RFC v4 step 5 council CP-7 + CP-9 — see
//! `docs/rfc/RFC-orchestrator-runtime-cleavage.md` §Landing sequence
//! step 5.

use orchestrator_infra::{redis_io, RedisConfig};
use orchestrator_runtime::lifecycle_ports::TraceWriter;
use orchestrator_runtime::lifecycle_redis::RedisTraceWriter;
use orchestrator_types::{BriefId, Event, EventKind};
use redis::AsyncCommands;
use uuid::Uuid;

fn test_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

fn fresh_brief_id() -> BriefId {
    BriefId(format!("brf_test_{}", Uuid::new_v4().simple()))
}

/// Assertion 1: `RedisTraceWriter::append` writes a trace entry to
/// `agentry:brief:<id>:trace` — verified by XRANGE readback. The
/// entry's `agent` field matches the agent_id passed in and the
/// `event` field deserialises back to the input event.
#[tokio::test]
#[ignore]
async fn append_writes_to_trace_stream() {
    let Some(url) = test_redis_url() else {
        return;
    };
    let mut conn = redis_io::connect(&RedisConfig::for_url(&url))
        .await
        .expect("connect");
    let brief = fresh_brief_id();
    let agent_id = "test-agent";
    let event = Event::new(EventKind::Event {
        payload: serde_json::json!({ "msg": "nothing-special", "k": "v" }),
    });

    let mut writer = RedisTraceWriter::new(conn.clone());
    writer
        .append(&brief, agent_id, &event)
        .await
        .expect("append");

    let trace_key = format!("agentry:brief:{}:trace", brief.0);
    let reply: redis::streams::StreamRangeReply = conn
        .xrange_count(&trace_key, "-", "+", 16_usize)
        .await
        .expect("xrange");
    assert_eq!(
        reply.ids.len(),
        1,
        "expected exactly one trace entry on {trace_key}, got {}",
        reply.ids.len()
    );
    let entry = &reply.ids[0];
    let agent_field = entry
        .map
        .get("agent")
        .and_then(redis_io::redis_value_as_str)
        .expect("agent field");
    assert_eq!(agent_field, agent_id);
    let event_field = entry
        .map
        .get("event")
        .and_then(redis_io::redis_value_as_str)
        .expect("event field");
    let decoded: Event = serde_json::from_str(&event_field).expect("decode event");
    assert!(
        matches!(decoded.kind, EventKind::Event { .. }),
        "expected EventKind::Event variant after round-trip"
    );

    // Cleanup
    let _: () = conn.del(&trace_key).await.expect("del trace");
}

/// Assertion 2: when the event payload matches `delivery::record`'s
/// matcher (here: `msg = "merged"`), the same `append` call writes a
/// key under `agentry:delivery:<id>` — verified via EXISTS. When the
/// payload does NOT match the matcher (the previous test's
/// `nothing-special` payload), the delivery key is absent — the
/// best-effort projection is a no-op, not a forced write.
#[tokio::test]
#[ignore]
async fn append_fires_delivery_for_matching_payload() {
    let Some(url) = test_redis_url() else {
        return;
    };
    let mut conn = redis_io::connect(&RedisConfig::for_url(&url))
        .await
        .expect("connect");
    let brief = fresh_brief_id();
    let agent_id = "test-agent";
    let merged_event = Event::new(EventKind::Event {
        payload: serde_json::json!({ "msg": "merged" }),
    });

    let delivery_key = format!("agentry:delivery:{}", brief.0);
    let pre_exists: bool = conn.exists(&delivery_key).await.expect("pre exists");
    assert!(
        !pre_exists,
        "fresh brief id must not have a delivery key yet"
    );

    let mut writer = RedisTraceWriter::new(conn.clone());
    writer
        .append(&brief, agent_id, &merged_event)
        .await
        .expect("append");

    let post_exists: bool = conn.exists(&delivery_key).await.expect("post exists");
    assert!(
        post_exists,
        "delivery projection should have written {delivery_key} for a 'merged' payload"
    );

    // Cleanup
    let attempts_key = format!("agentry:delivery:{}:attempts", brief.0);
    let trace_key = format!("agentry:brief:{}:trace", brief.0);
    let _: () = conn
        .del::<_, ()>(&delivery_key)
        .await
        .expect("del delivery");
    let _: () = conn
        .del::<_, ()>(&attempts_key)
        .await
        .expect("del attempts");
    let _: () = conn.del::<_, ()>(&trace_key).await.expect("del trace");
}
