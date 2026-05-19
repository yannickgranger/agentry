//! Substrate-auth probe — verifies the host `claude` CLI's OAuth token
//! at brief intake, BEFORE any agent container spawns.
//!
//! Background. When the host's Claude Max OAuth token expires, every
//! brief that fans out into `claude -p ...` containers (coder,
//! ac-verifier, reviewer-claude) burns ~$0.85 + several minutes of
//! container wall-clock before the 401 surfaces and the FSM transitions
//! to Failed. The fix is a substrate-level probe at brief intake that
//! refuses-with-reason if the host's `claude` cannot reach the
//! Anthropic API.
//!
//! Mechanism. One Haiku-4.5 turn (cheapest model, ~$0.0001) with a
//! 10-second wall-clock timeout, behind a 60-second Redis cache so a
//! burst of parallel intakes only probes once. A 3-strikes circuit
//! breaker (also 60s TTL) lets the daemon fast-fail subsequent intakes
//! without re-probing while the token is known-bad; the circuit closes
//! naturally when the TTL elapses and the next intake retries.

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
/// Wall-clock budget for the underlying `claude --print ping` call.
pub const PROBE_TIMEOUT_SECONDS: u64 = 10;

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
    /// The probe parsed but signalled an authentication failure
    /// (e.g. `api_error_status: 401` or a 4xx-shaped error result).
    AuthFailed { status: u16, message: String },
    /// A Redis operation failed during probe orchestration.
    Redis(String),
}

impl std::fmt::Display for ProbeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProbeError::CircuitBreakerOpen => {
                write!(f, "circuit breaker open (3 probe failures in 60s)")
            }
            ProbeError::ProbeFailed { reason } => write!(f, "probe failed: {reason}"),
            ProbeError::AuthFailed { status, message } => {
                write!(f, "auth failed (status {status}): {message}")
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

/// Shell out to `claude --print 'ping' --output-format json --max-turns 1
/// --model claude-haiku-4-5-20251001`. The probe is healthy iff:
///   * the command exits 0 within [`PROBE_TIMEOUT_SECONDS`],
///   * stdout parses as a JSON object,
///   * the object's top-level `is_error` field is `false`,
///   * AND no `api_error_status` field carries a value >= 400.
struct ClaudeCliProbeRunner;

#[async_trait::async_trait]
impl ProbeRunner for ClaudeCliProbeRunner {
    async fn run(&self) -> Result<(), ProbeError> {
        let fut = tokio::process::Command::new("claude")
            .args([
                "--print",
                "ping",
                "--output-format",
                "json",
                "--max-turns",
                "1",
                "--model",
                "claude-haiku-4-5-20251001",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output();
        let out = match tokio::time::timeout(Duration::from_secs(PROBE_TIMEOUT_SECONDS), fut).await
        {
            Ok(Ok(o)) => o,
            Ok(Err(e)) => {
                return Err(ProbeError::ProbeFailed {
                    reason: format!("spawn failed: {e}"),
                });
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
        classify_response(&json)
    }
}

/// Apply the healthy/auth-failed/other-failure split to a parsed JSON
/// probe response. Pure so tests can pin every interesting payload
/// shape without invoking `claude`.
fn classify_response(json: &serde_json::Value) -> Result<(), ProbeError> {
    let obj = match json.as_object() {
        Some(o) => o,
        None => {
            return Err(ProbeError::ProbeFailed {
                reason: format!("expected JSON object, got {json}"),
            });
        }
    };
    let is_error = obj
        .get("is_error")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if let Some(status) = obj.get("api_error_status").and_then(|v| v.as_u64()) {
        if status >= 400 {
            let message = obj
                .get("result")
                .and_then(|v| v.as_str())
                .or_else(|| obj.get("error").and_then(|v| v.as_str()))
                .unwrap_or("")
                .to_string();
            return Err(ProbeError::AuthFailed {
                status: status as u16,
                message,
            });
        }
    }
    if is_error {
        let result = obj
            .get("result")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if let Some(status) = extract_status_from_message(&result) {
            return Err(ProbeError::AuthFailed {
                status,
                message: result,
            });
        }
        return Err(ProbeError::ProbeFailed {
            reason: format!("is_error=true: {result}"),
        });
    }
    Ok(())
}

/// Pull a 4xx HTTP status out of a free-text error message (e.g.
/// `"... API Error: 401 Invalid bearer token ..."`). Returns None when
/// no 3-digit 4xx number is present.
fn extract_status_from_message(msg: &str) -> Option<u16> {
    let mut digits = Vec::new();
    let bytes = msg.as_bytes();
    for i in 0..bytes.len().saturating_sub(2) {
        if bytes[i].is_ascii_digit()
            && bytes[i + 1].is_ascii_digit()
            && bytes[i + 2].is_ascii_digit()
        {
            let trailing_ok = bytes
                .get(i + 3)
                .map(|b| !b.is_ascii_digit())
                .unwrap_or(true);
            let leading_ok = if i == 0 {
                true
            } else {
                !bytes[i - 1].is_ascii_digit()
            };
            if trailing_ok && leading_ok {
                let s = &msg[i..i + 3];
                if let Ok(n) = s.parse::<u16>() {
                    if (400..500).contains(&n) {
                        digits.push(n);
                    }
                }
            }
        }
    }
    digits.first().copied()
}

async fn note_success(conn: &mut ConnectionManager) -> Result<(), ProbeError> {
    let now = chrono::Utc::now().to_rfc3339();
    let set: redis::RedisResult<()> = redis::cmd("SET")
        .arg(KEY_AUTH_PROBE_AT)
        .arg(&now)
        .arg("EX")
        .arg(PROBE_CACHE_TTL_SECONDS)
        .query_async(conn)
        .await;
    set.map_err(|e| ProbeError::Redis(e.to_string()))?;
    let _: redis::RedisResult<i64> = conn.del(KEY_AUTH_PROBE_FAILURES).await;
    Ok(())
}

async fn note_failure(conn: &mut ConnectionManager) -> Result<(), ProbeError> {
    let count: i64 = conn
        .incr(KEY_AUTH_PROBE_FAILURES, 1)
        .await
        .map_err(|e| ProbeError::Redis(e.to_string()))?;
    let _: redis::RedisResult<i64> = redis::cmd("EXPIRE")
        .arg(KEY_AUTH_PROBE_FAILURES)
        .arg(FAILURE_COUNTER_TTL_SECONDS)
        .query_async(conn)
        .await;
    if count >= FAILURE_THRESHOLD {
        let now = chrono::Utc::now().to_rfc3339();
        let _: redis::RedisResult<()> = redis::cmd("SET")
            .arg(KEY_AUTH_DOWN)
            .arg(&now)
            .arg("EX")
            .arg(CIRCUIT_BREAKER_TTL_SECONDS)
            .query_async(conn)
            .await;
    }
    Ok(())
}

async fn cache_fresh(conn: &mut ConnectionManager) -> Result<bool, ProbeError> {
    let n: i64 = conn
        .exists(KEY_AUTH_PROBE_AT)
        .await
        .map_err(|e| ProbeError::Redis(e.to_string()))?;
    Ok(n >= 1)
}

async fn circuit_open(conn: &mut ConnectionManager) -> Result<bool, ProbeError> {
    let n: i64 = conn
        .exists(KEY_AUTH_DOWN)
        .await
        .map_err(|e| ProbeError::Redis(e.to_string()))?;
    Ok(n >= 1)
}

/// Probe the host's `claude` CLI for a working OAuth token by making
/// one cheap, round-trip API call against claude-haiku-4-5. Cached for
/// 60s via Redis; circuit-broken after 3 consecutive failures.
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
