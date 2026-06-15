//! The R3 runner: `run_r3` cross-writes via a `RedisProbe` and labels the verdict
//! `R3`. Exercised here with a fixed (fake) probe, no redis.
//! See specs/concepts/provisioning.md ## CrossWriteResult.

use async_trait::async_trait;
use provisioning::{
    run_r3, CheckOutcome, CrossWriteResult, RedisConfigResult, RedisProbe, RedisProbeResult,
};

/// A fake probe whose `cross_write` returns a fixed observation. `round_trip` and
/// `read_policy` are not exercised by the R3 runner.
struct FixedCross(CrossWriteResult);

#[async_trait]
impl RedisProbe for FixedCross {
    async fn round_trip(&self, _endpoint: &str) -> RedisProbeResult {
        RedisProbeResult::Unreachable {
            detail: "fake: round_trip not exercised by run_r3".to_string(),
        }
    }
    async fn read_policy(&self, _endpoint: &str) -> RedisConfigResult {
        RedisConfigResult::Unreachable {
            detail: "fake: read_policy not exercised by run_r3".to_string(),
        }
    }
    async fn cross_write(&self, _writer: &str, _reader: &str) -> CrossWriteResult {
        self.0.clone()
    }
}

#[tokio::test]
async fn isolated_yields_r3_pass() {
    let probe = FixedCross(CrossWriteResult::Isolated);
    let check = run_r3(&probe, "redis://writer", "redis://reader").await;
    assert_eq!(check.id, "R3");
    assert_eq!(check.outcome, CheckOutcome::Pass);
}

#[tokio::test]
async fn leaked_yields_r3_fail() {
    // The #1268/#1270 shape: a write to one instance surfaced in another.
    let probe = FixedCross(CrossWriteResult::Leaked {
        detail: "state -> sccache".to_string(),
    });
    let check = run_r3(&probe, "redis://writer", "redis://reader").await;
    assert_eq!(check.id, "R3");
    assert!(matches!(check.outcome, CheckOutcome::Fail { .. }));
}
