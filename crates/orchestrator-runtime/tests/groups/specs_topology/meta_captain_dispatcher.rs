//! Peer tests for `meta_captain_dispatcher` — drives the dispatcher
//! against a live Redis and asserts the v1 routing table:
//!
//! 1. `FleetIdle` XADDs an ops-dispatcher brief onto `agentry:briefs`
//!    (topology `agentry-ops-dispatcher-v0`, payload carries
//!    `idle_seconds_observed`); the cursor advances. (#692 Slice A)
//! 2. `RoutineTick` / `GateViolation` land one entry on
//!    `agentry:dreaming:dispatcher:log` with an empty `crew` array.
//! 3. `BriefFailed` arriving on this stream does NOT crash the
//!    dispatcher — it is logged-and-skipped per the routing split with
//!    `dream_listener`.
//!
//! Live-Redis: gates on `AGENTRY_TEST_REDIS_URL` and is `#[ignore]` so
//! the workspace-wide `cargo test` pass stays green without a Redis
//! dependency. Each test pins itself to its own logical DB index.

use ed25519_dalek::SigningKey;
use orchestrator_infra::redis_io::connect;
use orchestrator_infra::RedisConfig;
use orchestrator_runtime::meta_captain_dispatcher::{
    dispatcher_boot_gate, parse_trigger, route_trigger, run_meta_captain_dispatcher,
    synthesize_captain_mission_brief, synthesize_meta_brief, synthesize_ops_dispatcher_brief,
};
use orchestrator_types::Brief;
use rand_core::OsRng;
use redis::AsyncCommands;
use std::time::Duration;

const TRIGGERS_STREAM: &str = "agentry:dreaming:triggers";
const CURSOR_KEY: &str = "agentry:dreaming:triggers:cursor";
const DISPATCHER_LOG_STREAM: &str = "agentry:dreaming:dispatcher:log";
const BRIEFS_STREAM: &str = "agentry:briefs";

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

fn fresh_signing_key() -> SigningKey {
    SigningKey::generate(&mut OsRng)
}

async fn flushdb(conn: &mut redis::aio::ConnectionManager) {
    let _: redis::Value = redis::cmd("FLUSHDB")
        .query_async(conn)
        .await
        .expect("FLUSHDB");
}

async fn xadd_trigger(conn: &mut redis::aio::ConnectionManager, variant: &str) -> String {
    let body = serde_json::json!({
        "trigger": variant,
        "at": "2026-05-19T12:00:00Z",
    })
    .to_string();
    redis::cmd("XADD")
        .arg(TRIGGERS_STREAM)
        .arg("*")
        .arg(&[("trigger", body.as_str())])
        .query_async::<String>(conn)
        .await
        .expect("XADD trigger")
}

async fn xlen(conn: &mut redis::aio::ConnectionManager, key: &str) -> i64 {
    redis::cmd("XLEN")
        .arg(key)
        .query_async::<i64>(conn)
        .await
        .unwrap_or(0)
}

async fn wait_for_xlen_at_least(
    conn: &mut redis::aio::ConnectionManager,
    key: &str,
    n: i64,
    deadline: Duration,
) -> i64 {
    let started = std::time::Instant::now();
    let mut last_id = "0-0".to_string();
    let mut observed: i64 = 0;
    loop {
        let elapsed = started.elapsed();
        if elapsed >= deadline {
            return observed;
        }
        let remaining_ms = ((deadline - elapsed).as_millis() as u64).max(100);
        let reply: redis::Value = redis::cmd("XREAD")
            .arg("COUNT")
            .arg("1")
            .arg("BLOCK")
            .arg(remaining_ms)
            .arg("STREAMS")
            .arg(key)
            .arg(&last_id)
            .query_async(conn)
            .await
            .unwrap_or(redis::Value::Nil);
        if let redis::Value::Array(streams) = reply {
            for stream in streams {
                if let redis::Value::Array(stream_parts) = stream {
                    if let Some(redis::Value::Array(entries)) = stream_parts.into_iter().nth(1) {
                        for entry in entries {
                            if let redis::Value::Array(entry_parts) = entry {
                                if let Some(redis::Value::BulkString(id_bytes)) =
                                    entry_parts.first()
                                {
                                    if let Ok(id) = std::str::from_utf8(id_bytes) {
                                        last_id = id.to_string();
                                    }
                                }
                                observed += 1;
                                if observed >= n {
                                    return observed;
                                }
                            }
                        }
                    }
                }
            }
        }
        // Nil/empty → BLOCK timed out; loop if deadline not elapsed
    }
}

async fn read_latest_dispatcher_log_entry(
    conn: &mut redis::aio::ConnectionManager,
) -> Option<serde_json::Value> {
    let reply: redis::Value = redis::cmd("XREVRANGE")
        .arg(DISPATCHER_LOG_STREAM)
        .arg("+")
        .arg("-")
        .arg("COUNT")
        .arg(1)
        .query_async(conn)
        .await
        .ok()?;
    let redis::Value::Array(entries) = reply else {
        return None;
    };
    let parts = entries.into_iter().next()?;
    let redis::Value::Array(parts) = parts else {
        return None;
    };
    let fields = parts.into_iter().nth(1)?;
    let redis::Value::Array(fields) = fields else {
        return None;
    };
    let mut body: Option<String> = None;
    let mut i = 0;
    while i + 1 < fields.len() {
        if let (redis::Value::BulkString(name), redis::Value::BulkString(value)) =
            (&fields[i], &fields[i + 1])
        {
            if name == b"entry" {
                body = std::str::from_utf8(value).ok().map(str::to_string);
            }
        }
        i += 2;
    }
    serde_json::from_str(&body?).ok()
}

/// XRANGE `agentry:briefs` and deserialize each entry's `brief` field into
/// a [`Brief`]. Mirrors the reader in `dream_listener_test` so the dispatcher
/// routing arm can be asserted against the same stream the listener writes.
async fn read_briefs_stream(conn: &mut redis::aio::ConnectionManager) -> Vec<Brief> {
    let reply: redis::Value = redis::cmd("XRANGE")
        .arg(BRIEFS_STREAM)
        .arg("-")
        .arg("+")
        .query_async(conn)
        .await
        .expect("XRANGE briefs");
    let mut out = Vec::new();
    if let redis::Value::Array(entries) = reply {
        for entry in entries {
            if let redis::Value::Array(parts) = entry {
                if let Some(redis::Value::Array(fields)) = parts.get(1) {
                    let mut i = 0;
                    while i + 1 < fields.len() {
                        if let (redis::Value::BulkString(name), redis::Value::BulkString(value)) =
                            (&fields[i], &fields[i + 1])
                        {
                            if name == b"brief" {
                                if let Ok(s) = std::str::from_utf8(value) {
                                    if let Ok(b) = serde_json::from_str::<Brief>(s) {
                                        out.push(b);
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
    out
}

/// FleetIdle routes to an ops-dispatcher brief on `agentry:briefs` (#692 Slice A).
/// The brief's topology is `agentry-ops-dispatcher-v0` and its payload carries
/// `idle_seconds_observed` extracted from the trigger envelope.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn dispatcher_consumes_fleet_idle_and_dispatches_ops_dispatcher_brief() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 8);
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut conn).await;

    // Include idle_seconds_observed in the envelope so the brief payload is populated.
    let body = serde_json::json!({
        "trigger": "fleet_idle",
        "at": "2026-06-08T12:00:00Z",
        "idle_seconds_observed": 600u64,
    })
    .to_string();
    redis::cmd("XADD")
        .arg(TRIGGERS_STREAM)
        .arg("*")
        .arg(&[("trigger", body.as_str())])
        .query_async::<String>(&mut conn)
        .await
        .expect("XADD fleet_idle trigger");

    let dispatcher_conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let dispatcher = tokio::spawn(run_meta_captain_dispatcher(
        dispatcher_conn,
        fresh_signing_key(),
    ));

    let len = wait_for_xlen_at_least(&mut conn, BRIEFS_STREAM, 1, Duration::from_secs(8)).await;
    let cursor = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let c: Option<String> = conn.get(CURSOR_KEY).await.expect("GET cursor");
            if let Some(val) = c.filter(|v| v != "0-0") {
                return val;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("cursor must advance past the bootstrap value within 2 s"));
    dispatcher.abort();

    assert!(
        len >= 1,
        "FleetIdle must XADD at least one ops-dispatcher brief onto agentry:briefs (xlen={len})"
    );

    let briefs = read_briefs_stream(&mut conn).await;
    assert_eq!(
        briefs.len(),
        1,
        "exactly one ops-dispatcher brief on the stream"
    );
    let b = &briefs[0];
    assert_eq!(
        b.topology.name, "agentry-ops-dispatcher-v0",
        "FleetIdle brief must target the ops-dispatcher topology"
    );
    assert!(
        b.id.0.starts_with("brf_ops_disp_"),
        "ops-dispatcher brief id must carry the brf_ops_disp_ prefix, got {}",
        b.id.0
    );
    assert_eq!(
        b.payload
            .get("idle_seconds_observed")
            .and_then(|v| v.as_u64()),
        Some(600),
        "ops-dispatcher brief payload must carry idle_seconds_observed"
    );

    assert_ne!(
        cursor.as_str(),
        "0-0",
        "cursor must advance past the bootstrap value"
    );

    let _: redis::Value = redis::cmd("DEL")
        .arg(TRIGGERS_STREAM)
        .arg(CURSOR_KEY)
        .arg(BRIEFS_STREAM)
        .query_async(&mut conn)
        .await
        .expect("DEL post-test");
}

/// `RoutineTick` still routes to the empty-crew dispatcher log (unchanged arm).
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn dispatcher_consumes_routine_tick_and_logs_empty_crew() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 11);
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut conn).await;

    let _ = xadd_trigger(&mut conn, "routine_tick").await;

    let dispatcher_conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let dispatcher = tokio::spawn(run_meta_captain_dispatcher(
        dispatcher_conn,
        fresh_signing_key(),
    ));

    let len =
        wait_for_xlen_at_least(&mut conn, DISPATCHER_LOG_STREAM, 1, Duration::from_secs(8)).await;
    dispatcher.abort();

    assert!(
        len >= 1,
        "RoutineTick must log at least one empty-crew dispatch (xlen={len})"
    );

    let entry = read_latest_dispatcher_log_entry(&mut conn)
        .await
        .expect("latest dispatcher:log entry decodes as JSON");
    assert_eq!(
        entry.get("trigger").and_then(|v| v.as_str()),
        Some("routine_tick"),
        "dispatcher:log entry must carry the trigger variant name"
    );
    let crew = entry.get("crew").expect("entry has crew field");
    assert!(
        crew.as_array().is_some_and(|v| v.is_empty()),
        "empty-crew arm must carry an empty crew array, got {crew}"
    );

    let _: redis::Value = redis::cmd("DEL")
        .arg(TRIGGERS_STREAM)
        .arg(CURSOR_KEY)
        .arg(DISPATCHER_LOG_STREAM)
        .query_async(&mut conn)
        .await
        .expect("DEL post-test");
}

/// Pure-function test for `synthesize_ops_dispatcher_brief` — no Redis.
/// Asserts the brief shape: ops-dispatcher topology, `brf_ops_disp_` id
/// prefix, payload carries `idle_seconds_observed`.
#[test]
fn synthesize_ops_dispatcher_brief_composes_correct_brief() {
    let brief = synthesize_ops_dispatcher_brief(600);

    assert_eq!(brief.topology.name, "agentry-ops-dispatcher-v0");
    assert!(
        brief.id.0.starts_with("brf_ops_disp_"),
        "ops-dispatcher brief id must carry the brf_ops_disp_ prefix, got {}",
        brief.id.0
    );
    assert_eq!(
        brief
            .payload
            .get("idle_seconds_observed")
            .and_then(|v| v.as_u64()),
        Some(600),
        "ops-dispatcher brief payload must carry idle_seconds_observed"
    );
}

/// `BriefFailed` arriving WITHOUT the `failed_brief_id` envelope field hits
/// the dispatcher's missing-field guard: the `BriefFailed` arm logs a warning
/// and returns early (no meta-brief composed, nothing XADDed onto
/// `agentry:briefs`), while the cursor still advances past the entry. Asserts
/// both the cursor advance and that the `agentry:briefs` stream length is
/// unchanged (the guard prevented composition).
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn dispatcher_skips_brief_failed_with_missing_envelope_field() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 9);
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut conn).await;

    // The envelope produced by `xadd_trigger` has no `failed_brief_id`.
    let _ = xadd_trigger(&mut conn, "brief_failed").await;

    let briefs_len_before = xlen(&mut conn, BRIEFS_STREAM).await;

    let dispatcher_conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let dispatcher = tokio::spawn(run_meta_captain_dispatcher(
        dispatcher_conn,
        fresh_signing_key(),
    ));

    // The missing-field guard returns early without XADDing onto
    // agentry:briefs, so wait on the cursor advancing rather than any
    // stream growing.
    let cursor: Option<String> = tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            let c: Option<String> = conn.get(CURSOR_KEY).await.expect("GET cursor");
            if c.as_deref().is_some_and(|v| v != "0-0") {
                return c;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .ok()
    .flatten();
    dispatcher.abort();

    assert!(
        cursor.is_some(),
        "dispatcher must advance the cursor past the BriefFailed entry even though the missing-field guard returns early"
    );

    let briefs_len_after = xlen(&mut conn, BRIEFS_STREAM).await;
    assert_eq!(
        briefs_len_after, briefs_len_before,
        "missing-field guard must prevent composition: agentry:briefs length must be unchanged"
    );

    let _: redis::Value = redis::cmd("DEL")
        .arg(TRIGGERS_STREAM)
        .arg(CURSOR_KEY)
        .arg(DISPATCHER_LOG_STREAM)
        .query_async(&mut conn)
        .await
        .expect("DEL post-test");
}

/// (a) Pure-function test for the moved composer — no Redis. Proves the
/// `dream_listener` -> dispatcher move preserved the synthetic brief shape:
/// dream topology, `brf_dream_` id prefix, evidence + target_repo payload.
#[test]
fn synthesize_meta_brief_composes_dream_brief() {
    let brief = synthesize_meta_brief(
        "brf_x",
        Some(serde_json::Value::String("yg/agentry".into())),
    );

    assert_eq!(brief.topology.name, "agentry-self-dream-v0");
    assert!(
        brief.id.0.starts_with("brf_dream_"),
        "synthetic id must carry the dream prefix, got {}",
        brief.id.0
    );
    assert_eq!(
        brief
            .payload
            .get("evidence")
            .and_then(|e| e.get("failed_brief_id"))
            .and_then(|v| v.as_str()),
        Some("brf_x")
    );
    assert_eq!(
        brief.payload.get("target_repo"),
        Some(&serde_json::Value::String("yg/agentry".into()))
    );
}

/// (b) Routing test for the live `BriefFailed` arm: it reads
/// `failed_brief_id` / `target_repo` from the trigger envelope, composes a
/// meta-brief, and XADDs it onto `agentry:briefs`. Post the S2b-2 cutover the
/// dispatcher owns this dispatch tail; the `dream_listener` only relays the
/// `brief_failed` trigger and no longer XADDs `agentry:briefs`.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn dispatcher_routes_brief_failed_onto_briefs_stream() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 10);
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut conn).await;

    let envelope = serde_json::json!({
        "trigger": "brief_failed",
        "failed_brief_id": "brf_x",
        "target_repo": "yg/agentry",
    });
    let trigger = parse_trigger(&envelope.to_string()).expect("parse brief_failed trigger");

    let len_before = xlen(&mut conn, BRIEFS_STREAM).await;
    route_trigger(&mut conn, &trigger, &envelope, "1700000000000-0").await;
    let len_after = xlen(&mut conn, BRIEFS_STREAM).await;

    assert_eq!(
        len_after,
        len_before + 1,
        "BriefFailed routing must XADD exactly one brief onto agentry:briefs"
    );

    let briefs = read_briefs_stream(&mut conn).await;
    assert_eq!(briefs.len(), 1, "exactly one synthetic brief on the stream");
    let b = &briefs[0];
    assert_eq!(b.topology.name, "agentry-self-dream-v0");
    assert_eq!(
        b.payload
            .get("evidence")
            .and_then(|e| e.get("failed_brief_id"))
            .and_then(|v| v.as_str()),
        Some("brf_x")
    );

    let _: redis::Value = redis::cmd("DEL")
        .arg(BRIEFS_STREAM)
        .query_async(&mut conn)
        .await
        .expect("DEL post-test");
}

/// Pure-function test for `synthesize_captain_mission_brief` — no Redis.
/// Asserts the brief shape: captain-mission topology, `brf_captain_mission_`
/// id prefix, payload carries `captain_instance`, `target_repo`, and
/// `base_branch` (canonical default when caller passes `None`).
/// Composer purity is asserted structurally: the function takes no
/// `ConnectionManager` parameter and is non-`async`.
#[test]
fn synthesize_captain_mission_brief_composes_correct_brief() {
    let brief = synthesize_captain_mission_brief(
        "captain-1",
        Some(serde_json::Value::String("yg/agentry".into())),
        None,
    );

    assert_eq!(brief.topology.name, "agentry-captain-mission-v0");
    assert!(
        brief.id.0.starts_with("brf_captain_mission_"),
        "captain-mission brief id must carry the brf_captain_mission_ prefix, got {}",
        brief.id.0
    );
    assert_eq!(
        brief
            .payload
            .get("captain_instance")
            .and_then(|v| v.as_str()),
        Some("captain-1"),
        "captain-mission brief payload must carry captain_instance from the envelope"
    );
    assert_eq!(
        brief.payload.get("target_repo"),
        Some(&serde_json::Value::String("yg/agentry".into())),
        "captain-mission brief payload must carry target_repo from the envelope"
    );
    assert_eq!(
        brief.payload.get("base_branch").and_then(|v| v.as_str()),
        Some("develop"),
        "captain-mission brief payload must carry base_branch with the canonical default"
    );
}

// ── dispatcher_boot_gate — pure-function tests (no Redis) ────────────────────

/// Neither dreaming nor mission enabled: dispatcher must not be spawned.
#[test]
fn boot_gate_neither_enabled_returns_none() {
    assert!(
        dispatcher_boot_gate(false, false).is_none(),
        "dispatcher_boot_gate(false, false) must return None"
    );
}

/// dreaming only: dispatcher spawns and the label names the dreaming gate.
#[test]
fn boot_gate_dreaming_only_returns_dreaming_label() {
    assert_eq!(
        dispatcher_boot_gate(true, false),
        Some("dreaming"),
        "dispatcher_boot_gate(true, false) must return Some(\"dreaming\")"
    );
}

/// mission only: dispatcher spawns and the label names the mission gate.
#[test]
fn boot_gate_mission_only_returns_mission_label() {
    assert_eq!(
        dispatcher_boot_gate(false, true),
        Some("mission"),
        "dispatcher_boot_gate(false, true) must return Some(\"mission\")"
    );
}

/// Both enabled: dispatcher spawns exactly once and the label names both gates.
/// The Option return ensures one spawn even when both flags are set — two calls
/// to a boolean predicate would allow a double-spawn; the label being a single
/// &str from a single call makes that structurally impossible.
#[test]
fn boot_gate_both_enabled_returns_combined_label() {
    assert_eq!(
        dispatcher_boot_gate(true, true),
        Some("dreaming+mission"),
        "dispatcher_boot_gate(true, true) must return Some(\"dreaming+mission\")"
    );
}

/// `CaptainTick` routes to a captain-mission brief on `agentry:briefs`;
/// topology is `agentry-captain-mission-v0`; payload carries
/// `captain_instance` and `target_repo` from the trigger envelope.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn dispatcher_routes_captain_tick_onto_briefs_stream() {
    let Some(base) = base_redis_url() else { return };
    let url = url_for_db(&base, 12);
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    flushdb(&mut conn).await;

    let envelope = serde_json::json!({
        "trigger": "captain_tick",
        "captain_instance": "captain-1",
        "target_repo": "yg/agentry",
    });
    let trigger = parse_trigger(&envelope.to_string()).expect("parse captain_tick trigger");

    let len_before = xlen(&mut conn, BRIEFS_STREAM).await;
    route_trigger(&mut conn, &trigger, &envelope, "1700000000000-0").await;
    let len_after = xlen(&mut conn, BRIEFS_STREAM).await;

    assert_eq!(
        len_after,
        len_before + 1,
        "CaptainTick routing must XADD exactly one brief onto agentry:briefs"
    );

    let briefs = read_briefs_stream(&mut conn).await;
    assert_eq!(
        briefs.len(),
        1,
        "exactly one captain-mission brief on the stream"
    );
    let b = &briefs[0];
    assert_eq!(b.topology.name, "agentry-captain-mission-v0");
    assert_eq!(
        b.payload.get("captain_instance").and_then(|v| v.as_str()),
        Some("captain-1"),
        "captain-mission brief payload must carry captain_instance from the envelope"
    );
    assert_eq!(
        b.payload.get("target_repo"),
        Some(&serde_json::Value::String("yg/agentry".into())),
        "captain-mission brief payload must carry target_repo from the envelope"
    );
    assert_eq!(
        b.payload.get("base_branch").and_then(|v| v.as_str()),
        Some("develop"),
        "captain-mission brief payload must carry base_branch with the canonical default when envelope omits it"
    );

    let _: redis::Value = redis::cmd("DEL")
        .arg(BRIEFS_STREAM)
        .query_async(&mut conn)
        .await
        .expect("DEL post-test");
}
