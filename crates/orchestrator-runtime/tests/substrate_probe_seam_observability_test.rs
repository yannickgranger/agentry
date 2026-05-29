//! Regression guard for the substrate-auth intake gate (seam 3a).
//!
//! The gate must derive its reject reason from the `ProbeError` variant via
//! `probe_reject_reason_code` — which NAMES the failure zone — instead of
//! emitting a hardcoded `"SubstrateAuthDown"` for every probe error, and
//! must log the chosen `reason_code` so the transit is greppable. Mirrors
//! `lifecycle_observability_test.rs`: parses the source as text.

use std::fs;
use std::path::PathBuf;

fn intake_src() -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("intake_validation.rs");
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()))
}

#[test]
fn intake_routes_probe_reject_through_reason_classifier() {
    let src = intake_src();
    assert!(
        src.contains("probe_reject_reason_code(&probe_err)"),
        "the substrate-auth intake gate must derive the reject reason from the \
         ProbeError variant via probe_reject_reason_code, not a hardcoded string"
    );
}

#[test]
fn intake_does_not_hardcode_auth_down_at_emit_site() {
    let src = intake_src();
    assert!(
        !src.contains("emit_intake_reject(brief, \"SubstrateAuthDown\""),
        "the probe-reject emit must not hardcode SubstrateAuthDown — a missing \
         claude binary would mis-present as auth-down (the 2026-05-27 misdiagnosis)"
    );
}

#[test]
fn intake_logs_the_named_reason_code_in_the_probe_reject_warn() {
    let src = intake_src();
    // Pin the field to the probe-reject warn specifically (a bare
    // `contains("reason_code")` would pass on any of the ~15 unrelated uses).
    // Fields precede the message in `tracing::warn!`, so slice the window
    // BEFORE the message marker and require `reason_code` in it.
    let msg = "intake-reject: substrate auth probe failed";
    let idx = src
        .find(msg)
        .expect("probe-reject warn message not found in intake_validation.rs");
    let window = &src[idx.saturating_sub(400)..idx];
    assert!(
        window.contains("reason_code"),
        "the substrate-auth reject warn must carry the named reason_code field so \
         the failure zone (auth-down vs probe-unrunnable) is visible in the trace"
    );
}
