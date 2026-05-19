//! Integration tests for `auth_probe::check_substrate_auth`.
//!
//! Substrate-auth probe at brief intake — verifies the host `claude`
//! CLI's OAuth token before any agent container spawns. This test
//! exercises the three branches of the orchestration:
//!   1. Circuit breaker open → `Err(CircuitBreakerOpen)` without
//!      probing.
//!   2. Cache fresh → `Ok(Fresh)` without probing.
//!   3. Probe runs, fails, increments the failure counter. After three
//!      strikes the breaker flips and subsequent calls fast-fail.
//!
//! The probe shell-out is supplied as a [`ProbeRunner`] trait object,
//! so the test does not depend on a real `claude` binary on PATH. The
//! live-Redis dependency is gated on `AGENTRY_TEST_REDIS_URL` and
//! `#[ignore]`d so the workspace-wide `cargo test` pass stays green
//! without Redis (matches `tests/intake_reject_state_test.rs` and
//! `tests/daemon_intake_body_backfill.rs`).

use async_trait::async_trait;
use orchestrator_runtime::auth_probe::{
    check_substrate_auth_with, ProbeError, ProbeOutcome, ProbeRunner, FAILURE_COUNTER_TTL_SECONDS,
    KEY_AUTH_DOWN, KEY_AUTH_PROBE_AT, KEY_AUTH_PROBE_FAILURES,
};
use orchestrator_runtime::redis_io::connect;
use orchestrator_runtime::RedisConfig;
use redis::AsyncCommands;

fn test_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

struct AlwaysFailRunner;

#[async_trait]
impl ProbeRunner for AlwaysFailRunner {
    async fn run(&self) -> Result<(), ProbeError> {
        Err(ProbeError::ProbeFailed {
            reason: "stub: claude binary unavailable in test".into(),
        })
    }
}

struct AlwaysOkRunner;

#[async_trait]
impl ProbeRunner for AlwaysOkRunner {
    async fn run(&self) -> Result<(), ProbeError> {
        Ok(())
    }
}

async fn purge(conn: &mut redis::aio::ConnectionManager) {
    let _: redis::RedisResult<i64> = conn.del(KEY_AUTH_PROBE_AT).await;
    let _: redis::RedisResult<i64> = conn.del(KEY_AUTH_DOWN).await;
    let _: redis::RedisResult<i64> = conn.del(KEY_AUTH_PROBE_FAILURES).await;
}

#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn substrate_auth_probe_caches_60s_and_circuit_breaks_after_3_failures() {
    let Some(url) = test_redis_url() else { return };
    let mut conn = connect(&RedisConfig::for_url(&url)).await.expect("connect");
    let runner = AlwaysFailRunner;
    purge(&mut conn).await;

    // (1) Pre-seed the breaker: simulate that the failure counter has
    // already reached the threshold and the auth-down key is set. The
    // probe must return CircuitBreakerOpen WITHOUT invoking the runner.
    let _: () = conn
        .set(KEY_AUTH_DOWN, chrono::Utc::now().to_rfc3339())
        .await
        .expect("seed auth_down");
    let _: () = conn
        .set(KEY_AUTH_PROBE_FAILURES, 3)
        .await
        .expect("seed failures");
    match check_substrate_auth_with(&mut conn, &runner).await {
        Err(ProbeError::CircuitBreakerOpen) => {}
        other => panic!("expected CircuitBreakerOpen, got {other:?}"),
    }

    // (2) Clear the breaker, set the fresh-cache key. Probe must return
    // Ok(Fresh) without invoking the runner.
    purge(&mut conn).await;
    let _: () = conn
        .set(KEY_AUTH_PROBE_AT, chrono::Utc::now().to_rfc3339())
        .await
        .expect("seed probe_at");
    match check_substrate_auth_with(&mut conn, &runner).await {
        Ok(ProbeOutcome::Fresh) => {}
        other => panic!("expected Ok(Fresh), got {other:?}"),
    }

    // (3) Clear cache; runner fails. Failure counter must increment to
    // 1 and auth_down must NOT yet be set (threshold is 3).
    purge(&mut conn).await;
    match check_substrate_auth_with(&mut conn, &runner).await {
        Err(ProbeError::ProbeFailed { .. }) => {}
        other => panic!("expected ProbeFailed on first miss, got {other:?}"),
    }
    let count: i64 = conn
        .get(KEY_AUTH_PROBE_FAILURES)
        .await
        .expect("get failures");
    assert_eq!(count, 1, "first failure increments counter to 1");
    let down: i64 = conn.exists(KEY_AUTH_DOWN).await.expect("exists auth_down");
    assert_eq!(down, 0, "auth_down must not be set after one failure");
    let ttl: i64 = redis::cmd("TTL")
        .arg(KEY_AUTH_PROBE_FAILURES)
        .query_async(&mut conn)
        .await
        .expect("TTL");
    assert!(
        (1..=FAILURE_COUNTER_TTL_SECONDS as i64).contains(&ttl),
        "failures key must carry a 60s TTL, got {ttl}"
    );

    // (4) Pre-set failures to 2 so the next miss increments to 3 and
    // flips the breaker. Subsequent calls must return
    // CircuitBreakerOpen without re-running the probe.
    purge(&mut conn).await;
    let _: () = conn
        .set(KEY_AUTH_PROBE_FAILURES, 2)
        .await
        .expect("seed failures=2");
    match check_substrate_auth_with(&mut conn, &runner).await {
        Err(ProbeError::ProbeFailed { .. }) => {}
        other => panic!("expected ProbeFailed at threshold trip, got {other:?}"),
    }
    let count: i64 = conn
        .get(KEY_AUTH_PROBE_FAILURES)
        .await
        .expect("get failures");
    assert_eq!(count, 3, "third strike increments counter to 3");
    let down: i64 = conn.exists(KEY_AUTH_DOWN).await.expect("exists auth_down");
    assert_eq!(down, 1, "auth_down must be set once threshold reached");
    match check_substrate_auth_with(&mut conn, &runner).await {
        Err(ProbeError::CircuitBreakerOpen) => {}
        other => panic!("expected CircuitBreakerOpen after threshold, got {other:?}"),
    }

    // (5) Recovery: clear the breaker, run a successful probe. The
    // failure counter must be DEL'd and the fresh-cache key set so
    // subsequent intakes return Ok(Fresh).
    purge(&mut conn).await;
    match check_substrate_auth_with(&mut conn, &AlwaysOkRunner).await {
        Ok(ProbeOutcome::HealthyAfterProbe) => {}
        other => panic!("expected HealthyAfterProbe, got {other:?}"),
    }
    let failures_present: i64 = conn
        .exists(KEY_AUTH_PROBE_FAILURES)
        .await
        .expect("exists failures");
    assert_eq!(failures_present, 0, "success clears the failure counter");
    let fresh_present: i64 = conn
        .exists(KEY_AUTH_PROBE_AT)
        .await
        .expect("exists probe_at");
    assert_eq!(fresh_present, 1, "success sets the fresh-cache key");

    // Cleanup so the test is replayable.
    purge(&mut conn).await;
}
