//! Real-redis integration tests for the throttle-discount window derivation
//! (INV-brief_lifecycle-throttle-discount).
//!
//! Drives the window semantics through `RedisInventory::throttled_seconds`
//! against the test Redis instance, covering:
//!   1. open-on-rejected      — a window opens when a rejection event appears on
//!                              the trace stream
//!   2. close-on-next-allowed — the window closes when the next allowed signal
//!                              arrives; `now` does not inflate the closed window
//!   3. reset-timestamp upper bound — an unclosed window is bounded by the
//!                              event's `resetsAt` timestamp, not by `now`
//!
//! The mock-backed tests in `reaper_throttle_discount.rs` cover the consumption
//! contract (the discount is subtracted from elapsed before the orphan predicate).
//! These tests cover the derivation contract: given trace-stream entries in
//! the correct wire format, `RedisInventory::throttled_seconds` returns the
//! expected discount for each window-semantic case.
//!
//! Connection endpoint is env-injected (`AGENTRY_REDIS__URL`); tests return
//! PASS trivially when the variable is absent, keeping CI and
//! reviewer-mechanical green.  The verifier substrate always provides Redis
//! so that branch is never taken there.
//!
//! Event-driven assertions, no sleep/poll loops: each test writes events
//! synchronously via XADD, then calls `throttled_seconds` once and asserts
//! the result.  Cleanup happens before the assertion so a failing assert
//! never leaves residue in the shared host Redis.

use chrono::{DateTime, TimeZone, Utc};
use orchestrator_runtime::reaper_ports::BriefInventory;
use orchestrator_runtime::reaper_redis::RedisInventory;
use orchestrator_types::BriefId;
use redis::aio::ConnectionManager;

fn redis_url() -> Option<String> {
    std::env::var("AGENTRY_REDIS__URL").ok()
}

fn ts(secs: i64) -> DateTime<Utc> {
    Utc.timestamp_opt(secs, 0).single().expect("ts")
}

/// Build the wire-format JSON for a `rate_limit_event` trace-stream entry.
/// `status` is `"rejected"` or `"allowed"`.  `resets_at` is included only
/// when `Some`; absent for "allowed" events and unconstrained rejections.
fn throttle_event_json(
    at: DateTime<Utc>,
    status: &str,
    resets_at: Option<DateTime<Utc>>,
) -> String {
    let mut info = serde_json::json!({ "status": status });
    if let Some(r) = resets_at {
        info["resetsAt"] = serde_json::json!(r.to_rfc3339());
    }
    serde_json::json!({
        "at": at,
        "type": "event",
        "payload": {
            "claude": {
                "type": "rate_limit_event",
                "rate_limit_info": info
            }
        }
    })
    .to_string()
}

/// Write one event to `trace_key` via XADD.  Stream entry ID is
/// auto-generated (`*`) so entries are ordered by insertion time.
async fn xadd_event(conn: &mut ConnectionManager, trace_key: &str, event_json: &str) {
    let _: String = redis::cmd("XADD")
        .arg(trace_key)
        .arg("*")
        .arg("agent")
        .arg("test-agent")
        .arg("event")
        .arg(event_json)
        .query_async(conn)
        .await
        .expect("XADD event");
}

/// Remove `trace_key` so a failing assertion never leaves residue.  Idempotent.
async fn cleanup(conn: &mut ConnectionManager, trace_key: &str) {
    let _: redis::RedisResult<i64> = redis::cmd("DEL")
        .arg(trace_key)
        .query_async(conn)
        .await;
}

// ---------------------------------------------------------------------------
// 1. open-on-rejected
// ---------------------------------------------------------------------------

/// A single unmatched rejected event opens a window that remains open until
/// `now`.  `throttled_seconds(since=epoch-0, now=T0+100)` must return 100s.
#[tokio::test]
async fn throttle_window_opens_on_rejected_real_redis() {
    let Some(url) = redis_url() else {
        eprintln!(
            "AGENTRY_REDIS__URL absent; skipping throttle-window open-on-rejected real-redis test"
        );
        return;
    };
    let client = redis::Client::open(url).expect("redis client");
    let mut conn = ConnectionManager::new(client).await.expect("redis conn");

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock before unix epoch")
        .as_nanos();
    let id = format!(
        "test_thr_open_{}_{}",
        std::process::id(),
        nanos
    );
    let trace_key = format!("agentry:brief:{id}:trace");

    let t0 = ts(1_000_000); // well-defined epoch anchor
    let now = ts(1_000_100); // 100s after t0
    let since = ts(0); // picks up all stream entries (since_ms=0 → XRANGE 0-0 +)

    xadd_event(
        &mut conn,
        &trace_key,
        &throttle_event_json(t0, "rejected", None),
    )
    .await;

    let mut inv = RedisInventory::new(conn.clone());
    let brief_id = BriefId(id.clone());
    let discount = inv
        .throttled_seconds(&brief_id, since, now)
        .await
        .expect("throttled_seconds must not error");

    cleanup(&mut conn, &trace_key).await;

    assert_eq!(
        discount, 100,
        "open-on-rejected: single unclosed rejection window bounded by now must yield \
         (now − t0) = 100s; got {discount}s"
    );
}

// ---------------------------------------------------------------------------
// 2. close-on-next-allowed
// ---------------------------------------------------------------------------

/// A rejected event followed by an allowed event closes the window at the
/// allowed timestamp.  `now` must not inflate the closed window.
/// `throttled_seconds(since=epoch-0, now=T0+1000)` must return 300s
/// (T0+300 − T0), not 1000s.
#[tokio::test]
async fn throttle_window_closes_on_next_allowed_real_redis() {
    let Some(url) = redis_url() else {
        eprintln!(
            "AGENTRY_REDIS__URL absent; skipping throttle-window close-on-next-allowed real-redis test"
        );
        return;
    };
    let client = redis::Client::open(url).expect("redis client");
    let mut conn = ConnectionManager::new(client).await.expect("redis conn");

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock before unix epoch")
        .as_nanos();
    let id = format!(
        "test_thr_close_{}_{}",
        std::process::id(),
        nanos
    );
    let trace_key = format!("agentry:brief:{id}:trace");

    let t0 = ts(1_000_000);
    let t_allowed = ts(1_000_300); // 300s after t0
    let now = ts(1_001_000); // 1000s after t0 — must not inflate closed window
    let since = ts(0);

    // Write in insertion order: rejected → allowed.  XRANGE preserves order.
    xadd_event(
        &mut conn,
        &trace_key,
        &throttle_event_json(t0, "rejected", None),
    )
    .await;
    xadd_event(
        &mut conn,
        &trace_key,
        &throttle_event_json(t_allowed, "allowed", None),
    )
    .await;

    let mut inv = RedisInventory::new(conn.clone());
    let brief_id = BriefId(id.clone());
    let discount = inv
        .throttled_seconds(&brief_id, since, now)
        .await
        .expect("throttled_seconds must not error");

    cleanup(&mut conn, &trace_key).await;

    assert_eq!(
        discount, 300,
        "close-on-next-allowed: window from t0 to t_allowed = 300s; \
         now=1000s must not inflate a closed window; got {discount}s"
    );
}

// ---------------------------------------------------------------------------
// 3. reset-timestamp upper bound (unclosed window)
// ---------------------------------------------------------------------------

/// An unclosed rejection window with a `resetsAt` timestamp in the past
/// relative to `now` is bounded at `resetsAt`, not at `now`.
/// `throttled_seconds(since=epoch-0, now=T0+3600)` must return 60s
/// (resetsAt=T0+60), not 3600s — the no-immortal-brief invariant.
#[tokio::test]
async fn throttle_window_reset_timestamp_upper_bound_real_redis() {
    let Some(url) = redis_url() else {
        eprintln!(
            "AGENTRY_REDIS__URL absent; skipping throttle-window reset-timestamp upper-bound real-redis test"
        );
        return;
    };
    let client = redis::Client::open(url).expect("redis client");
    let mut conn = ConnectionManager::new(client).await.expect("redis conn");

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock before unix epoch")
        .as_nanos();
    let id = format!(
        "test_thr_reset_{}_{}",
        std::process::id(),
        nanos
    );
    let trace_key = format!("agentry:brief:{id}:trace");

    let t0 = ts(1_000_000);
    let resets_at = ts(1_000_060); // 60s after t0
    let now = ts(1_003_600); // 3600s after t0 — far beyond resetsAt
    let since = ts(0);

    xadd_event(
        &mut conn,
        &trace_key,
        &throttle_event_json(t0, "rejected", Some(resets_at)),
    )
    .await;

    let mut inv = RedisInventory::new(conn.clone());
    let brief_id = BriefId(id.clone());
    let discount = inv
        .throttled_seconds(&brief_id, since, now)
        .await
        .expect("throttled_seconds must not error");

    cleanup(&mut conn, &trace_key).await;

    assert_eq!(
        discount, 60,
        "reset-timestamp upper bound: unclosed window must be capped by resetsAt=60s, \
         not by now=3600s; got {discount}s"
    );
}
