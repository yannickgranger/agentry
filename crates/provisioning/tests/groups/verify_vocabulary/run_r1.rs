//! The R1 runner: `run_r1` round-trips via a `RedisProbe` and labels the
//! verdict `R1`. Exercised here with a fixed (fake) probe, no redis.
//! See specs/concepts/provisioning.md.

use async_trait::async_trait;
use provisioning::{run_r1, CheckOutcome, RedisProbe, RedisProbeResult};

struct FixedProbe(RedisProbeResult);

#[async_trait]
impl RedisProbe for FixedProbe {
    async fn round_trip(&self, _endpoint: &str) -> RedisProbeResult {
        self.0.clone()
    }
}

#[tokio::test]
async fn round_tripped_yields_r1_pass() {
    let probe = FixedProbe(RedisProbeResult::RoundTripped);
    let check = run_r1(&probe, "redis://ignored").await;
    assert_eq!(check.id, "R1");
    assert_eq!(check.outcome, CheckOutcome::Pass);
}

#[tokio::test]
async fn unreachable_yields_r1_fail() {
    let probe = FixedProbe(RedisProbeResult::Unreachable {
        detail: "boom".to_string(),
    });
    let check = run_r1(&probe, "redis://ignored").await;
    assert_eq!(check.id, "R1");
    assert!(matches!(check.outcome, CheckOutcome::Fail { .. }));
}
