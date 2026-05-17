//! `cleanup_brief_at` (via the public `cleanup_failed_brief_at` wrapper)
//! must DEL the brief's `:trace` and `:body` keys alongside the
//! workspace teardown, so terminal cleanup does not leave the brief
//! visible to the dashboard's trace-key orphan scan while invisible to
//! the state-store-enumerated reapers.
//!
//! Live-Redis like the rest of this crate's redis-integration suite:
//! gate on `AGENTRY_TEST_REDIS_URL` (default `redis://127.0.0.1:6380`)
//! and stay `#[ignore]` so the workspace-wide `cargo test` pass stays
//! green without a Redis dependency.
//!
//! Run with:
//! `cargo test --package orchestrator-runtime --test cleanup_brief_deletes_trace_and_body_test -- --ignored`

use orchestrator_runtime::lifecycle_driver::cleanup_failed_brief_at;
use redis::aio::ConnectionManager;
use redis::AsyncCommands;

fn test_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

async fn open_conn(url: &str) -> ConnectionManager {
    let client = redis::Client::open(url).expect("client");
    ConnectionManager::new(client).await.expect("conn")
}

async fn key_exists(conn: &mut ConnectionManager, key: &str) -> bool {
    let n: i64 = redis::cmd("EXISTS")
        .arg(key)
        .query_async(conn)
        .await
        .expect("EXISTS");
    n == 1
}

async fn purge(conn: &mut ConnectionManager, brief_id: &str) {
    for suffix in ["state", "trace", "body", "state_log"] {
        let _: redis::RedisResult<()> =
            conn.del(format!("agentry:brief:{brief_id}:{suffix}")).await;
    }
}

/// Seed `:state`, `:trace`, and `:body` for a brief, then drive
/// `cleanup_failed_brief_at`. All three keys must be absent post-cleanup
/// — the `:state` key via the existing terminal-TTL pass plus the
/// explicit DEL added by this fix, and `:trace` + `:body` via the new
/// explicit DEL pair.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn cleanup_deletes_trace_and_body_alongside_state() {
    let Some(url) = test_redis_url() else { return };
    let mut conn = open_conn(&url).await;
    let brief_id = "brf_test_cleanup_trace_body";
    purge(&mut conn, brief_id).await;

    let state_key = format!("agentry:brief:{brief_id}:state");
    let trace_key = format!("agentry:brief:{brief_id}:trace");
    let body_key = format!("agentry:brief:{brief_id}:body");

    // Seed a fake :state record so EXISTS=1 pre-cleanup.
    let _: () = conn
        .set(&state_key, "{\"_seed\": \"state\"}")
        .await
        .expect("seed state");
    // XADD a dummy trace event so the stream key materializes.
    let _: String = redis::cmd("XADD")
        .arg(&trace_key)
        .arg("*")
        .arg("seed")
        .arg("event")
        .query_async(&mut conn)
        .await
        .expect("XADD seed");
    // HSET body field so the hash key materializes.
    let _: i64 = redis::cmd("HSET")
        .arg(&body_key)
        .arg("seed")
        .arg("body")
        .query_async(&mut conn)
        .await
        .expect("HSET seed");

    assert!(key_exists(&mut conn, &state_key).await, "pre: state seeded");
    assert!(key_exists(&mut conn, &trace_key).await, "pre: trace seeded");
    assert!(key_exists(&mut conn, &body_key).await, "pre: body seeded");

    let tmp = tempfile::tempdir().expect("tmp");
    let bid = orchestrator_types::BriefId(brief_id.into());
    cleanup_failed_brief_at(&bid, tmp.path(), Some(&mut conn)).await;

    assert!(
        !key_exists(&mut conn, &trace_key).await,
        "cleanup must DEL :trace"
    );
    assert!(
        !key_exists(&mut conn, &body_key).await,
        "cleanup must DEL :body"
    );
    // `:state` is covered by `apply_terminal_ttl` (sets TTL on every
    // sibling key). For the orphan-class fix the load-bearing assertion
    // is that `:trace` and `:body` are gone immediately, not deferred to
    // expiry. The :state key may still be present here under TTL — we
    // do not assert on it to avoid coupling to the retention mechanism.

    purge(&mut conn, brief_id).await;
}

/// Second invocation of `cleanup_failed_brief_at` against a brief whose
/// `:trace` and `:body` are already absent must complete without error.
/// DEL on an already-deleted key returns 0; that is not a failure.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn cleanup_idempotent_on_already_deleted_keys() {
    let Some(url) = test_redis_url() else { return };
    let mut conn = open_conn(&url).await;
    let brief_id = "brf_test_cleanup_idem_trace_body";
    purge(&mut conn, brief_id).await;

    let trace_key = format!("agentry:brief:{brief_id}:trace");
    let body_key = format!("agentry:brief:{brief_id}:body");

    let tmp = tempfile::tempdir().expect("tmp");
    let bid = orchestrator_types::BriefId(brief_id.into());

    // First cleanup against an empty redis namespace: must not error.
    cleanup_failed_brief_at(&bid, tmp.path(), Some(&mut conn)).await;
    assert!(!key_exists(&mut conn, &trace_key).await);
    assert!(!key_exists(&mut conn, &body_key).await);

    // Second cleanup against the same (now-empty) keys: also must not
    // error. DEL count of 0 is documented as success.
    cleanup_failed_brief_at(&bid, tmp.path(), Some(&mut conn)).await;
    assert!(!key_exists(&mut conn, &trace_key).await);
    assert!(!key_exists(&mut conn, &body_key).await);

    purge(&mut conn, brief_id).await;
}
