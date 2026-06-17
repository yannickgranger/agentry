//! `run_r1_trio` orchestration: host-reachable instances are probed, the DNS-only
//! sccache instance is Degraded, each check is labelled `R1:{role}`. Exercised
//! with a fixed (fake) probe — no redis (the real round-trip is proven by the
//! `r1_redis_roundtrip` live test).

use std::sync::Mutex;

use async_trait::async_trait;
use provisioning::{
    CheckOutcome, CrossWriteResult, RedactedPassword, RedisConfigResult, RedisProbe,
    RedisProbeResult,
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
    instance_with_auth(role, name, host_port, false)
}

fn instance_with_auth(
    role: RedisRole,
    name: &str,
    host_port: Option<u16>,
    requires_auth: bool,
) -> RedisInstance {
    RedisInstance {
        role,
        name: name.to_string(),
        host_port,
        container_port: 6379,
        policy: RedisPolicy {
            appendonly: false,
            maxmemory: None,
            maxmemory_policy: None,
            requires_auth,
        },
    }
}

/// A probe that records the endpoints it is asked to round-trip (no redis), so a
/// test can assert how `run_r1_trio` authenticates each instance.
struct CapturingProbe(Mutex<Vec<String>>);

#[async_trait]
impl RedisProbe for CapturingProbe {
    async fn round_trip(&self, endpoint: &str) -> RedisProbeResult {
        self.0.lock().expect("lock").push(endpoint.to_string());
        RedisProbeResult::RoundTripped
    }
    async fn read_policy(&self, _endpoint: &str) -> RedisConfigResult {
        RedisConfigResult::Unreachable {
            detail: "fake: read_policy not exercised".to_string(),
        }
    }
    async fn cross_write(&self, _writer: &str, _reader: &str) -> CrossWriteResult {
        CrossWriteResult::Unreachable {
            detail: "fake: cross_write not exercised".to_string(),
        }
    }
}

#[tokio::test]
async fn probes_host_reachable_and_degrades_dns_only_sccache() {
    let trio = vec![
        instance(RedisRole::State, "agentry-dev-redis", Some(6380)),
        instance(RedisRole::Sccache, "agentry-sccache-redis", None),
        instance(RedisRole::Test, "agentry-test-redis", Some(6381)),
    ];
    let verdict = run_r1_trio(&FixedProbe(RedisProbeResult::RoundTripped), &trio, None).await;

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

#[tokio::test]
async fn embeds_the_resolved_secret_for_a_requires_auth_instance() {
    // A `requires_auth` instance is round-tripped against an authenticated URL built
    // the connect-side way (percent-encoded, never the raw secret); a no-auth
    // instance connects plain (RFC §6.1 auth-aware R1).
    let trio = vec![
        instance_with_auth(RedisRole::State, "agentry-dev-redis", Some(6380), true),
        instance(RedisRole::Test, "agentry-test-redis", Some(6381)),
    ];
    let probe = CapturingProbe(Mutex::new(Vec::new()));
    // Special characters prove the password is percent-encoded into the URL.
    let password = RedactedPassword::new("p@ss:word".to_string());
    let _ = run_r1_trio(&probe, &trio, Some(&password)).await;

    let seen = probe.0.lock().expect("lock");
    // The state instance's endpoint carries userinfo (`@`) for its port — it is
    // authenticated. (Asserted property-wise, not as a literal URL, per the
    // hardcoded-redis-url tests/ fence.)
    assert!(
        seen.iter().any(|e| e.contains(":6380") && e.contains('@')),
        "state instance should be authenticated: {seen:?}"
    );
    // ...with the secret percent-encoded (`@` -> `%40`), never the raw bytes.
    assert!(
        seen.iter().any(|e| e.contains("%40")),
        "secret must be percent-encoded: {seen:?}"
    );
    assert!(
        !seen.iter().any(|e| e.contains("p@ss")),
        "raw secret must never appear in the URL: {seen:?}"
    );
    // The no-auth instance's endpoint carries no userinfo — it connects plain.
    assert!(
        seen.iter().any(|e| e.contains(":6381") && !e.contains('@')),
        "no-auth instance should connect plain: {seen:?}"
    );
}
