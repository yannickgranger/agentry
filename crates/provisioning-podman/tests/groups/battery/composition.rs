//! `run_battery` composition: every Phase-1 check-set (R1 / R2 / R3 / N1 / M1) is
//! run against a `SubstrateSpec` and aggregated into one `ProvisionVerdict`.
//! Exercised with a fixed (fake) probe — NO real I/O, so it touches no redis
//! instance (the real per-check I/O is proven by the live tests, which only touch
//! test-redis / agentry-net / meili). See specs/concepts/provisioning.md.

use async_trait::async_trait;
use provisioning::{
    CheckOutcome, CrossWriteResult, DnsResolution, MeiliHealth, MeiliProbe, NetworkProbe,
    RedisConfigResult, RedisProbe, RedisProbeResult,
};
use provisioning_model::{
    ImageRef, MeiliManifest, NetworkSpec, RedisInstance, RedisPolicy, RedisRole, SccacheSpec,
    SidecarSpec, SubstrateSpec,
};
use provisioning_podman::run_battery;

/// A configurable fake implementing all three verify ports with fixed responses.
struct Fake {
    redis: RedisProbeResult,
    config: RedisConfigResult,
    cross: CrossWriteResult,
    dns: DnsResolution,
    meili: MeiliHealth,
}

impl Fake {
    fn healthy() -> Self {
        Self {
            redis: RedisProbeResult::RoundTripped,
            config: RedisConfigResult::Observed {
                appendonly: false,
                maxmemory: 0,
                maxmemory_policy: "noeviction".to_string(),
            },
            cross: CrossWriteResult::Isolated,
            dns: DnsResolution::Resolved {
                address: "10.89.0.2".to_string(),
            },
            meili: MeiliHealth::Available,
        }
    }
}

#[async_trait]
impl RedisProbe for Fake {
    async fn round_trip(&self, _endpoint: &str) -> RedisProbeResult {
        self.redis.clone()
    }
    async fn read_policy(&self, _endpoint: &str) -> RedisConfigResult {
        self.config.clone()
    }
    async fn cross_write(&self, _writer: &str, _reader: &str) -> CrossWriteResult {
        self.cross.clone()
    }
}

#[async_trait]
impl NetworkProbe for Fake {
    async fn resolve(&self, _network: &str, _target: &str) -> DnsResolution {
        self.dns.clone()
    }
}

#[async_trait]
impl MeiliProbe for Fake {
    async fn health(&self, _url: &str) -> MeiliHealth {
        self.meili.clone()
    }
}

fn redis(role: RedisRole, name: &str, host_port: Option<u16>) -> RedisInstance {
    RedisInstance {
        role,
        name: name.to_string(),
        host_port,
        container_port: 6379,
        // A simple shared policy that the fake's fixed `Observed` matches, so R2
        // passes for host-reachable instances (R2's comparison is unit-tested
        // elsewhere; here we only exercise composition).
        policy: RedisPolicy {
            appendonly: false,
            maxmemory: None,
            maxmemory_policy: None,
            requires_auth: false,
        },
    }
}

fn spec_with(redis_list: Vec<RedisInstance>) -> SubstrateSpec {
    SubstrateSpec {
        network: NetworkSpec {
            name: "agentry-net".to_string(),
        },
        redis: redis_list,
        meili: MeiliManifest {
            image: ImageRef::from("getmeili/meilisearch:v1.10"),
            host_port: 7700,
            container_port: 7700,
        },
        sidecar: SidecarSpec {
            image: ImageRef::from("agentry-ra-query:dev"),
            mcp_port: 3000,
            mcp_path: "/mcp".to_string(),
        },
        sccache: SccacheSpec {
            enabled: true,
            key_prefix: "agentry".to_string(),
            redis_instance: RedisRole::Sccache,
        },
        images: vec![],
    }
}

/// The realistic trio: sccache is DNS-only (no host port).
fn realistic_trio() -> Vec<RedisInstance> {
    vec![
        redis(RedisRole::State, "agentry-dev-redis", Some(6380)),
        redis(RedisRole::Sccache, "agentry-sccache-redis", None),
        redis(RedisRole::Test, "agentry-test-redis", Some(6381)),
    ]
}

/// A trio where every instance is host-reachable (sccache given a host port), so a
/// healthy fake yields no host-unreachable degradation.
fn all_reachable_trio() -> Vec<RedisInstance> {
    vec![
        redis(RedisRole::State, "agentry-dev-redis", Some(6380)),
        redis(RedisRole::Sccache, "agentry-sccache-redis", Some(6382)),
        redis(RedisRole::Test, "agentry-test-redis", Some(6381)),
    ]
}

#[tokio::test]
async fn battery_runs_every_check_set() {
    let spec = spec_with(realistic_trio());
    let fake = Fake::healthy();
    let verdict = run_battery(&spec, &fake, &fake, &fake).await;

    // 3×R1 + 3×R2 + 1×R3:distinct + 3×R3-pairs + 3×N1 + 1×M1 = 14.
    assert_eq!(verdict.checks.len(), 14, "{:?}", verdict.checks);
    let has_prefix = |prefix: &str| verdict.checks.iter().any(|c| c.id.starts_with(prefix));
    let has_id = |id: &str| verdict.checks.iter().any(|c| c.id == id);
    assert!(has_prefix("R1:"), "missing R1 checks");
    assert!(has_prefix("R2:"), "missing R2 checks");
    assert!(has_id("R3:distinct"), "missing R3 distinct check");
    assert!(has_id("R3:state-test"), "missing R3 cross-write pair");
    assert!(has_prefix("N1:"), "missing N1 checks");
    assert!(has_id("M1"), "missing M1 check");

    // sccache is DNS-only host-side → Degraded, no Fail → aggregate Degraded.
    assert!(matches!(verdict.outcome(), CheckOutcome::Degraded { .. }));
}

#[tokio::test]
async fn all_host_reachable_and_healthy_is_pass() {
    let spec = spec_with(all_reachable_trio());
    let fake = Fake::healthy();
    let verdict = run_battery(&spec, &fake, &fake, &fake).await;
    assert_eq!(verdict.outcome(), CheckOutcome::Pass);
}

#[tokio::test]
async fn a_redis_failure_fails_the_battery() {
    let spec = spec_with(all_reachable_trio());
    let fake = Fake {
        redis: RedisProbeResult::Unreachable {
            detail: "connection refused".to_string(),
        },
        ..Fake::healthy()
    };
    let verdict = run_battery(&spec, &fake, &fake, &fake).await;
    assert!(matches!(verdict.outcome(), CheckOutcome::Fail { .. }));
}
