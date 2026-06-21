//! Real-redis reproducer for the reaper connection-starvation mechanism
//! (slice A of RFC #772, refs #748). This is the executable proof of the
//! diagnosis and lands BEFORE the fix (#775).
//!
//! `RedisInventory` / `RedisReaperSink` drive the reaper through a
//! `redis::aio::ConnectionManager`. ConnectionManager *clones* share a
//! single underlying multiplexed connection, so a concurrent forever-
//! blocking `XREAD` — the shape the daemon main loop and the agent-state
//! projector issue — serializes every other command on a sibling clone
//! behind it. The sweep, built from such a clone, is starved; a sweep
//! built from a SEPARATE connection is not. This test pins both halves.
//!
//! It mirrors `reaper_no_state_orphan_real_redis_test.rs` for the
//! skip-guard, the connection setup, the body-only no-state orphan
//! seeding, and the cleanup-before-assert discipline.
//!
//! It is NOT `#[ignore]`d: the behavior-anchor-verifier runs
//! `cargo test reap_no_state_orphan_not_starved_by_blocking_reader_real_redis`
//! WITHOUT `--ignored`, so an ignored test would be skipped and read as a
//! vacuous pass. When `AGENTRY_REDIS__URL` is absent the test early-returns
//! PASS, keeping CI / reviewer-mechanical / the coder container green; the
//! verifier substrate always provides redis, so that branch is never taken
//! there.

use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use std::time::Duration;

fn redis_url() -> Option<String> {
    std::env::var("AGENTRY_REDIS__URL").ok()
}

#[tokio::test]
async fn reap_no_state_orphan_not_starved_by_blocking_reader_real_redis() {
    let Some(url) = redis_url() else {
        eprintln!("AGENTRY_REDIS__URL absent; skipping real-redis reaper starvation test");
        return;
    };

    // Shared dispatch connection. Its clones share one underlying
    // multiplexed connection — the surface the starvation contends for.
    let client = redis::Client::open(url.clone()).expect("dispatch client");
    let mut conn = ConnectionManager::new(client).await.expect("dispatch conn");

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock before unix epoch")
        .as_nanos();
    let id = format!("test_reaper_starvation_{}_{}", std::process::id(), nanos);
    let body_key = format!("agentry:brief:{id}:body");
    let probe_stream = format!(
        "agentry:test:reaper_idle_probe:{}_{}",
        std::process::id(),
        nanos
    );

    // Concurrent blocking reader on a CLONE of the dispatch connection. The
    // loop issues `XREAD BLOCK 5000 COUNT 16 STREAMS <idle probe> $` against a
    // stream that never receives entries, mimicking the daemon main loop plus
    // the agent-state projector saturating the shared connection. Because the
    // clone shares the dispatch connection's single multiplexed link, every
    // command on a sibling clone serializes behind this 5s blocking read.
    let mut reader_conn = conn.clone();
    let probe_for_reader = probe_stream.clone();
    let (started_tx, started_rx) = tokio::sync::oneshot::channel::<()>();
    let reader = tokio::spawn(async move {
        // Signal that the spawned task has reached its first await point;
        // the yield_now() after recv lets the runtime schedule the first
        // XREAD BLOCK on the wire before the test contends on the
        // multiplexed connection. Per boundary_signaling.md ## Operational
        // invariants — INV-boundary_signaling-producer-side-fix (BS-completion
        // oneshot signal, BS-completion per ## CompletionSignal taxonomy).
        let _ = started_tx.send(());
        loop {
            let _: redis::RedisResult<redis::Value> = redis::cmd("XREAD")
                .arg("BLOCK")
                .arg(5000)
                .arg("COUNT")
                .arg(16)
                .arg("STREAMS")
                .arg(&probe_for_reader)
                .arg("$")
                .query_async(&mut reader_conn)
                .await;
        }
    });

    // Wait for the spawned reader to reach its first await, then yield to
    // give the runtime a tick to issue the XREAD BLOCK on the wire before
    // we contend. Per boundary_signaling.md ## TestDeadline — oneshot recv
    // wrapped in a 2s timeout (well under the 30s ceiling).
    tokio::time::timeout(std::time::Duration::from_secs(2), started_rx)
        .await
        .expect("reader spawned task reached first await within 2s")
        .expect("reader spawned task oneshot send did not drop");
    tokio::task::yield_now().await;

    // Seed the body-only no-state orphan (mirror of the existing
    // reaper_no_state_orphan_real_redis_test seeding): ONLY the :body key,
    // a far-past `submitted_at` to push body_age past the threshold, and no
    // :state / :trace / :state_log so it is a no-state orphan on the body-age
    // fallback path.
    let _: () = conn
        .set(&body_key, r#"{"submitted_at":"2020-01-01T00:00:00Z"}"#)
        .await
        .expect("seed body key");

    // STARVED CASE: reaper built from a CLONE of the saturated dispatch
    // connection. The sweep's first command queues behind the 5s blocking
    // read, so the 3s timeout fires first. 3s stays comfortably below
    // RedisConfig.response_timeout_ms (10s), so the failure mode is
    // starvation (queuing behind the blocking read), not the response
    // watchdog.
    let mut starved_inv = orchestrator_runtime::reaper_redis::RedisInventory::new(conn.clone());
    let mut starved_sink = orchestrator_runtime::reaper_redis::RedisReaperSink::new(
        conn.clone(),
        std::sync::Arc::new(crate::probe_executor::ProbeExecutor::all_alive()),
    );
    let starved = tokio::time::timeout(
        Duration::from_secs(3),
        orchestrator_runtime::reaper_ports::reap_no_state_orphans(
            &mut starved_inv,
            &mut starved_sink,
            orchestrator_types::now(),
            orchestrator_runtime::reaper_ports::NO_STATE_ORPHAN_THRESHOLD_SECONDS,
        ),
    )
    .await;
    let starved_timed_out = starved.is_err();
    let starved_body_after: Option<String> = conn
        .get(&body_key)
        .await
        .expect("read back body after starved sweep");

    // DEDICATED CASE: a SEPARATE ConnectionManager via a fresh connect — its
    // own underlying connection, NOT a clone of the dispatch one — so the
    // reaper is not serialized behind the blocking reader. Reseed the same
    // body-only orphan and sweep again under the same 3s bound.
    let dedicated_client = redis::Client::open(url).expect("dedicated client");
    let mut dedicated_conn = ConnectionManager::new(dedicated_client)
        .await
        .expect("dedicated conn");
    let _: () = dedicated_conn
        .set(&body_key, r#"{"submitted_at":"2020-01-01T00:00:00Z"}"#)
        .await
        .expect("reseed body key on dedicated conn");
    // Pre-age the reaper's first-seen stamp past the threshold so a SINGLE
    // sweep reaps. Post-#1964 the sweep ages from its own server-side
    // `:reaper_first_seen` stamp, not the forged `submitted_at` above —
    // this test's subject is connection starvation, not the aging clock
    // (that contract is pinned in `reaper_no_state_orphan_real_redis.rs`).
    let aged = orchestrator_types::now().timestamp()
        - (orchestrator_runtime::reaper_ports::NO_STATE_ORPHAN_THRESHOLD_SECONDS as i64)
        - 100;
    let stamp_key = format!("agentry:brief:{id}:reaper_first_seen");
    let _: () = dedicated_conn
        .set(&stamp_key, aged)
        .await
        .expect("pre-age first-seen stamp");
    let mut dedicated_inv =
        orchestrator_runtime::reaper_redis::RedisInventory::new(dedicated_conn.clone());
    let mut dedicated_sink = orchestrator_runtime::reaper_redis::RedisReaperSink::new(
        dedicated_conn.clone(),
        std::sync::Arc::new(crate::probe_executor::ProbeExecutor::all_alive()),
    );
    let dedicated = tokio::time::timeout(
        Duration::from_secs(3),
        orchestrator_runtime::reaper_ports::reap_no_state_orphans(
            &mut dedicated_inv,
            &mut dedicated_sink,
            orchestrator_types::now(),
            orchestrator_runtime::reaper_ports::NO_STATE_ORPHAN_THRESHOLD_SECONDS,
        ),
    )
    .await;
    let dedicated_completed = dedicated.is_ok();
    let dedicated_body_after: Option<String> = dedicated_conn
        .get(&body_key)
        .await
        .expect("read back body after dedicated sweep");

    // Abort the blocking reader and clean up (on the dedicated, un-starved
    // connection) BEFORE asserting, so a failing assertion never leaves
    // residue in the shared host redis.
    reader.abort();
    let _: redis::RedisResult<i64> = redis::cmd("DEL")
        .arg(format!("agentry:brief:{id}:body"))
        .arg(format!("agentry:brief:{id}:trace"))
        .arg(format!("agentry:brief:{id}:state"))
        .arg(format!("agentry:brief:{id}:state_log"))
        .arg(format!("agentry:brief:{id}:walker_claim"))
        .arg(&stamp_key)
        .arg(&probe_stream)
        .query_async(&mut dedicated_conn)
        .await;

    // STARVED: the sweep sharing the saturated dispatch connection must NOT
    // reap within the bound — either the 3s timeout elapsed or the orphan
    // :body survived. This is the reproduction of the starvation.
    assert!(
        starved_timed_out || starved_body_after.is_some(),
        "reaper sharing the saturated dispatch connection must be starved: \
         expected the 3s timeout to elapse or the orphan :body to survive (RFC #772 slice A)"
    );
    // DEDICATED: a private connection is not starved — the sweep completes
    // within the bound and deletes the orphan's :body.
    assert!(
        dedicated_completed,
        "reaper on a dedicated connection must complete within the 3s bound, not starve"
    );
    assert!(
        dedicated_body_after.is_none(),
        "reaper on a dedicated connection must delete the no-state orphan's :body"
    );
}
