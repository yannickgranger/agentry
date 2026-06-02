//! Pure unit tests pinning the recon gate-block trace event shape (precursor to
//! Spawner-trait retirement, #723).
//!
//! `recon_block_trace_events(brief_id, role_name)` builds the two
//! projector-translatable events the gate-block path emits. These tests pin the
//! projector-translatability invariant without Redis or a Spawner double — the
//! pure essence of `recon_two_pass.rs::recon_gate_blocks_write_pass_when_no_decision`'s
//! trace-event regression guard.

use orchestrator_runtime::executor::localpodman::recon_block_trace_events;

#[test]
fn recon_block_events_pin_projector_translatability() {
    let brief_id = orchestrator_types::BriefId("brf_test-recon-block".to_string());
    let role_name = "coder-claude-agentry";

    let events = recon_block_trace_events(&brief_id, role_name);

    assert_eq!(
        events.len(),
        2,
        "recon_block_trace_events must return exactly 2 events (spawned + terminated)"
    );

    // event[0]: CoderStarted — translate_spawn decodes a spawned Event ONLY
    // when the payload carries role_name; its absence silently drops the event.
    match &events[0].kind {
        orchestrator_types::EventKind::Event { payload } => {
            assert_eq!(
                payload["agent_event"].as_str(),
                Some("spawned"),
                "event[0] payload.agent_event must be \"spawned\" for translate_spawn to decode CoderStarted"
            );
            assert_eq!(
                payload["role_name"].as_str(),
                Some(role_name),
                "event[0] payload.role_name must equal the supplied role_name; \
                 its absence silently drops the CoderStarted decode in translate_spawn"
            );
        }
        other => panic!(
            "event[0] must be EventKind::Event (spawned) for CoderStarted decode; got {other:?}"
        ),
    }

    // event[1]: RoleDone(ReworkNeeded) — translate_done decodes RoleDone ONLY
    // from EventKind::Done carrying EventVerdict::ReworkNeeded.
    match &events[1].kind {
        orchestrator_types::EventKind::Done { verdict, .. } => {
            assert_eq!(
                *verdict,
                orchestrator_types::EventVerdict::ReworkNeeded,
                "event[1] verdict must be ReworkNeeded for translate_done to decode RoleDone"
            );
        }
        other => panic!(
            "event[1] must be EventKind::Done(ReworkNeeded) for RoleDone decode; got {other:?}"
        ),
    }
}
