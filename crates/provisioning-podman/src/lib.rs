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
use provisioning::{RedisProbe, RedisProbeResult};
use redis::AsyncCommands;

mod redis_trio;
pub use redis_trio::run_r1_trio;

/// The sentinel key the R1 round-trip writes, reads back, and deletes. Namespaced
/// under `agentry:provision:` so it never collides with brief state.
const SENTINEL_KEY: &str = "agentry:provision:r1:sentinel";

/// The value written to (and expected back from) the sentinel key.
const SENTINEL_VALUE: &str = "r1-roundtrip";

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
        let client = match redis::Client::open(endpoint) {
            Ok(client) => client,
            Err(err) => {
                return RedisProbeResult::Unreachable {
                    detail: format!("open {endpoint}: {err}"),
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
}

/// Map a `redis-rs` error to the probe's observation: an auth-demand server
/// error (`NOAUTH` / `WRONGPASS`) is `AuthRequired`; anything else (connect,
/// timeout, protocol) is `Unreachable`.
fn classify(err: &redis::RedisError) -> RedisProbeResult {
    match err.code() {
        Some("NOAUTH" | "WRONGPASS") => RedisProbeResult::AuthRequired,
        _ => RedisProbeResult::Unreachable {
            detail: err.to_string(),
        },
    }
}

/// Best-effort delete of the sentinel key; a cleanup failure does not change the
/// round-trip's verdict.
async fn cleanup(conn: &mut redis::aio::MultiplexedConnection) {
    let _cleanup: redis::RedisResult<()> = conn.del(SENTINEL_KEY).await;
}
