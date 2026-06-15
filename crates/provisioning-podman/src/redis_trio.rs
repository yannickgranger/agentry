//! Run the redis verify checks (R1 round-trip, R2 policy read) across the redis
//! trio, producing a [`ProvisionVerdict`]. Endpoint derivation (host-reachability)
//! is the adapter's; the per-check rules (`classify` / `evaluate`) and the verdict
//! type stay the engine's.

use provisioning::{CheckOutcome, ProvisionCheck, ProvisionVerdict, RedisProbe};
use provisioning_model::{RedisInstance, RedisRole};

/// Run R1 across `instances`, one check per instance, into a `ProvisionVerdict`.
///
/// A host-reachable instance (one with a published `host_port`) is round-tripped
/// via `probe` and classified; the DNS-only sccache instance (`host_port: None`)
/// is `Degraded` — host-side verify cannot reach a network-only instance, and
/// that is not the instance's fault. Each check is labelled `R1:{role}`.
pub async fn run_r1_trio(probe: &dyn RedisProbe, instances: &[RedisInstance]) -> ProvisionVerdict {
    let mut checks = Vec::with_capacity(instances.len());
    for instance in instances {
        let id = format!("R1:{}", role_label(instance.role));
        let outcome = match host_endpoint(instance) {
            Some(endpoint) => probe.round_trip(&endpoint).await.classify(),
            None => CheckOutcome::Degraded {
                reason: format!(
                    "{} is DNS-only (no host port); host-side R1 not applicable",
                    instance.name
                ),
            },
        };
        checks.push(ProvisionCheck { id, outcome });
    }
    ProvisionVerdict { checks }
}

/// Run R2 across `instances`, one check per instance, into a `ProvisionVerdict`.
///
/// A host-reachable instance's runtime policy is read via `probe.read_policy` and
/// compared against its declared `policy` (`evaluate`); the DNS-only sccache
/// instance (`host_port: None`) is `Degraded` — host-side verify cannot reach a
/// network-only instance, and that is not the instance's fault. Each check is
/// labelled `R2:{role}`.
pub async fn run_r2_trio(probe: &dyn RedisProbe, instances: &[RedisInstance]) -> ProvisionVerdict {
    let mut checks = Vec::with_capacity(instances.len());
    for instance in instances {
        let id = format!("R2:{}", role_label(instance.role));
        let outcome = match host_endpoint(instance) {
            Some(endpoint) => probe
                .read_policy(&endpoint)
                .await
                .evaluate(&instance.policy),
            None => CheckOutcome::Degraded {
                reason: format!(
                    "{} is DNS-only (no host port); host-side R2 not applicable",
                    instance.name
                ),
            },
        };
        checks.push(ProvisionCheck { id, outcome });
    }
    ProvisionVerdict { checks }
}

/// The host-published endpoint of an instance, when it publishes one. Each
/// instance is bound to loopback by the justfile (`-p 127.0.0.1:{host_port}`), so
/// a published instance is reachable at `redis://127.0.0.1:{host_port}`. The
/// DNS-only sccache instance has no host port and yields `None`.
fn host_endpoint(instance: &RedisInstance) -> Option<String> {
    instance
        .host_port
        .map(|port| format!("redis://127.0.0.1:{port}"))
}

/// The lowercase label of a redis role, used to disambiguate per-instance checks.
fn role_label(role: RedisRole) -> &'static str {
    match role {
        RedisRole::State => "state",
        RedisRole::Sccache => "sccache",
        RedisRole::Test => "test",
    }
}
