//! Pure unit tests pinning the two-pass plan shape (precursor to Spawner-trait
//! retirement, #723).
//!
//! `plan_passes_shape(recon_phase)` projects each planned pass to its two
//! load-bearing flags `(workspace_readonly, suppress_fsm_events)`. These tests
//! pin the contract without Redis or a Spawner double — the pure essence of
//! `recon_two_pass.rs`'s `recon_phase_plans_two_passes` /
//! `recon_phase_false_single_pass`, decoupled from the injection machinery.

use orchestrator_runtime::executor::localpodman::plan_passes_shape;

#[test]
fn plan_passes_shape_pins_two_pass_planning() {
    assert_eq!(
        plan_passes_shape(true),
        vec![(true, true), (false, false)],
        "recon_phase=true must plan a :ro FSM-suppressed recon pass \
         followed by a :rw FSM-emitting write pass"
    );

    assert_eq!(
        plan_passes_shape(false),
        vec![(false, false)],
        "recon_phase=false must plan exactly one :rw FSM-emitting write pass"
    );
}
