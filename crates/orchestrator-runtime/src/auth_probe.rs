//! Substrate-auth probe — verifies the host `claude` CLI's OAuth token
//! at brief intake, BEFORE any agent container spawns.
//!
//! Background. When the host's Claude Max OAuth token expires, every
//! brief that fans out into `claude -p ...` containers (coder,
//! ac-verifier, reviewer-claude) burns ~$0.85 + several minutes of
//! container wall-clock before the 401 surfaces and the FSM transitions
//! to Failed. The fix is a substrate-level probe at brief intake that
//! refuses-with-reason if the host's `claude` is not authenticated.
//!
//! Mechanism. One `claude auth status --json` call — the CLI's own
//! OAuth-token status check: no model inference, no project context, no
//! token cost, sub-second — with a [`PROBE_TIMEOUT_SECONDS`] wall-clock
//! timeout, behind a 60-second Redis cache so a burst of parallel intakes
//! only probes once. A 3-strikes circuit breaker (also 60s TTL) lets the
//! daemon fast-fail subsequent intakes without re-probing while the token
//! is known-bad; the circuit closes naturally when the TTL elapses and
//! the next intake retries.

use orchestrator_infra::errors::is_retryable;
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use std::process::Stdio;
use std::time::Duration;

/// Redis key holding the UTC RFC3339 timestamp of the last successful
/// probe. TTL [`PROBE_CACHE_TTL_SECONDS`]; while present, intake
/// proceeds without re-probing.
pub const KEY_AUTH_PROBE_AT: &str = "agentry:substrate:auth_probe_at";
/// Redis key set when the failure counter reaches
/// [`FAILURE_THRESHOLD`]. While present, every intake is rejected
/// without probing. TTL [`CIRCUIT_BREAKER_TTL_SECONDS`].
pub const KEY_AUTH_DOWN: &str = "agentry:substrate:auth_down";
/// Redis counter, incremented on each probe failure and DEL'd on first
/// success. EXPIREs every increment to [`FAILURE_COUNTER_TTL_SECONDS`]
/// so a stale failure can never accumulate across hours.
pub const KEY_AUTH_PROBE_FAILURES: &str = "agentry:substrate:auth_probe_failures";

/// Consecutive failures within a [`FAILURE_COUNTER_TTL_SECONDS`] window
/// that flip the breaker.
pub const FAILURE_THRESHOLD: i64 = 3;
/// Fresh-cache TTL.
pub const PROBE_CACHE_TTL_SECONDS: usize = 60;
/// Circuit-breaker TTL.
pub const CIRCUIT_BREAKER_TTL_SECONDS: usize = 60;
/// Failure-counter TTL.
pub const FAILURE_COUNTER_TTL_SECONDS: usize = 60;
/// Wall-clock budget for the underlying `claude auth status` call.
pub const PROBE_TIMEOUT_SECONDS: u64 = 10;

/// Exponential-backoff schedule, milliseconds, applied AFTER each
/// retryable failure. The total attempt count is `RETRY_BACKOFF_MS.len()
/// + 1` (one initial + one per backoff slot). Cumulative wall-clock
/// ceiling = sum of slots = ~15s — bounded so a stalled MISCONF window
/// cannot block the intake task indefinitely. Used by the
/// substrate-persistence retry helper [`retry_redis_op_with`].
pub const RETRY_BACKOFF_MS: [u64; 4] = [1_000, 2_000, 4_000, 8_000];

/// Outcome of a successful [`check_substrate_auth`] call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeOutcome {
    /// Cache hit — last successful probe was within the past
    /// [`PROBE_CACHE_TTL_SECONDS`]. No `claude` call this time.
    Fresh,
    /// The probe ran during this call and the substrate is healthy.
    HealthyAfterProbe,
}

/// Why [`check_substrate_auth`] refused to clear intake.
#[derive(Debug)]
pub enum ProbeError {
    /// 3 consecutive failures in the past 60s; the breaker is open.
    /// Intake rejects without re-probing.
    CircuitBreakerOpen,
    /// The probe call exited non-zero, timed out, or its stdout was
    /// not parseable JSON.
    ProbeFailed { reason: String },
    /// The host `claude` binary could not be spawned because it was not
    /// found on PATH (`ErrorKind::NotFound`). A MISCONFIGURATION, not an
    /// expired token: routed to `SubstrateProbeUnrunnable` at intake, NOT
    /// `SubstrateAuthDown`. Split out so a PATH-missing binary stops
    /// mis-presenting as "auth down" (2026-05-27 misdiagnosis).
    BinaryNotFound { binary: String },
    /// The probe ran but the host is not authenticated (`claude auth
    /// status` reported `loggedIn: false`).
    AuthFailed { status: u16, message: String },
    /// A Redis operation failed during probe orchestration with a
    /// *transient persistence-class* error (MISCONF, IoError, TryAgain,
    /// ClusterDown, BusyLoading, MasterDown — see
    /// [`orchestrator_infra::errors::is_retryable`]) AND the bounded
    /// retry budget (5 attempts within ~15s — see [`RETRY_BACKOFF_MS`])
    /// was exhausted. Distinct from [`ProbeError::Redis`] so intake can
    /// emit `SubstratePersistenceDown` (a separate reason-code class
    /// from `SubstrateAuthDown`) and a future operator slice can park
    /// the brief instead of terminal-failing it. Filed for #1268.
    Persistence { detail: String },
    /// A Redis operation failed during probe orchestration with a
    /// non-retryable structural error (auth, type, parse) OR retries
    /// exhausted on a non-persistence class. Surfaces the underlying
    /// error string.
    Redis(String),
}

impl std::fmt::Display for ProbeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProbeError::CircuitBreakerOpen => {
                write!(f, "circuit breaker open (3 probe failures in 60s)")
            }
            ProbeError::ProbeFailed { reason } => write!(f, "probe failed: {reason}"),
            ProbeError::BinaryNotFound { binary } => write!(
                f,
                "probe binary `{binary}` not found on PATH (misconfiguration, not auth-down)"
            ),
            ProbeError::AuthFailed { status, message } => {
                write!(f, "auth failed (status {status}): {message}")
            }
            ProbeError::Persistence { detail } => {
                write!(f, "redis persistence-class failure: {detail}")
            }
            ProbeError::Redis(e) => write!(f, "redis: {e}"),
        }
    }
}

impl std::error::Error for ProbeError {}

/// Strategy seam for the probe call. The production path shells out to
/// the host `claude` binary; tests inject a stub via
/// [`check_substrate_auth_with`] to exercise the orchestration logic
/// without depending on a real binary on PATH.
#[async_trait::async_trait]
pub trait ProbeRunner: Send + Sync {
    async fn run(&self) -> Result<(), ProbeError>;
}

/// Shell out to `claude auth status --json` — the CLI's own OAuth-token
/// status check (no model inference, no project context, sub-second).
/// The probe is healthy iff:
///   * the command exits 0 within [`PROBE_TIMEOUT_SECONDS`],
///   * stdout parses as a JSON object,
///   * AND the object's top-level `loggedIn` field is `true`.
struct ClaudeCliProbeRunner;

#[async_trait::async_trait]
impl ProbeRunner for ClaudeCliProbeRunner {
    async fn run(&self) -> Result<(), ProbeError> {
        let fut = tokio::process::Command::new("claude")
            .args(["auth", "status", "--json"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output();
        let out = match tokio::time::timeout(Duration::from_secs(PROBE_TIMEOUT_SECONDS), fut).await
        {
            Ok(Ok(o)) => o,
            Ok(Err(e)) => {
                return Err(classify_run_spawn_error("claude", &e));
            }
            Err(_) => {
                return Err(ProbeError::ProbeFailed {
                    reason: format!("timed out after {PROBE_TIMEOUT_SECONDS}s"),
                });
            }
        };
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            let stdout = String::from_utf8_lossy(&out.stdout);
            let exit = out
                .status
                .code()
                .map(|c| c.to_string())
                .unwrap_or_else(|| "signal".into());
            return Err(ProbeError::ProbeFailed {
                reason: format!(
                    "exit {exit}: stderr={} stdout={}",
                    stderr.trim(),
                    stdout.trim()
                ),
            });
        }
        let stdout = String::from_utf8_lossy(&out.stdout);
        let json: serde_json::Value = match serde_json::from_str(stdout.trim()) {
            Ok(v) => v,
            Err(e) => {
                return Err(ProbeError::ProbeFailed {
                    reason: format!("stdout not JSON: {e}; got={}", stdout.trim()),
                });
            }
        };
        classify_auth_status(&json)
    }
}

/// Classify a spawn-time `std::io::Error` from the probe shell-out. A
/// `NotFound` kind means the `claude` binary is not on PATH — a host
/// misconfiguration that must NOT read as an expired token; everything else
/// (permission denied, would-block, etc.) stays a generic `ProbeFailed`.
///
/// `pub` for peer-test visibility (`substrate_probe_attribution_test`); the
/// arch ban on inline `#[cfg(test)]` in `src/` forces it out here.
/// (per intake_validation.md ## ProbeError)
pub fn classify_run_spawn_error(binary: &str, e: &std::io::Error) -> ProbeError {
    if e.kind() == std::io::ErrorKind::NotFound {
        ProbeError::BinaryNotFound {
            binary: binary.to_string(),
        }
    } else {
        ProbeError::ProbeFailed {
            reason: format!("spawn failed: {e}"),
        }
    }
}

/// Apply the healthy / auth-failed / malformed split to a parsed
/// `claude auth status --json` response. Pure so tests can pin every
/// payload shape without invoking `claude`.
fn classify_auth_status(json: &serde_json::Value) -> Result<(), ProbeError> {
    let obj = match json.as_object() {
        Some(o) => o,
        None => {
            return Err(ProbeError::ProbeFailed {
                reason: format!("expected JSON object, got {json}"),
            });
        }
    };
    match obj.get("loggedIn").and_then(|v| v.as_bool()) {
        Some(true) => Ok(()),
        Some(false) => Err(ProbeError::AuthFailed {
            status: 401,
            message: "claude auth status reports loggedIn=false".to_string(),
        }),
        None => Err(ProbeError::ProbeFailed {
            reason: format!("auth status missing boolean `loggedIn` field: {json}"),
        }),
    }
}

async fn note_success(conn: &mut ConnectionManager) -> Result<(), ProbeError> {
    let now = chrono::Utc::now().to_rfc3339();
    // #1387 — this cache write is intake-critical and propagates via `?`: a
    // MISCONF here (AOF ENOSPC) would otherwise surface as
    // `ProbeError::Redis` → `SubstrateAuthDown` and REJECT a brief whose
    // probe actually SUCCEEDED. Wrap it in the same bounded retry the gating
    // reads (`cache_fresh` / `circuit_open`) use, so a transient
    // persistence-class failure classifies as `Persistence`
    // (→ `SubstratePersistenceDown`), not auth-down. `note_failure`
    // deliberately stays un-retried: its result is discarded by the caller
    // (`let _ = note_failure(...)`), so a MISCONF there cannot change the
    // intake outcome.
    let _: () = retry_redis_op(|| async {
        let mut c = conn.clone();
        c.set_ex(KEY_AUTH_PROBE_AT, &now, PROBE_CACHE_TTL_SECONDS as u64)
            .await
    })
    .await?;
    let _: redis::RedisResult<i64> = conn.del(KEY_AUTH_PROBE_FAILURES).await;
    Ok(())
}

async fn note_failure(conn: &mut ConnectionManager) -> Result<(), ProbeError> {
    let count: i64 = conn
        .incr(KEY_AUTH_PROBE_FAILURES, 1)
        .await
        .map_err(|e| ProbeError::Redis(e.to_string()))?;
    let _: redis::RedisResult<i64> = conn
        .expire(KEY_AUTH_PROBE_FAILURES, FAILURE_COUNTER_TTL_SECONDS as i64)
        .await;
    if count >= FAILURE_THRESHOLD {
        let now = chrono::Utc::now().to_rfc3339();
        let _: redis::RedisResult<()> = conn
            .set_ex(KEY_AUTH_DOWN, &now, CIRCUIT_BREAKER_TTL_SECONDS as u64)
            .await;
    }
    Ok(())
}

/// Lifts a [`redis::RedisError`] into the right [`ProbeError`] variant.
/// Retryable persistence-class failures (see
/// [`orchestrator_infra::errors::is_retryable`]) → `Persistence`; every
/// other shape → `Redis(_)`. The discrimination matters at intake time:
/// `Persistence` emits the new `SubstratePersistenceDown` reason-code
/// kind so operators can tell an AOF-disk-full window from a rotated
/// OAuth token.
fn classify_redis_error(e: &redis::RedisError) -> ProbeError {
    if is_retryable(e) {
        ProbeError::Persistence {
            detail: e.to_string(),
        }
    } else {
        ProbeError::Redis(e.to_string())
    }
}

/// Bounded retry around a Redis operation with an injectable backoff
/// schedule. Retries while the error classifies as retryable per
/// [`orchestrator_infra::errors::is_retryable`] up to
/// `schedule.len() + 1` attempts (one initial + one per backoff slot);
/// the cumulative wall-clock ceiling is the sum of `schedule`. On a
/// non-retryable error or once the budget is exhausted, returns the
/// *last* error lifted via [`classify_redis_error`] — so a stalled
/// MISCONF window surfaces as `ProbeError::Persistence`, not as
/// `Redis(_)`.
///
/// Short-circuit on first non-retryable failure is the intended
/// behavior (per CLAUDE.md ## Brief discipline #### Quality-sensitive
/// brief verb-narrowing — LOOP SEMANTICS).
///
/// `pub` test seam — exposed so the #1268 peer test can pass an empty
/// or short schedule and exercise every branch (success-on-first,
/// retry-then-succeed, exhaust-budget, short-circuit-on-non-retryable)
/// without sleeping for the full 15s production schedule.
pub async fn retry_redis_op_with<F, Fut, T>(mut op: F, schedule: &[u64]) -> Result<T, ProbeError>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = redis::RedisResult<T>>,
{
    let mut attempt: usize = 0;
    loop {
        match op().await {
            Ok(v) => return Ok(v),
            Err(e) if !is_retryable(&e) => return Err(classify_redis_error(&e)),
            Err(e) => {
                if attempt >= schedule.len() {
                    return Err(classify_redis_error(&e));
                }
                let delay = schedule[attempt];
                attempt += 1;
                if delay > 0 {
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                }
            }
        }
    }
}

/// Production wrapper around [`retry_redis_op_with`] using the
/// `RETRY_BACKOFF_MS` schedule — total budget ~15s across 5 attempts.
/// Used by the substrate-auth probe's Redis touches (`cache_fresh`,
/// `circuit_open`).
async fn retry_redis_op<F, Fut, T>(op: F) -> Result<T, ProbeError>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = redis::RedisResult<T>>,
{
    retry_redis_op_with(op, &RETRY_BACKOFF_MS).await
}

async fn cache_fresh(conn: &mut ConnectionManager) -> Result<bool, ProbeError> {
    let n: i64 = retry_redis_op(|| async {
        // The connection clone is cheap (Arc-multiplexed); we re-acquire
        // a mutable borrow per attempt.
        let mut c = conn.clone();
        c.exists(KEY_AUTH_PROBE_AT).await
    })
    .await?;
    Ok(n >= 1)
}

async fn circuit_open(conn: &mut ConnectionManager) -> Result<bool, ProbeError> {
    let n: i64 = retry_redis_op(|| async {
        let mut c = conn.clone();
        c.exists(KEY_AUTH_DOWN).await
    })
    .await?;
    Ok(n >= 1)
}

/// Probe the host's `claude` CLI for a valid OAuth token via
/// `claude auth status --json` (no model inference). Cached for 60s via
/// Redis; circuit-broken after 3 consecutive failures.
///
/// Returns `Ok(ProbeOutcome::Fresh)` when the cache key is set and
/// intake should proceed without re-probing;
/// `Ok(ProbeOutcome::HealthyAfterProbe)` when the probe just ran and
/// succeeded; `Err(ProbeError)` when the probe failed or the circuit
/// breaker is open.
pub async fn check_substrate_auth(
    conn: &mut ConnectionManager,
) -> Result<ProbeOutcome, ProbeError> {
    check_substrate_auth_with(conn, &ClaudeCliProbeRunner).await
}

/// Test seam — same orchestration as [`check_substrate_auth`] but the
/// underlying `claude` shell-out is supplied as a trait object, so the
/// peer test can drive every branch without a real binary on PATH.
pub async fn check_substrate_auth_with(
    conn: &mut ConnectionManager,
    runner: &dyn ProbeRunner,
) -> Result<ProbeOutcome, ProbeError> {
    if circuit_open(conn).await? {
        return Err(ProbeError::CircuitBreakerOpen);
    }
    if cache_fresh(conn).await? {
        return Ok(ProbeOutcome::Fresh);
    }
    match runner.run().await {
        Ok(()) => {
            note_success(conn).await?;
            Ok(ProbeOutcome::HealthyAfterProbe)
        }
        Err(e) => {
            let _ = note_failure(conn).await;
            Err(e)
        }
    }
}
