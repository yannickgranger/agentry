//! R1 against real redis (Gate-4 reality). Gated on `AGENTRY_TEST_REDIS_URL`
//! and `#[ignore]` so the workspace-wide `cargo test` compiles it but never runs
//! it without a live redis dependency.
//!
//! Run with:
//! `AGENTRY_TEST_REDIS_URL=redis://127.0.0.1:6381 \
//!   cargo test -p provisioning-podman -- --ignored`

use provisioning::{run_r1, CheckOutcome, RedisProbe, RedisProbeResult};
use provisioning_podman::RedisRoundTripProbe;

fn test_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

/// The happy path against the live test redis: a SET / GET / DEL round-trip is
/// `RoundTripped`, and `run_r1` reports a passing `R1` check.
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn round_trips_against_live_test_redis() {
    let Some(url) = test_redis_url() else { return };
    let probe = RedisRoundTripProbe;

    let observed = probe.round_trip(&url).await;
    assert_eq!(observed, RedisProbeResult::RoundTripped);

    let check = run_r1(&probe, &url).await;
    assert_eq!(check.id, "R1");
    assert_eq!(check.outcome, CheckOutcome::Pass);
}
