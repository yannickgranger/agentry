//! The R2 runner: `run_r2` reads the runtime policy via a `RedisProbe`, compares
//! it against the declared `RedisPolicy`, and labels the verdict `R2`. Exercised
//! here with a fixed (fake) probe, no redis. See specs/concepts/provisioning.md.

use async_trait::async_trait;
use provisioning::{
    run_r2, CheckOutcome, CrossWriteResult, RedisConfigResult, RedisProbe, RedisProbeResult,
};
use provisioning_model::RedisPolicy;

/// A fake probe whose `read_policy` returns a fixed observation. `round_trip` and
/// `cross_write` are not exercised by the R2 runner.
struct FixedConfig(RedisConfigResult);

#[async_trait]
impl RedisProbe for FixedConfig {
    async fn round_trip(&self, _endpoint: &str) -> RedisProbeResult {
        RedisProbeResult::Unreachable {
            detail: "fake: round_trip not exercised by run_r2".to_string(),
        }
    }
    async fn read_policy(&self, _endpoint: &str) -> RedisConfigResult {
        self.0.clone()
    }
    async fn cross_write(&self, _writer: &str, _reader: &str) -> CrossWriteResult {
        CrossWriteResult::Unreachable {
            detail: "fake: cross_write not exercised by run_r2".to_string(),
        }
    }
}

const FOUR_GB: u64 = 4 * 1_024 * 1_024 * 1_024;

/// The state instance's declared policy: durable AOF, 4gb ceiling, noeviction.
fn state_policy() -> RedisPolicy {
    RedisPolicy {
        appendonly: true,
        maxmemory: Some("4gb".to_string()),
        maxmemory_policy: Some("noeviction".to_string()),
        requires_auth: true,
    }
}

#[tokio::test]
async fn matching_policy_yields_r2_pass() {
    let probe = FixedConfig(RedisConfigResult::Observed {
        appendonly: true,
        maxmemory: FOUR_GB,
        maxmemory_policy: "noeviction".to_string(),
    });
    let check = run_r2(&probe, "redis://ignored", &state_policy()).await;
    assert_eq!(check.id, "R2");
    assert_eq!(check.outcome, CheckOutcome::Pass);
}

#[tokio::test]
async fn diverging_policy_yields_r2_fail() {
    // appendonly off on the state instance — the #1268/#1270 shape.
    let probe = FixedConfig(RedisConfigResult::Observed {
        appendonly: false,
        maxmemory: FOUR_GB,
        maxmemory_policy: "noeviction".to_string(),
    });
    let check = run_r2(&probe, "redis://ignored", &state_policy()).await;
    assert_eq!(check.id, "R2");
    assert!(matches!(check.outcome, CheckOutcome::Fail { .. }));
}
