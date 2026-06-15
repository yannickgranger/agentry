//! `run_r3_trio` orchestration: each unordered pair of host-reachable instances is
//! cross-written and classified, a pair touching the DNS-only sccache instance is
//! Degraded, each check is labelled `R3:{role}-{role}`. Exercised with a fixed
//! (fake) probe — no redis (the real cross-write is proven by the `r3_cross_write`
//! live test; the classification itself by the engine's `classify` unit tests).

use async_trait::async_trait;
use provisioning::{
    CheckOutcome, CrossWriteResult, RedisConfigResult, RedisProbe, RedisProbeResult,
};
use provisioning_model::{RedisInstance, RedisPolicy, RedisRole};
use provisioning_podman::run_r3_trio;

struct FixedCross(CrossWriteResult);

#[async_trait]
impl RedisProbe for FixedCross {
    async fn round_trip(&self, _endpoint: &str) -> RedisProbeResult {
        RedisProbeResult::Unreachable {
            detail: "fake: round_trip not exercised by run_r3_trio".to_string(),
        }
    }
    async fn read_policy(&self, _endpoint: &str) -> RedisConfigResult {
        RedisConfigResult::Unreachable {
            detail: "fake: read_policy not exercised by run_r3_trio".to_string(),
        }
    }
    async fn cross_write(&self, _writer: &str, _reader: &str) -> CrossWriteResult {
        self.0.clone()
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

fn trio() -> Vec<RedisInstance> {
    vec![
        instance(RedisRole::State, "agentry-dev-redis", Some(6380)),
        instance(RedisRole::Sccache, "agentry-sccache-redis", None),
        instance(RedisRole::Test, "agentry-test-redis", Some(6381)),
    ]
}

fn outcome(verdict: &provisioning::ProvisionVerdict, id: &str) -> CheckOutcome {
    verdict
        .checks
        .iter()
        .find(|c| c.id == id)
        .map(|c| c.outcome.clone())
        .expect("check present")
}

#[tokio::test]
async fn isolated_pair_passes_and_dns_only_pairs_degrade() {
    let verdict = run_r3_trio(&FixedCross(CrossWriteResult::Isolated), &trio()).await;

    // Three unordered pairs of the trio.
    assert_eq!(verdict.checks.len(), 3);
    // The only host-reachable pair is state<->test.
    assert_eq!(outcome(&verdict, "R3:state-test"), CheckOutcome::Pass);
    // Every pair touching the DNS-only sccache instance is Degraded.
    assert!(matches!(
        outcome(&verdict, "R3:state-sccache"),
        CheckOutcome::Degraded { .. }
    ));
    assert!(matches!(
        outcome(&verdict, "R3:sccache-test"),
        CheckOutcome::Degraded { .. }
    ));

    // One Pass + two Degraded, no Fail => the whole-run verdict is Degraded.
    assert!(matches!(verdict.outcome(), CheckOutcome::Degraded { .. }));
}

#[tokio::test]
async fn leaked_pair_fails_the_run() {
    // A shared store between the host-reachable pair (#1268/#1270) -> Fail, which
    // takes precedence over the Degraded sccache pairs.
    let leaked = CrossWriteResult::Leaked {
        detail: "state -> test".to_string(),
    };
    let verdict = run_r3_trio(&FixedCross(leaked), &trio()).await;

    assert!(matches!(
        outcome(&verdict, "R3:state-test"),
        CheckOutcome::Fail { .. }
    ));
    assert!(matches!(verdict.outcome(), CheckOutcome::Fail { .. }));
}
