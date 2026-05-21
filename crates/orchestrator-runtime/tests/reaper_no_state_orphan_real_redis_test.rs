//! Real-redis regression for the no-state-orphan sweep no-op (#748).
//!
//! The pure function `reaper_ports::reap_no_state_orphans` and its
//! in-memory unit tests in `reaper_test.rs` are correct and pass, yet
//! the live daemon — which drives the same function through the real
//! `RedisInventory` + `RedisReaperSink` adapters — reaps zero real
//! no-state orphans. This test pins that real-adapter behavior.
//!
//! It is NOT `#[ignore]`d: the behavior-anchor-verifier runs
//! `cargo test reap_no_state_orphans_deletes_body_only_orphan_real_redis`
//! WITHOUT `--ignored`, so an ignored test would be skipped and read as
//! a vacuous pass. When `AGENTRY_REDIS__URL` is absent the test
//! early-returns PASS, keeping CI / reviewer-mechanical / the coder
//! container green; the verifier substrate always provides redis, so
//! that branch is never taken there.

use redis::aio::ConnectionManager;
use redis::AsyncCommands;

fn redis_url() -> Option<String> {
    std::env::var("AGENTRY_REDIS__URL").ok()
}

#[tokio::test]
async fn reap_no_state_orphans_deletes_body_only_orphan_real_redis() {
    let Some(url) = redis_url() else {
        eprintln!("AGENTRY_REDIS__URL absent; skipping real-redis reaper test");
        return;
    };

    let client = redis::Client::open(url).expect("client");
    let mut conn = ConnectionManager::new(client).await.expect("conn");

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock before unix epoch")
        .as_nanos();
    let id = format!("test_no_state_orphan_{}_{}", std::process::id(), nanos);

    // Seed ONLY the body key — no :state, no :trace, no :state_log. The
    // far-past submitted_at pushes body_age_seconds past
    // NO_STATE_ORPHAN_THRESHOLD_SECONDS; absent :state makes it a
    // no-state orphan; absent :trace forces the body-age fallback path.
    let body_key = format!("agentry:brief:{id}:body");
    let _: () = conn
        .set(&body_key, r#"{"submitted_at":"2020-01-01T00:00:00Z"}"#)
        .await
        .expect("seed body key");

    let mut inv = orchestrator_runtime::reaper_redis::RedisInventory::new(conn.clone());
    let mut sink = orchestrator_runtime::reaper_redis::RedisReaperSink::new(conn.clone());

    orchestrator_runtime::reaper_ports::reap_no_state_orphans(
        &mut inv,
        &mut sink,
        orchestrator_types::now(),
        orchestrator_runtime::reaper_ports::NO_STATE_ORPHAN_THRESHOLD_SECONDS,
    )
    .await
    .expect("reap sweep should not error");

    let body_after: Option<String> = conn.get(&body_key).await.expect("read back body key");

    // Cleanup BEFORE asserting so a failing assertion never leaves
    // residue in the shared host redis.
    let _: redis::RedisResult<i64> = redis::cmd("DEL")
        .arg(format!("agentry:brief:{id}:body"))
        .arg(format!("agentry:brief:{id}:trace"))
        .arg(format!("agentry:brief:{id}:state"))
        .arg(format!("agentry:brief:{id}:state_log"))
        .query_async(&mut conn)
        .await;

    assert!(
        body_after.is_none(),
        "reap_no_state_orphans must delete the no-state orphan's :body (issue #748)"
    );
}
