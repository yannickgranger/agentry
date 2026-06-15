//! `run_r1_trio` orchestration: host-reachable instances are probed, the DNS-only
//! sccache instance is Degraded, each check is labelled `R1:{role}`. Exercised
//! with a fixed (fake) probe — no redis (the real round-trip is proven by the
//! `r1_redis_roundtrip` live test).

use async_trait::async_trait;
use provisioning::{
    CheckOutcome, CrossWriteResult, RedisConfigResult, RedisProbe, RedisProbeResult,
};
use provisioning_model::{RedisInstance, RedisPolicy, RedisRole};
use provisioning_podman::run_r1_trio;

struct FixedProbe(RedisProbeResult);

#[async_trait]
impl RedisProbe for FixedProbe {
    async fn round_trip(&self, _endpoint: &str) -> RedisProbeResult {
        self.0.clone()
    }
    async fn read_policy(&self, _endpoint: &str) -> RedisConfigResult {
        // Not exercised by run_r1_trio; R2's trio is covered in r2_trio/battery.rs.
        RedisConfigResult::Unreachable {
            detail: "fake: read_policy not exercised by run_r1_trio".to_string(),
        }
    }
    async fn cross_write(&self, _writer: &str, _reader: &str) -> CrossWriteResult {
        // Not exercised by run_r1_trio; R3's trio is covered in r3_trio/battery.rs.
        CrossWriteResult::Unreachable {
            detail: "fake: cross_write not exercised by run_r1_trio".to_string(),
        }
    }
}

fn instance(role: RedisRole, name: &str, host_port: Option<u16>) -> RedisInstance {
    RedisInstance {
        role,
        name: name.to_string(),
        host_port,
        container_port: 6379,
        policy: RedisPolicy {
            appendonly: false,
            maxmemory: None,
            maxmemory_policy: None,
            requires_auth: false,
        },
    }
}

#[tokio::test]
async fn probes_host_reachable_and_degrades_dns_only_sccache() {
    let trio = vec![
        instance(RedisRole::State, "agentry-dev-redis", Some(6380)),
        instance(RedisRole::Sccache, "agentry-sccache-redis", None),
        instance(RedisRole::Test, "agentry-test-redis", Some(6381)),
    ];
    let verdict = run_r1_trio(&FixedProbe(RedisProbeResult::RoundTripped), &trio).await;

    assert_eq!(verdict.checks.len(), 3);
    let outcome = |id: &str| {
        verdict
            .checks
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.outcome.clone())
            .expect("check present")
    };
    assert_eq!(outcome("R1:state"), CheckOutcome::Pass);
    assert_eq!(outcome("R1:test"), CheckOutcome::Pass);
    assert!(matches!(
        outcome("R1:sccache"),
        CheckOutcome::Degraded { .. }
    ));

    // One Degraded, no Fail => the whole-run verdict is Degraded.
    assert!(matches!(verdict.outcome(), CheckOutcome::Degraded { .. }));
}
