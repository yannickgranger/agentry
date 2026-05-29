//! Tests for the substrate-MISCONF classification + bounded-retry path
//! (#1268 Slice A; recovered under #1387).
//!
//! Production incident 2026-05-27 03:35Z: Redis returned
//! `MISCONF: Errors writing to the AOF file: No space left on device`.
//! The daemon mis-classified the entire 1-minute window as
//! `SubstrateAuthDown` (auth was not the cause) with no retry, so every
//! brief intaken during the window landed in terminal `Failed` state.
//!
//! These tests pin the corrective behavior:
//!
//! * `is_retryable_returns_true_for_misconf` — pure-fn unit; the
//!   classifier recognizes the RESP2 `-MISCONF ...` reply.
//! * `is_retryable_returns_true_for_io_error` — host-side IoError class
//!   (connection reset / broken pipe / timeout) is retryable.
//! * `is_retryable_returns_true_for_tryagain` — server-side TRYAGAIN is
//!   retryable.
//! * `is_retryable_returns_false_for_auth_failure` — actual auth
//!   failures (the *real* `SubstrateAuthDown` shape) are NOT retryable;
//!   they must still flip the existing circuit-breaker path.
//! * `is_retryable_returns_false_for_type_error` — type / parse / exec
//!   abort errors are programmer/structural bugs, never retried.
//! * `auth_probe_retries_on_misconf_and_recovers` — when `cache_fresh`
//!   sees N consecutive MISCONF responses then a healthy one, the probe
//!   call succeeds without bubbling a `Persistence` error.
//! * `auth_probe_classifies_misconf_as_persistence_not_auth` — the
//!   variant emitted on exhausted MISCONF retries is
//!   `ProbeError::Persistence{detail}`, not `Redis(_)` and not
//!   `AuthFailed`.

use orchestrator_infra::errors::is_retryable;
use orchestrator_runtime::auth_probe::{retry_redis_op_with, ProbeError};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

fn misconf_redis_error() -> redis::RedisError {
    // RESP2 server-error reply. Redis sends `-MISCONF <detail>\r\n` on
    // AOF write failure / replication staleness; the parser folds
    // unknown error codes into `ServerError::ExtensionError`, and
    // `Value::extract_error` lifts that into a `RedisError` whose
    // `code()` returns `Some("MISCONF")` and whose `kind()` is
    // `ErrorKind::ExtensionError`.
    let raw = b"-MISCONF Errors writing to the AOF file: No space left on device\r\n";
    let v = redis::parse_redis_value(raw).expect("RESP2 MISCONF parses");
    v.extract_error()
        .expect_err("MISCONF Value is a ServerError, must lift to RedisError")
}

fn io_redis_error() -> redis::RedisError {
    let io = std::io::Error::new(
        std::io::ErrorKind::ConnectionReset,
        "test: connection reset",
    );
    redis::RedisError::from(io)
}

fn tryagain_redis_error() -> redis::RedisError {
    let raw = b"-TRYAGAIN slot busy, please retry\r\n";
    let v = redis::parse_redis_value(raw).expect("RESP2 TRYAGAIN parses");
    v.extract_error().expect_err("TRYAGAIN lifts to RedisError")
}

fn clusterdown_redis_error() -> redis::RedisError {
    let raw = b"-CLUSTERDOWN cluster is going down\r\n";
    let v = redis::parse_redis_value(raw).expect("RESP2 CLUSTERDOWN parses");
    v.extract_error()
        .expect_err("CLUSTERDOWN lifts to RedisError")
}

fn busy_loading_redis_error() -> redis::RedisError {
    let raw = b"-LOADING redis is loading the dataset\r\n";
    let v = redis::parse_redis_value(raw).expect("RESP2 LOADING parses");
    v.extract_error().expect_err("LOADING lifts to RedisError")
}

fn auth_failed_redis_error() -> redis::RedisError {
    // ErrorKind::AuthenticationFailed only arises client-side (post-AUTH
    // failure detection); construct via tuple From.
    redis::RedisError::from((
        redis::ErrorKind::AuthenticationFailed,
        "auth failed",
        "WRONGPASS invalid username-password pair".to_string(),
    ))
}

fn type_error_redis_error() -> redis::RedisError {
    redis::RedisError::from((redis::ErrorKind::TypeError, "type mismatch"))
}

#[test]
fn is_retryable_returns_true_for_misconf() {
    let e = misconf_redis_error();
    assert_eq!(e.code(), Some("MISCONF"), "sanity check on parser output");
    assert!(
        is_retryable(&e),
        "MISCONF must be retryable (#1268: AOF ENOSPC was transient)"
    );
}

#[test]
fn is_retryable_returns_true_for_io_error() {
    let e = io_redis_error();
    assert!(
        is_retryable(&e),
        "IO errors (connection reset, broken pipe) must be retryable"
    );
}

#[test]
fn is_retryable_returns_true_for_tryagain() {
    let e = tryagain_redis_error();
    assert!(
        is_retryable(&e),
        "TRYAGAIN is the canonical server-signaled retry hint"
    );
}

#[test]
fn is_retryable_returns_true_for_clusterdown() {
    let e = clusterdown_redis_error();
    assert!(
        is_retryable(&e),
        "CLUSTERDOWN is transient — cluster recovers on its own"
    );
}

#[test]
fn is_retryable_returns_true_for_busy_loading() {
    let e = busy_loading_redis_error();
    assert!(
        is_retryable(&e),
        "LOADING is transient — Redis is restoring AOF/RDB on startup"
    );
}

/// Pin the parser-to-kind mapping the production [`is_retryable`]
/// match arms depend on. The redis 0.27 parser folds the recognized
/// RESP2 server error codes (LOADING / TRYAGAIN / CLUSTERDOWN /
/// MASTERDOWN / NOSCRIPT / MOVED / ASK / READONLY / NOTBUSY / NOSUB /
/// EXECABORT) onto their matching `ErrorKind::*` variants in
/// `parser.rs` line 31-51. Anything else (e.g. MISCONF) lands in
/// `ServerError::ExtensionError` whose lift to `RedisError` reports
/// `ErrorKind::ExtensionError` + `code() == Some(<the code string>)` —
/// the path the explicit MISCONF code-check covers.
///
/// If a future redis crate upgrade reshuffles the table (e.g. demotes
/// LOADING into ExtensionError), the production match arm
/// `BusyLoadingError` would silently miss the LOADING case at runtime
/// — `is_retryable` would still return true here only because the
/// `to_string().contains("MISCONF")` short-circuit happens to fail
/// for LOADING. This test pins the contract so the upgrade trips a
/// test failure and forces an explicit code-check fallback for
/// LOADING (and any other future demotion) in `is_retryable`.
#[test]
fn parser_kind_mapping_pins_retryable_redis_errors() {
    let loading = busy_loading_redis_error();
    assert_eq!(
        loading.kind(),
        redis::ErrorKind::BusyLoadingError,
        "LOADING must map to BusyLoadingError (redis 0.27 parser.rs:35)"
    );

    let tryagain = tryagain_redis_error();
    assert_eq!(
        tryagain.kind(),
        redis::ErrorKind::TryAgain,
        "TRYAGAIN must map to TryAgain (redis 0.27 parser.rs:39)"
    );

    let clusterdown = clusterdown_redis_error();
    assert_eq!(
        clusterdown.kind(),
        redis::ErrorKind::ClusterDown,
        "CLUSTERDOWN must map to ClusterDown (redis 0.27 parser.rs:40)"
    );

    // MISCONF is NOT in the recognized table — parser folds it into
    // ExtensionError. This is the path the production code's
    // `e.code() == Some("MISCONF")` check covers.
    let misconf = misconf_redis_error();
    assert_eq!(
        misconf.kind(),
        redis::ErrorKind::ExtensionError,
        "MISCONF must map to ExtensionError (parser.rs:46-51 default branch)"
    );
    assert_eq!(misconf.code(), Some("MISCONF"));
}

#[test]
fn is_retryable_returns_false_for_auth_failure() {
    let e = auth_failed_redis_error();
    assert!(
        !is_retryable(&e),
        "auth failure is structural (rotated token); retry just burns budget"
    );
}

#[test]
fn is_retryable_returns_false_for_type_error() {
    let e = type_error_redis_error();
    assert!(
        !is_retryable(&e),
        "type error is a programmer bug; retry never converges"
    );
}

// ProbeError::Persistence variant existence — pinned via construction +
// pattern match. If this compiles, the variant is present.
#[test]
fn probe_error_persistence_variant_exists() {
    let e = ProbeError::Persistence {
        detail: "MISCONF: Errors writing to the AOF file: No space left on device".to_string(),
    };
    match e {
        ProbeError::Persistence { detail } => {
            assert!(detail.contains("MISCONF"), "detail carries the cause");
        }
        _ => unreachable!("just constructed Persistence"),
    }
}

#[test]
fn probe_error_persistence_display_distinguishes_from_redis() {
    let persistence = ProbeError::Persistence {
        detail: "MISCONF detail".to_string(),
    };
    let redis = ProbeError::Redis("opaque".to_string());
    let p = persistence.to_string();
    let r = redis.to_string();
    assert_ne!(p, r, "Persistence and Redis must render distinctly");
    assert!(
        p.contains("persistence") || p.contains("MISCONF"),
        "Persistence rendering must mention persistence-class: got {p}"
    );
}

// Schedule with zero-millisecond delays — tests verify retry COUNT and
// CLASSIFICATION semantics, not the production wall-clock budget. Per
// the brief constraint "no bare sleep > 100ms in tests".
const NO_SLEEP_SCHEDULE: [u64; 4] = [0, 0, 0, 0];

#[tokio::test]
async fn retry_redis_op_returns_first_success_without_retrying() {
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_seen = Arc::clone(&calls);
    let result: Result<i64, ProbeError> = retry_redis_op_with(
        || {
            let c = Arc::clone(&calls);
            async move {
                c.fetch_add(1, Ordering::SeqCst);
                Ok::<i64, redis::RedisError>(42)
            }
        },
        &NO_SLEEP_SCHEDULE,
    )
    .await;
    assert_eq!(result.expect("happy-path Ok"), 42);
    assert_eq!(
        calls_seen.load(Ordering::SeqCst),
        1,
        "happy path must NOT retry"
    );
}

#[tokio::test]
async fn auth_probe_retries_on_misconf_and_recovers() {
    // N=3 MISCONF failures, then success. The probe orchestration MUST
    // see attempt 4 succeed, and the retry count MUST be >= 3.
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_seen = Arc::clone(&calls);
    let result: Result<i64, ProbeError> = retry_redis_op_with(
        || {
            let c = Arc::clone(&calls);
            async move {
                let n = c.fetch_add(1, Ordering::SeqCst);
                if n < 3 {
                    Err(misconf_redis_error())
                } else {
                    Ok(7)
                }
            }
        },
        &NO_SLEEP_SCHEDULE,
    )
    .await;
    assert_eq!(result.expect("recovery on attempt 4 succeeds"), 7);
    assert_eq!(
        calls_seen.load(Ordering::SeqCst),
        4,
        "exactly 3 MISCONF failures + 1 success"
    );
}

#[tokio::test]
async fn auth_probe_classifies_misconf_as_persistence_not_auth() {
    // ALL attempts MISCONF — budget exhausts. The surfaced variant MUST
    // be Persistence{detail}, not Redis(_) and not AuthFailed.
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_seen = Arc::clone(&calls);
    let result: Result<i64, ProbeError> = retry_redis_op_with(
        || {
            let c = Arc::clone(&calls);
            async move {
                c.fetch_add(1, Ordering::SeqCst);
                Err::<i64, _>(misconf_redis_error())
            }
        },
        &NO_SLEEP_SCHEDULE,
    )
    .await;
    let err = result.expect_err("exhausted budget must surface error");
    match err {
        ProbeError::Persistence { detail } => {
            assert!(
                detail.contains("MISCONF"),
                "detail must carry MISCONF cause: got {detail}"
            );
        }
        other => panic!(
            "expected ProbeError::Persistence, got {other:?} — #1268 mis-classification regression"
        ),
    }
    assert_eq!(
        calls_seen.load(Ordering::SeqCst),
        NO_SLEEP_SCHEDULE.len() + 1,
        "all schedule slots consumed + initial attempt"
    );
}

#[tokio::test]
async fn retry_redis_op_short_circuits_on_non_retryable_error() {
    // Non-retryable error (AuthenticationFailed) must NOT consume any
    // retry budget — short-circuit on first failure per LOOP SEMANTICS.
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_seen = Arc::clone(&calls);
    let result: Result<i64, ProbeError> = retry_redis_op_with(
        || {
            let c = Arc::clone(&calls);
            async move {
                c.fetch_add(1, Ordering::SeqCst);
                Err::<i64, _>(auth_failed_redis_error())
            }
        },
        &NO_SLEEP_SCHEDULE,
    )
    .await;
    let err = result.expect_err("auth failure must surface");
    match err {
        ProbeError::Redis(_) => {}
        other => panic!("expected ProbeError::Redis (non-retryable), got {other:?}"),
    }
    assert_eq!(
        calls_seen.load(Ordering::SeqCst),
        1,
        "non-retryable error must NOT consume retry budget"
    );
}
