//! Error type for the runtime.

use std::path::PathBuf;
use thiserror::Error;

/// True when `e` represents a *transient* Redis failure class — one that
/// a bounded exponential-backoff retry is allowed to attempt.
///
/// Production incident 2026-05-27 (#1268): the daemon mapped `MISCONF`
/// (Redis AOF write failure with the disk recovered by the time the next
/// attempt fired) onto the same terminal-rejection path as a genuine
/// auth failure. Every brief intaken during the 1-minute window
/// terminal-failed without retry. This predicate is the discriminator
/// the substrate-auth probe and any other intake-critical Redis touch
/// uses to decide whether to back off and retry vs. surface a structural
/// failure.
///
/// Retryable classes:
///   * `MISCONF` — Redis declines writes (AOF disk full, replication
///     staleness). Operational, self-healing.
///   * `IoError` — connection reset, broken pipe, host-side timeout.
///   * `TryAgain` — server-signaled "retry me" (cluster slot busy).
///   * `ClusterDown` — cluster is electing a master; transient.
///   * `BusyLoadingError` — Redis is rehydrating AOF/RDB on startup.
///   * `MasterDown` — Sentinel/cluster failover in progress.
///
/// Non-retryable classes:
///   * `AuthenticationFailed` — rotated token / wrong password;
///     re-issuing burns budget.
///   * `TypeError` / `ExecAbortError` / `ParseError` — programmer
///     errors; retry never converges.
///   * `ResponseError` and other server errors not in the retryable
///     list — surface them.
///
/// The `kind()`-to-RESP2-code contract these match arms depend on is
/// pinned by `parser_kind_mapping_pins_retryable_redis_errors` in
/// `orchestrator-runtime/tests/substrate_misconf_retry_test.rs`: a future
/// redis-crate upgrade that demotes any recognized code (LOADING /
/// TRYAGAIN / CLUSTERDOWN / MASTERDOWN) into `ExtensionError` trips that
/// test, forcing an explicit `code()`-check fallback to be added here.
pub fn is_retryable(e: &redis::RedisError) -> bool {
    use redis::ErrorKind;
    // Server-side MISCONF arrives via the parser as `ExtensionError`
    // with `code() == Some("MISCONF")` (the parser folds any unknown
    // RESP2 error code into `ServerError::ExtensionError`; see redis
    // 0.27 parser.rs line 47). The fallback `to_string()` check covers
    // test-constructed errors that take the `WithDescriptionAndDetail`
    // path; both shapes render "MISCONF" verbatim.
    if e.code() == Some("MISCONF") || e.to_string().contains("MISCONF") {
        return true;
    }
    // The `kind()` arms cover error codes the redis 0.27 parser
    // recognizes natively (parser.rs:31-51 hot-path table) — LOADING,
    // TRYAGAIN, CLUSTERDOWN, MASTERDOWN — plus client-side IoError
    // (connection reset, broken pipe). Pinned by
    // `parser_kind_mapping_pins_retryable_redis_errors` in the peer
    // test crate: a future redis upgrade that demotes any of these
    // codes into `ExtensionError` will trip that test, forcing an
    // explicit `code()`-check fallback to be added here.
    matches!(
        e.kind(),
        ErrorKind::IoError
            | ErrorKind::TryAgain
            | ErrorKind::ClusterDown
            | ErrorKind::BusyLoadingError
            | ErrorKind::MasterDown
    )
}

#[derive(Debug, Error)]
pub enum Error {
    #[error("redis: {0}")]
    Redis(#[from] redis::RedisError),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("podman: {0}")]
    Podman(String),
    #[error("failed to load role from {path}: {source}")]
    RoleLoadFailed {
        path: PathBuf,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync + 'static>,
    },
    #[error("failed to load topology from {path}: {source}")]
    TopologyLoadFailed {
        path: PathBuf,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync + 'static>,
    },
    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("not found: {kind} {key}")]
    NotFound { kind: &'static str, key: String },
    #[error("config: {0}")]
    Config(String),
    #[error("spawn: {0}")]
    Spawn(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Bridge the kernel-side `Executor` port error into the runtime error so a
/// port failure still propagates through `orchestrator_infra::Result` with `?`
/// (RFC-provisioning §11 P-Executor). The port lives in `orchestrator-types`
/// and cannot name this infra error; this `From` closes the loop on the
/// infra side, which already depends on the kernel.
impl From<orchestrator_types::ExecutorError> for Error {
    fn from(e: orchestrator_types::ExecutorError) -> Self {
        Error::Spawn(e.to_string())
    }
}
