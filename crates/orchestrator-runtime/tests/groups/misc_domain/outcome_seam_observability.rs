//! Regression guard for the **outcome seam** transit observability.
//!
//! The outcome seam is where `finalize` turns an observed container exit
//! into a `Verdict`. Operators must be able to SEE what crossed the seam —
//! whether a terminal event arrived, the raw exit code, the attributed
//! cause, and the resulting verdict — instead of a death being silent or
//! opaque (the 2026-05-27..29 "random instability" experience). This test
//! mirrors `lifecycle_observability_test.rs`: it parses the source as text
//! and asserts the seam carries the structured `tracing` call, rather than
//! standing up a subscriber at runtime.

use std::fs;
use std::path::PathBuf;

fn spawner_src() -> String {
    // The spawner tree folded into the sibling `execution-podman` crate
    // (the §722-S3 keystone); this source-text test reads it from there.
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("execution-podman")
        .join("src")
        .join("spawner")
        .join("event_loop.rs");
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()))
}

#[test]
fn outcome_seam_emits_transit_log_with_load_bearing_fields() {
    let src = spawner_src();
    assert!(
        src.contains("outcome_seam"),
        "spawner.rs must tag the verdict-decision log with the `outcome_seam` \
         target so the seam transit is greppable in debug mode"
    );
    for field in ["exit_code", "terminal_event", "verdict", "attribution"] {
        assert!(
            src.contains(field),
            "the outcome-seam transit log must record `{field}` (what arrived \
             at the seam vs what didn't, plus the attributed cause)"
        );
    }
}

#[test]
fn outcome_seam_attributes_no_done_exit_instead_of_opaque_code() {
    let src = spawner_src();
    assert!(
        src.contains("AgentExitAttribution::classify"),
        "compute_verdict's no-done branch must attribute the exit via \
         AgentExitAttribution, not the opaque code= string"
    );
    assert!(
        !src.contains("agent exited without done event (code="),
        "the opaque `agent exited without done event (code=...)` string must be \
         gone — it collapsed every external kill into a fake agent crash"
    );
}

/// The level of the `tracing::LEVEL!(...)` call whose body contains `marker`.
fn tracing_level_for(src: &str, marker: &str) -> String {
    let idx = src
        .find(marker)
        .unwrap_or_else(|| panic!("transit marker not found in spawner.rs: {marker}"));
    let macro_idx = src[..idx]
        .rfind("tracing::")
        .unwrap_or_else(|| panic!("no `tracing::` macro precedes marker: {marker}"));
    src[macro_idx + "tracing::".len()..]
        .split('!')
        .next()
        .expect("str::split always yields at least one segment")
        .to_string()
}

#[test]
fn outcome_seam_pins_log_level_split() {
    // The level split is the contract, not an accident: a no-clean-exit
    // (sync path) must be visible at default INFO so an external kill is not
    // silent; the happy detach path stays at DEBUG so it doesn't flood. A
    // future swap of either level would silently defeat the observability —
    // this test fails if the split drifts.
    let src = spawner_src();
    assert_eq!(
        tracing_level_for(&src, "outcome seam (sync path)"),
        "info",
        "sync-path transit (no clean done event) must log at INFO"
    );
    assert_eq!(
        tracing_level_for(&src, "outcome seam (detach path)"),
        "debug",
        "detach-path transit (happy path) must log at DEBUG"
    );
}
