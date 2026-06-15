//! `run_r2_trio` orchestration: host-reachable instances' runtime policy is read
//! and compared against the declared policy, the DNS-only sccache instance is
//! Degraded, each check is labelled `R2:{role}`. Exercised with a fixed (fake)
//! probe — no redis (the real CONFIG GET is proven by the `r2_redis_config` live
//! test; the comparison itself by the engine's `evaluate` unit tests).

use async_trait::async_trait;
use provisioning::{
    CheckOutcome, CrossWriteResult, RedisConfigResult, RedisProbe, RedisProbeResult,
};
use provisioning_model::{RedisInstance, RedisPolicy, RedisRole};
use provisioning_podman::run_r2_trio;

struct FixedConfig(RedisConfigResult);

#[async_trait]
impl RedisProbe for FixedConfig {
    async fn round_trip(&self, _endpoint: &str) -> RedisProbeResult {
        RedisProbeResult::Unreachable {
            detail: "fake: round_trip not exercised by run_r2_trio".to_string(),
        }
    }
    async fn read_policy(&self, _endpoint: &str) -> RedisConfigResult {
        self.0.clone()
    }
    async fn cross_write(&self, _writer: &str, _reader: &str) -> CrossWriteResult {
        // Not exercised by run_r2_trio; R3's trio is covered in r3_trio/battery.rs.
        CrossWriteResult::Unreachable {
            detail: "fake: cross_write not exercised by run_r2_trio".to_string(),
        }
    }
}

fn instance(
    role: RedisRole,
    name: &str,
    host_port: Option<u16>,
    policy: RedisPolicy,
) -> RedisInstance {
    RedisInstance {
        role,
        name: name.to_string(),
        host_port,
        container_port: 6379,
        policy,
    }
}

fn cache_policy() -> RedisPolicy {
    RedisPolicy {
        appendonly: false,
        maxmemory: Some("8gb".to_string()),
        maxmemory_policy: Some("allkeys-lru".to_string()),
        requires_auth: false,
    }
}

const EIGHT_GB: u64 = 8 * 1_024 * 1_024 * 1_024;

#[tokio::test]
async fn probes_host_reachable_and_degrades_dns_only_sccache() {
    // Every instance declares the same policy as the fixed observation, so the two
    // host-reachable instances Pass and only the DNS-only sccache is Degraded —
    // this asserts the orchestration (labelling, host-reachability, Degraded), not
    // the comparison (covered by the engine's `evaluate` unit tests).
    let trio = vec![
        instance(
            RedisRole::State,
            "agentry-dev-redis",
            Some(6380),
            cache_policy(),
        ),
        instance(
            RedisRole::Sccache,
            "agentry-sccache-redis",
            None,
            cache_policy(),
        ),
        instance(
            RedisRole::Test,
            "agentry-test-redis",
            Some(6381),
            cache_policy(),
        ),
    ];
    let observed = RedisConfigResult::Observed {
        appendonly: false,
        maxmemory: EIGHT_GB,
        maxmemory_policy: "allkeys-lru".to_string(),
    };
    let verdict = run_r2_trio(&FixedConfig(observed), &trio).await;

    assert_eq!(verdict.checks.len(), 3);
    let outcome = |id: &str| {
        verdict
            .checks
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.outcome.clone())
            .expect("check present")
    };
    assert_eq!(outcome("R2:state"), CheckOutcome::Pass);
    assert_eq!(outcome("R2:test"), CheckOutcome::Pass);
    assert!(matches!(
        outcome("R2:sccache"),
        CheckOutcome::Degraded { .. }
    ));

    // One Degraded, no Fail => the whole-run verdict is Degraded.
    assert!(matches!(verdict.outcome(), CheckOutcome::Degraded { .. }));
}
