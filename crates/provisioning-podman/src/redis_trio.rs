//! Run the per-instance verify checks across the redis trio (R1 round-trip, R2
//! policy read, R3 cross-write isolation, N1 inter-container DNS by name),
//! producing a [`ProvisionVerdict`]. Endpoint derivation (host-reachability) is
//! the adapter's; the per-check rules (`classify` / `evaluate`) and the verdict
//! type stay the engine's.

use provisioning::{
    CheckOutcome, NetworkProbe, ProvisionCheck, ProvisionVerdict, RedactedPassword, RedisProbe,
};
use provisioning_model::{NetworkSpec, RedisInstance, RedisRole, SubstrateSpec};

/// Run R1 across `instances`, one check per instance, into a `ProvisionVerdict`.
///
/// A host-reachable instance (one with a published `host_port`) is round-tripped
/// via `probe` and classified; the DNS-only sccache instance (`host_port: None`)
/// is `Degraded` — host-side verify cannot reach a network-only instance, and
/// that is not the instance's fault. Each check is labelled `R1:{role}`.
///
/// For a `requires_auth` instance the round-trip is **authenticated** (RFC §6.1):
/// `password` (the resolved secret) is embedded into the connection URL the same
/// way the daemon's connect-side `Config` builds it (`url::Url::set_password`,
/// percent-encoded), so a successful round-trip proves the create-side conf and the
/// connect-side URL agree, and a `WRONGPASS` is an `AuthRejected` → `Fail` naming
/// create/connect divergence. A no-auth instance (or a `requires_auth` one with no
/// `password`) connects plain.
pub async fn run_r1_trio(
    probe: &dyn RedisProbe,
    instances: &[RedisInstance],
    password: Option<&RedactedPassword>,
) -> ProvisionVerdict {
    let mut checks = Vec::with_capacity(instances.len());
    for instance in instances {
        let id = format!("R1:{}", role_label(instance.role));
        let outcome = match authed_redis_endpoint(instance, password) {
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

/// The host-published connection endpoint for an instance: `None` for a DNS-only
/// instance (no host port). For a `requires_auth` instance with a `password`, the
/// secret is percent-encoded into the URL via `url::Url::set_password` —
/// byte-identical to the connect-side `Config::load` construction — so a probe
/// using it exercises the real create/connect auth contract; otherwise a plain
/// loopback URL. Shared by R1's round-trip and the D1 post-boot marker read, so
/// the one auth-URL construction can never diverge between them.
fn authed_redis_endpoint(
    instance: &RedisInstance,
    password: Option<&RedactedPassword>,
) -> Option<String> {
    let port = instance.host_port?;
    let base = format!("redis://127.0.0.1:{port}");
    match (instance.policy.requires_auth, password) {
        (true, Some(pw)) => {
            let mut url = url::Url::parse(&base).ok()?;
            url.set_password(Some(pw.expose())).ok()?;
            Some(url.to_string())
        }
        _ => Some(base),
    }
}

/// The endpoint the D1 post-boot marker read connects to — the **state** redis
/// instance's host-published, auth-aware URL (the daemon writes its
/// build-provenance marker to the state instance). `None` when the spec declares
/// no `State`-role instance with a host port. Built via [`authed_redis_endpoint`],
/// so the marker read authenticates byte-identically to R1 and to the daemon's
/// own connect-side `Config`.
pub fn marker_endpoint(
    spec: &SubstrateSpec,
    password: Option<&RedactedPassword>,
) -> Option<String> {
    let state = spec.redis.iter().find(|i| i.role == RedisRole::State)?;
    authed_redis_endpoint(state, password)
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

/// Run R3 cross-write isolation across the **unordered pairs** of `instances`,
/// into a `ProvisionVerdict`.
///
/// Each pair of host-reachable instances is cross-written via `probe` (a sentinel
/// written to the first, looked for in the second) and classified; a pair that
/// touches the DNS-only sccache instance (`host_port: None`) is `Degraded` —
/// host-side verify cannot reach a network-only instance. Each check is labelled
/// `R3:{role}-{role}`.
pub async fn run_r3_trio(probe: &dyn RedisProbe, instances: &[RedisInstance]) -> ProvisionVerdict {
    let mut checks = Vec::new();
    for (i, writer) in instances.iter().enumerate() {
        for reader in instances.iter().skip(i + 1) {
            let id = format!("R3:{}-{}", role_label(writer.role), role_label(reader.role));
            let outcome = match (host_endpoint(writer), host_endpoint(reader)) {
                (Some(writer_endpoint), Some(reader_endpoint)) => probe
                    .cross_write(&writer_endpoint, &reader_endpoint)
                    .await
                    .classify(),
                _ => CheckOutcome::Degraded {
                    reason: format!(
                        "{} or {} is DNS-only (no host port); host-side R3 not applicable",
                        writer.name, reader.name
                    ),
                },
            };
            checks.push(ProvisionCheck { id, outcome });
        }
    }
    ProvisionVerdict { checks }
}

/// Run N1 across the redis trio: resolve each instance's container name on the
/// `network` from an ephemeral container, labelling each check `N1:{role}`.
///
/// Every instance is attached to the network — even the DNS-only sccache instance,
/// which has a container name though no host port — so none is `Degraded` here:
/// N1 tests name resolution, not host-reachability. A `NetworkMissing` /
/// `Unresolved` observation maps to `Fail` per the engine rule.
pub async fn run_n1_trio(
    probe: &dyn NetworkProbe,
    network: &NetworkSpec,
    instances: &[RedisInstance],
) -> ProvisionVerdict {
    let mut checks = Vec::with_capacity(instances.len());
    for instance in instances {
        let id = format!("N1:{}", role_label(instance.role));
        let outcome = probe
            .resolve(&network.name, &instance.name)
            .await
            .classify();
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
