//! The local-podman-substrate adapter for the Provisioning bounded context —
//! the implementor of the engine's ports. This slice lands its first member:
//! `RedisRoundTripProbe`, the redis-rs implementation of `RedisProbe`.
//!
//! It depends only on the `provisioning` engine (for the port + result types)
//! plus `redis` — never on a daemon crate (the dependency-direction fence in
//! `scripts/arch-check.sh`). See `specs/concepts/provisioning.md` and
//! `docs/rfc/RFC-provisioning-bounded-context.md` §3 / §7.

#![forbid(unsafe_code)]

use async_trait::async_trait;
use orchestrator_types::{BuildProvenance, MARKER_KEY};
use provisioning::{
    CrossWriteResult, DnsResolution, MarkerProbe, MarkerProbeResult, MeiliHealth, MeiliProbe,
    NetworkProbe, RedisConfigResult, RedisProbe, RedisProbeResult,
};
use redis::AsyncCommands;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

mod agent_lifecycle;
mod baker;
mod battery;
mod container;
mod converge;
mod image_probe;
mod lock_probe;
mod network_probe;
mod provisioner;
mod redis_conf;
mod redis_trio;
mod runner;
mod workload;
pub use agent_lifecycle::{
    check_container_running, list_runs, reap_brief_containers, stop_all_brief_containers,
    terminate_container, RunningCheck,
};
pub use baker::{containerfile_for, run_bake_all, PodmanBaker};
pub use battery::{run_battery, run_prelaunch_checks};
pub use converge::converge_substrate;
pub use image_probe::{run_i1_images, run_i2_images, PodmanImageProbe};
pub use lock_probe::HostLockProbe;
pub use provisioner::{redis_args, PodmanProvisioner};
pub use redis_conf::{write_redis_conf, REDIS_CONF_CONTAINER_PATH};
pub use redis_trio::{marker_endpoint, run_n1_trio, run_r1_trio, run_r2_trio, run_r3_trio};
pub use runner::{run_u1_all, HostRunnerProbe};
pub use workload::container_run_args;

/// The sentinel key the R1 round-trip writes, reads back, and deletes. Namespaced
/// under `agentry:provision:` so it never collides with brief state.
const SENTINEL_KEY: &str = "agentry:provision:r1:sentinel";

/// The value written to (and expected back from) the sentinel key.
const SENTINEL_VALUE: &str = "r1-roundtrip";

/// The value written to the R3 cross-write sentinel; only its presence at the
/// reader matters, not its content.
const CROSS_WRITE_VALUE: &str = "r3-cross";

/// A per-process monotonic counter, combined with a wall-clock nonce, to make
/// every R3 cross-write key unique — so a leftover key from a crashed prior run
/// can never be mistaken for a fresh leak.
static CROSS_WRITE_SEQ: AtomicU64 = AtomicU64::new(0);

/// The local-podman-substrate implementation of [`RedisProbe`]: a SET / GET /
/// DEL round-trip of a sentinel key against a redis endpoint, via `redis-rs`.
/// Stateless — it opens a fresh connection per probe, since each instance is a
/// distinct endpoint and verify is not a hot path.
///
/// See `specs/concepts/provisioning.md ## RedisRoundTripProbe`.
#[derive(Clone, Copy, Debug, Default)]
pub struct RedisRoundTripProbe;

#[async_trait]
impl RedisProbe for RedisRoundTripProbe {
    async fn round_trip(&self, endpoint: &str) -> RedisProbeResult {
        // The R1 endpoint may embed the auth secret (RFC §6.1 authenticated R1), so
        // it is NEVER echoed into a detail / log — the `R1:{role}` check id already
        // identifies the instance.
        let client = match redis::Client::open(endpoint) {
            Ok(client) => client,
            Err(err) => {
                return RedisProbeResult::Unreachable {
                    detail: format!("open redis client: {err}"),
                };
            }
        };
        let mut conn = match client.get_multiplexed_async_connection().await {
            Ok(conn) => conn,
            Err(err) => return classify(&err),
        };

        if let Err(err) = conn.set::<_, _, ()>(SENTINEL_KEY, SENTINEL_VALUE).await {
            return classify(&err);
        }
        let got: Option<String> = match conn.get(SENTINEL_KEY).await {
            Ok(got) => got,
            Err(err) => {
                cleanup(&mut conn).await;
                return classify(&err);
            }
        };
        cleanup(&mut conn).await;

        if got.as_deref() == Some(SENTINEL_VALUE) {
            RedisProbeResult::RoundTripped
        } else {
            RedisProbeResult::Unreachable {
                detail: format!("value mismatch: wrote {SENTINEL_VALUE:?}, read {got:?}"),
            }
        }
    }

    async fn read_policy(&self, endpoint: &str) -> RedisConfigResult {
        let client = match redis::Client::open(endpoint) {
            Ok(client) => client,
            Err(err) => {
                return RedisConfigResult::Unreachable {
                    detail: format!("open {endpoint}: {err}"),
                };
            }
        };
        let mut conn = match client.get_multiplexed_async_connection().await {
            Ok(conn) => conn,
            Err(err) => return classify_config(&err),
        };
        let config: HashMap<String, String> = match redis::cmd("CONFIG")
            .arg("GET")
            .arg("appendonly")
            .arg("maxmemory")
            .arg("maxmemory-policy")
            .query_async(&mut conn)
            .await
        {
            Ok(config) => config,
            Err(err) => return classify_config(&err),
        };
        observe_policy(&config)
    }

    async fn cross_write(&self, writer_endpoint: &str, reader_endpoint: &str) -> CrossWriteResult {
        let key = cross_write_key();
        let mut writer = match connect(writer_endpoint).await {
            Ok(conn) => conn,
            Err(err) => return classify_cross(&err, &format!("writer {writer_endpoint}")),
        };
        let mut reader = match connect(reader_endpoint).await {
            Ok(conn) => conn,
            Err(err) => return classify_cross(&err, &format!("reader {reader_endpoint}")),
        };
        if let Err(err) = writer.set::<_, _, ()>(&key, CROSS_WRITE_VALUE).await {
            return classify_cross(&err, "write sentinel");
        }
        let seen: Option<String> = match reader.get(&key).await {
            Ok(seen) => seen,
            Err(err) => {
                cleanup_key(&mut writer, &key).await;
                return classify_cross(&err, "read sentinel");
            }
        };
        cleanup_key(&mut writer, &key).await;
        if seen.is_some() {
            CrossWriteResult::Leaked {
                detail: format!(
                    "sentinel written to {writer_endpoint} surfaced at {reader_endpoint}"
                ),
            }
        } else {
            CrossWriteResult::Isolated
        }
    }
}

/// The local-podman-substrate implementation of [`MarkerProbe`]: it GETs the
/// daemon's build-provenance marker (`orchestrator-types`' `MARKER_KEY`) from a
/// redis endpoint via `redis-rs`, parses the `BuildProvenance` JSON the daemon
/// wrote, and reports the embedded SHA as `MarkerProbeResult::Observed`. A missing
/// key is `Absent`; a connect / GET error or unparseable value is `Unreadable`.
/// Stateless — it opens a fresh connection per probe, since verify is not a hot
/// path.
///
/// See `specs/concepts/provisioning.md ## RedisMarkerProbe`.
#[derive(Clone, Copy, Debug, Default)]
pub struct RedisMarkerProbe;

#[async_trait]
impl MarkerProbe for RedisMarkerProbe {
    async fn marker(&self, endpoint: &str) -> MarkerProbeResult {
        // The state-redis endpoint embeds the auth secret (RFC §6.1), so it is
        // NEVER echoed into a detail / log — the `D1` check id already identifies it.
        let mut conn = match connect(endpoint).await {
            Ok(conn) => conn,
            Err(err) => return classify_marker(&err),
        };
        let raw: Option<String> = match conn.get(MARKER_KEY).await {
            Ok(raw) => raw,
            Err(err) => return classify_marker(&err),
        };
        let Some(raw) = raw else {
            return MarkerProbeResult::Absent;
        };
        match serde_json::from_str::<BuildProvenance>(&raw) {
            Ok(prov) => MarkerProbeResult::Observed { sha: prov.sha },
            Err(err) => MarkerProbeResult::Unreadable {
                detail: format!("parse {MARKER_KEY} as BuildProvenance: {err}"),
            },
        }
    }
}

/// Map a `redis-rs` error from the marker read to its observation: any connect /
/// GET failure is `Unreadable`. The server error strings carry no secret, so the
/// `detail` is safe to surface (the endpoint, which embeds the secret, is not).
fn classify_marker(err: &redis::RedisError) -> MarkerProbeResult {
    MarkerProbeResult::Unreadable {
        detail: err.to_string(),
    }
}

/// Whether a `redis-rs` error is the server demanding auth (`NOAUTH` /
/// `WRONGPASS`) — the predicate the R2 / R3 error mappings share (R1 is
/// auth-aware and distinguishes the two codes itself, see `classify`).
fn is_auth_error(err: &redis::RedisError) -> bool {
    matches!(err.code(), Some("NOAUTH" | "WRONGPASS"))
}

/// Map a `redis-rs` error to the R1 round-trip's observation (RFC §6.1
/// auth-aware R1): a rejected secret (`WRONGPASS`) is `AuthRejected` (create/connect
/// divergence → `Fail`); a `NOAUTH` the probe could not satisfy is `AuthRequired`
/// (→ `Degraded`); anything else (connect, timeout, protocol) is `Unreachable`. The
/// server error strings carry no secret, so `detail` is safe to surface.
fn classify(err: &redis::RedisError) -> RedisProbeResult {
    match err.code() {
        Some("WRONGPASS") => RedisProbeResult::AuthRejected {
            detail: err.to_string(),
        },
        Some("NOAUTH") => RedisProbeResult::AuthRequired,
        _ => RedisProbeResult::Unreachable {
            detail: err.to_string(),
        },
    }
}

/// Map a `redis-rs` error to the R2 policy read's observation: an auth-demand
/// server error is `AuthRequired`; anything else is `Unreachable`.
fn classify_config(err: &redis::RedisError) -> RedisConfigResult {
    if is_auth_error(err) {
        RedisConfigResult::AuthRequired
    } else {
        RedisConfigResult::Unreachable {
            detail: err.to_string(),
        }
    }
}

/// Parse a `CONFIG GET appendonly / maxmemory / maxmemory-policy` reply into a
/// [`RedisConfigResult::Observed`]. An incomplete reply (a missing key) or a
/// non-numeric `maxmemory` is `Unreachable` — the server answered, but not in the
/// shape the policy comparison needs.
fn observe_policy(config: &HashMap<String, String>) -> RedisConfigResult {
    let (Some(appendonly), Some(maxmemory), Some(policy)) = (
        config.get("appendonly"),
        config.get("maxmemory"),
        config.get("maxmemory-policy"),
    ) else {
        return RedisConfigResult::Unreachable {
            detail: format!("incomplete CONFIG GET reply: {config:?}"),
        };
    };
    let Ok(maxmemory) = maxmemory.parse::<u64>() else {
        return RedisConfigResult::Unreachable {
            detail: format!("non-numeric maxmemory in CONFIG GET reply: {maxmemory:?}"),
        };
    };
    RedisConfigResult::Observed {
        appendonly: appendonly.as_str() == "yes",
        maxmemory,
        maxmemory_policy: policy.clone(),
    }
}

/// Best-effort delete of the sentinel key; a cleanup failure does not change the
/// round-trip's verdict.
async fn cleanup(conn: &mut redis::aio::MultiplexedConnection) {
    let _cleanup: redis::RedisResult<()> = conn.del(SENTINEL_KEY).await;
}

/// Open a fresh multiplexed connection to `endpoint`. A malformed URL or a failed
/// connect both surface as the `redis-rs` error, mapped by the caller.
async fn connect(endpoint: &str) -> Result<redis::aio::MultiplexedConnection, redis::RedisError> {
    redis::Client::open(endpoint)?
        .get_multiplexed_async_connection()
        .await
}

/// Map a `redis-rs` error from the cross-write probe to its observation: an
/// auth-demand server error is `AuthRequired`; anything else is `Unreachable`,
/// `context` naming the step that failed.
fn classify_cross(err: &redis::RedisError, context: &str) -> CrossWriteResult {
    if is_auth_error(err) {
        CrossWriteResult::AuthRequired
    } else {
        CrossWriteResult::Unreachable {
            detail: format!("{context}: {err}"),
        }
    }
}

/// A per-call-unique R3 sentinel key: a wall-clock nonce plus a process-monotonic
/// counter, namespaced under `agentry:provision:` so it never collides with brief
/// state.
fn cross_write_key() -> String {
    let seq = CROSS_WRITE_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    format!("agentry:provision:r3:cross:{nanos}:{seq}")
}

/// Best-effort delete of an R3 cross-write sentinel from the writer; a cleanup
/// failure does not change the probe's verdict.
async fn cleanup_key(conn: &mut redis::aio::MultiplexedConnection, key: &str) {
    let _cleanup: redis::RedisResult<()> = conn.del(key).await;
}

/// The local-podman-substrate implementation of [`NetworkProbe`]: it resolves a
/// container name on a podman network by running `getent hosts` from an ephemeral
/// container attached to that network. The probe `image` is injected — any image
/// carrying `getent` reachable on the network (the substrate's redis image
/// serves). `getent` is used rather than busybox `nslookup`, which does not
/// resolve against aardvark-dns.
///
/// See `specs/concepts/provisioning.md ## PodmanNetworkProbe`.
#[derive(Clone, Debug)]
pub struct PodmanNetworkProbe {
    image: String,
}

impl PodmanNetworkProbe {
    /// Build a probe that resolves names from an ephemeral container of `image`.
    pub fn new(image: impl Into<String>) -> Self {
        Self {
            image: image.into(),
        }
    }
}

#[async_trait]
impl NetworkProbe for PodmanNetworkProbe {
    async fn resolve(&self, network: &str, target: &str) -> DnsResolution {
        match network_probe::network_exists(network).await {
            Ok(true) => {}
            Ok(false) => {
                return DnsResolution::NetworkMissing {
                    detail: format!("podman network {network:?} not found"),
                };
            }
            Err(err) => {
                return DnsResolution::NetworkMissing {
                    detail: format!("could not run `podman network exists {network}`: {err}"),
                };
            }
        }
        match network_probe::run_getent(&self.image, network, target).await {
            Ok(output) => classify_getent(&output, network, target),
            Err(err) => DnsResolution::Unresolved {
                detail: format!("could not run `podman run … getent hosts {target}`: {err}"),
            },
        }
    }
}

/// Map a `getent hosts` invocation to the N1 observation: a zero exit carries the
/// resolved address (the first whitespace token of stdout); a non-zero exit is
/// `Unresolved`, carrying the exit status and stderr.
fn classify_getent(output: &std::process::Output, network: &str, target: &str) -> DnsResolution {
    if output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let address = stdout
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_string();
        DnsResolution::Resolved { address }
    } else {
        DnsResolution::Unresolved {
            detail: format!(
                "`getent hosts {target}` on {network} failed ({}): {}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            ),
        }
    }
}

/// The bounded timeout for the meili `/health` request — verify is not a hot path,
/// but a dead endpoint must not hang the probe.
const MEILI_HEALTH_TIMEOUT: Duration = Duration::from_secs(5);

/// The `reqwest` implementation of [`MeiliProbe`]: a `GET {url}/health` with a
/// bounded timeout against the model-injected meili `url`. A success status whose
/// body reports availability is `Available`; a non-success status or unexpected
/// body is `Unavailable`; a transport / connect error is `Unreachable`. Stateless
/// — it builds a fresh client per probe, since verify is not a hot path.
///
/// See `specs/concepts/provisioning.md ## HttpMeiliProbe`.
#[derive(Clone, Debug, Default)]
pub struct HttpMeiliProbe;

#[async_trait]
impl MeiliProbe for HttpMeiliProbe {
    async fn health(&self, url: &str) -> MeiliHealth {
        let client = match reqwest::Client::builder()
            .timeout(MEILI_HEALTH_TIMEOUT)
            .build()
        {
            Ok(client) => client,
            Err(err) => {
                return MeiliHealth::Unreachable {
                    detail: format!("build http client: {err}"),
                };
            }
        };
        let endpoint = format!("{}/health", url.trim_end_matches('/'));
        let response = match client.get(&endpoint).send().await {
            Ok(response) => response,
            Err(err) => {
                return MeiliHealth::Unreachable {
                    detail: format!("GET {endpoint}: {err}"),
                };
            }
        };
        let status = response.status();
        if !status.is_success() {
            return MeiliHealth::Unavailable {
                detail: format!("GET {endpoint} returned {status}"),
            };
        }
        match response.text().await {
            Ok(body) if body.contains("available") => MeiliHealth::Available,
            Ok(body) => MeiliHealth::Unavailable {
                detail: format!("unexpected /health body: {}", body.trim()),
            },
            Err(err) => MeiliHealth::Unavailable {
                detail: format!("read /health body: {err}"),
            },
        }
    }
}
