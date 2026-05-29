//! Seam 3a — substrate-auth probe failure-zone attribution.
//!
//! A missing/unrunnable host `claude` binary (`ErrorKind::NotFound` at
//! spawn) is a MISCONFIGURATION, not an expired token. Before this seam,
//! EVERY probe error — binary-not-found included — was emitted at intake as
//! the single opaque reason `SubstrateAuthDown`, so a PATH-missing `claude`
//! mis-presented as "auth down" and cost hours of misdiagnosis on
//! 2026-05-27. RED→GREEN proof that the probe seam now NAMES the zone:
//! `BinaryNotFound → SubstrateProbeUnrunnable`, distinct from
//! `AuthFailed`/`CircuitBreakerOpen → SubstrateAuthDown`.
//!
//! Pure peer tests (no Redis, no real binary): `classify_run_spawn_error`
//! and `probe_reject_reason_code` are `pub` (the arch ban on inline
//! `#[cfg(test)]` in `src/` forces the classifiers out to peer visibility).

use orchestrator_runtime::auth_probe::{classify_run_spawn_error, ProbeError};
use orchestrator_runtime::intake_validation::probe_reject_reason_code;
use std::io::{Error as IoError, ErrorKind};

#[test]
fn missing_binary_classifies_as_binary_not_found() {
    let e = IoError::from(ErrorKind::NotFound);
    match classify_run_spawn_error("claude", &e) {
        ProbeError::BinaryNotFound { binary } => assert_eq!(binary, "claude"),
        other => panic!("ErrorKind::NotFound must classify as BinaryNotFound, got {other:?}"),
    }
}

#[test]
fn other_spawn_errors_stay_probe_failed() {
    let e = IoError::from(ErrorKind::PermissionDenied);
    match classify_run_spawn_error("claude", &e) {
        ProbeError::ProbeFailed { .. } => {}
        other => panic!("non-NotFound spawn error must stay ProbeFailed, got {other:?}"),
    }
}

#[test]
fn binary_not_found_routes_to_unrunnable_not_auth_down() {
    let code = probe_reject_reason_code(&ProbeError::BinaryNotFound {
        binary: "claude".into(),
    });
    assert_eq!(
        code, "SubstrateProbeUnrunnable",
        "a missing claude binary is a misconfiguration, not auth-down"
    );
}

#[test]
fn auth_failed_still_routes_to_auth_down() {
    let code = probe_reject_reason_code(&ProbeError::AuthFailed {
        status: 401,
        message: "loggedIn=false".into(),
    });
    assert_eq!(code, "SubstrateAuthDown");
}

#[test]
fn circuit_breaker_routes_to_auth_down() {
    assert_eq!(
        probe_reject_reason_code(&ProbeError::CircuitBreakerOpen),
        "SubstrateAuthDown"
    );
}

#[test]
fn redis_error_routes_to_auth_down() {
    // A Redis hiccup during probe orchestration is not a host
    // misconfiguration; it conservatively stays SubstrateAuthDown.
    assert_eq!(
        probe_reject_reason_code(&ProbeError::Redis("connection refused".into())),
        "SubstrateAuthDown"
    );
}

#[test]
fn generic_probe_failed_routes_to_auth_down() {
    // Narrow split (per 51d3f42): only the NotFound case is reclassified.
    // Timeout / non-zero-exit / non-JSON stay SubstrateAuthDown — they can
    // be transient API trouble, not necessarily a host misconfiguration.
    let code = probe_reject_reason_code(&ProbeError::ProbeFailed {
        reason: "timed out".into(),
    });
    assert_eq!(code, "SubstrateAuthDown");
}

#[test]
fn persistence_routes_to_substrate_persistence_down() {
    // #1387 (#1268 Slice A) — a transient Redis persistence-class failure
    // (MISCONF / AOF-ENOSPC after the bounded retry budget exhausted) is an
    // INFRA incident, NOT an auth incident. It MUST carry a distinct reason
    // code so operators triage `df -h` + AOF disk space rather than
    // `claude login`, and so the brief is not collapsed into the same
    // terminal auth-down path that lost every brief during the 2026-05-27
    // 03:35Z disk-pressure window.
    let code = probe_reject_reason_code(&ProbeError::Persistence {
        detail: "MISCONF: Errors writing to the AOF file: No space left on device".into(),
    });
    assert_eq!(
        code, "SubstratePersistenceDown",
        "transient persistence-class failure must not collapse into SubstrateAuthDown"
    );
}
