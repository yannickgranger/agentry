//! Real-redis regression for the no-state-orphan sweep (#748, #1964).
//!
//! The pure function `reaper_ports::reap_no_state_orphans` and its
//! in-memory unit tests in `reaper_test.rs` are correct and pass, yet
//! the live daemon — which drives the same function through the real
//! `RedisInventory` + `RedisReaperSink` adapters — must both reap real
//! no-state orphans AND never reap one it has not actually observed
//! unstated for the full threshold window. This test pins both halves
//! of the #1964 contract:
//!
//! 1. **First sighting never reaps.** A body carrying a far-past
//!    client-supplied `submitted_at` (the forged clock that killed
//!    `brf_work_1917_..._v1` 28 seconds after submit) survives the
//!    first sweep: the sweep `SET NX`es the server-side
//!    `:reaper_first_seen` stamp and ages from it, so observed age is 0.
//! 2. **Observed age past threshold reaps.** With the stamp aged past
//!    `NO_STATE_ORPHAN_THRESHOLD_SECONDS`, the sweep deletes the full
//!    residual key-set — body, trace, state_log, walker_claim, and the
//!    stamp itself.
//!
//! It is NOT `#[ignore]`d: when `AGENTRY_REDIS__URL` is absent the test
//! early-returns PASS, keeping CI / reviewer-mechanical / the coder
//! container green; the verifier substrate always provides redis, so
//! that branch is never taken there.

use redis::aio::ConnectionManager;
use redis::AsyncCommands;

fn redis_url() -> Option<String> {
    std::env::var("AGENTRY_REDIS__URL").ok()
}

async fn run_sweep(conn: &ConnectionManager) {
    let mut inv = orchestrator_runtime::reaper_redis::RedisInventory::new(conn.clone());
    let mut sink = orchestrator_runtime::reaper_redis::RedisReaperSink::new(
        conn.clone(),
        std::sync::Arc::new(crate::probe_executor::ProbeExecutor::all_alive()),
    );
    orchestrator_runtime::reaper_ports::reap_no_state_orphans(
        &mut inv,
        &mut sink,
        orchestrator_types::now(),
        orchestrator_runtime::reaper_ports::NO_STATE_ORPHAN_THRESHOLD_SECONDS,
    )
    .await
    .expect("reap sweep should not error");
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

    // Seed ONLY the body key — no :state. The far-past submitted_at is
    // the forged client clock #1964 makes inert: pre-fix it pushed
    // body_age_seconds past NO_STATE_ORPHAN_THRESHOLD_SECONDS and the
    // first sweep ate the brief.
    let body_key = format!("agentry:brief:{id}:body");
    let claim_key = format!("agentry:brief:{id}:walker_claim");
    let stamp_key = format!("agentry:brief:{id}:reaper_first_seen");
    let _: () = conn
        .set(&body_key, r#"{"submitted_at":"2020-01-01T00:00:00Z"}"#)
        .await
        .expect("seed body key");
    let _: () = conn
        .set(&claim_key, "holder-test")
        .await
        .expect("seed walker_claim key");

    // Phase 1: first sighting stamps and does NOT reap.
    run_sweep(&conn).await;
    let body_after_first: Option<String> = conn.get(&body_key).await.expect("read back body");
    let stamp_after_first: Option<i64> = conn.get(&stamp_key).await.expect("read back stamp");

    // Phase 2: age the stamp past the threshold; the next sweep reaps
    // the full residual key-set.
    let aged = orchestrator_types::now().timestamp()
        - (orchestrator_runtime::reaper_ports::NO_STATE_ORPHAN_THRESHOLD_SECONDS as i64)
        - 100;
    let _: () = conn.set(&stamp_key, aged).await.expect("age the stamp");
    run_sweep(&conn).await;
    let body_after_second: Option<String> = conn.get(&body_key).await.expect("read back body");
    let claim_after_second: Option<String> = conn.get(&claim_key).await.expect("read back claim");
    let stamp_after_second: Option<i64> = conn.get(&stamp_key).await.expect("read back stamp");

    // Cleanup BEFORE asserting so a failing assertion never leaves
    // residue in the shared host redis.
    let _: redis::RedisResult<i64> = redis::cmd("DEL")
        .arg(&body_key)
        .arg(format!("agentry:brief:{id}:trace"))
        .arg(format!("agentry:brief:{id}:state"))
        .arg(format!("agentry:brief:{id}:state_log"))
        .arg(&claim_key)
        .arg(&stamp_key)
        .query_async(&mut conn)
        .await;

    assert!(
        body_after_first.is_some(),
        "first sighting must NOT reap: the forged submitted_at clock is inert; \
         the sweep ages from its own :reaper_first_seen stamp (#1964)"
    );
    assert!(
        stamp_after_first.is_some(),
        "first sighting must write the :reaper_first_seen stamp (#1964)"
    );
    assert!(
        body_after_second.is_none(),
        "observed age past threshold must delete the no-state orphan's :body (#748)"
    );
    assert!(
        claim_after_second.is_none(),
        "reap must delete the :walker_claim residue with the body (#1965 residue class)"
    );
    assert!(
        stamp_after_second.is_none(),
        "reap must delete its own :reaper_first_seen stamp with the orphan it aged"
    );
}
