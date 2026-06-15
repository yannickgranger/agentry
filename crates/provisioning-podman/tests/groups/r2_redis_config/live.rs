//! R2 against real redis (Gate-4 reality). Gated on `AGENTRY_TEST_REDIS_URL` and
//! `#[ignore]` so the workspace-wide `cargo test` compiles it but never runs it
//! without a live redis dependency.
//!
//! Run with:
//! `AGENTRY_TEST_REDIS_URL=redis://127.0.0.1:6381 \
//!   cargo test -p provisioning-podman -- --ignored`

use provisioning::{run_r2, CheckOutcome, RedisConfigResult, RedisProbe};
use provisioning_model::RedisPolicy;
use provisioning_podman::RedisRoundTripProbe;

fn test_redis_url() -> Option<String> {
    std::env::var("AGENTRY_TEST_REDIS_URL").ok()
}

/// Gate-4 reality: `read_policy` does a real `CONFIG GET` against the live test
/// redis, and `run_r2` compares the runtime policy against the declared one. The
/// expected policy is *derived from what the live instance actually reports* (the
/// test asserts the comparison, not a hardcoded ceiling the operator may have
/// tuned): a matching policy → `Pass`, a policy diverging on `appendonly` → `Fail`
/// (the #1268/#1270 guard firing against real config).
#[tokio::test]
#[ignore = "requires live Redis (AGENTRY_TEST_REDIS_URL)"]
async fn reads_live_test_redis_policy_and_evaluates() {
    let Some(url) = test_redis_url() else { return };
    let probe = RedisRoundTripProbe;

    let observed = probe.read_policy(&url).await;
    let RedisConfigResult::Observed {
        appendonly,
        maxmemory,
        maxmemory_policy,
    } = &observed
    else {
        panic!("expected Observed from live CONFIG GET, got {observed:?}");
    };

    // A policy matching the live instance's runtime config → R2 Pass. The raw byte
    // count is a valid declared `maxmemory` form (it normalizes to itself), so the
    // expectation tracks the instance without pinning a specific ceiling.
    let matching = RedisPolicy {
        appendonly: *appendonly,
        maxmemory: Some(maxmemory.to_string()),
        maxmemory_policy: Some(maxmemory_policy.clone()),
        requires_auth: false,
    };
    let pass = run_r2(&probe, &url, &matching).await;
    assert_eq!(pass.id, "R2");
    assert_eq!(pass.outcome, CheckOutcome::Pass);

    // A policy diverging on appendonly → R2 Fail: the guard fires on real config.
    let diverging = RedisPolicy {
        appendonly: !*appendonly,
        ..matching.clone()
    };
    let fail = run_r2(&probe, &url, &diverging).await;
    assert_eq!(fail.id, "R2");
    assert!(matches!(fail.outcome, CheckOutcome::Fail { .. }));
}
