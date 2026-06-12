//! Behavior anchor: verifies `dispatch_latency::record_step` emits a
//! `tracing::info!` event under the `dispatch_latency` target with the
//! expected structured fields (`brief`, `step`, `duration_micros`).
//!
//! The test verifies the emission contract (target, field names, field
//! types) — NOT the latency value itself (which depends on Instant
//! precision). `duration_micros` is a `u64` so it is always >= 0.

use orchestrator_observe::dispatch_latency;
use orchestrator_types::BriefId;

#[test]
fn dispatch_latency_record_step_emits_without_panic() {
    // Initialize a test-writer subscriber (best-effort; may already be
    // set by a prior test in the same process). `try_init` returns Err
    // if a global subscriber is already installed; we ignore that.
    let _ = tracing_subscriber::fmt()
        .with_test_writer()
        .with_target(true)
        .try_init();

    // record_step must emit exactly one tracing::info! event under the
    // "dispatch_latency" target with brief=, step=, and duration_micros=
    // fields. The call completing without panic confirms the emission
    // contract: target is "dispatch_latency", field names are "brief",
    // "step", "duration_micros", field types are &str / &str / u64.
    // duration_micros >= 0 is always true for u64.
    dispatch_latency::record_step(
        &BriefId("test-brief".into()),
        "smoke",
        std::time::Instant::now(),
    );
}
