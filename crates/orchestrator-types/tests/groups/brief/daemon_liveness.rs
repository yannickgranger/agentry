use orchestrator_types::daemon_liveness::daemon_liveness_key;
use orchestrator_types::{now, DaemonLiveness, LivenessState};

// ---------------------------------------------------------------------------
// Key accessor
// ---------------------------------------------------------------------------

#[test]
fn daemon_liveness_key_byte_shape() {
    assert_eq!(
        daemon_liveness_key(),
        "agentry:daemon:liveness",
        "well-known key shape must not change without a migration"
    );
}

// ---------------------------------------------------------------------------
// State enum: wire form + tag
// ---------------------------------------------------------------------------

#[test]
fn state_wire_form_is_snake_case() {
    let cases = [
        (LivenessState::Idle, "\"idle\""),
        (LivenessState::RedeployHold, "\"redeploy_hold\""),
        (LivenessState::AwaitingPermit, "\"awaiting_permit\""),
        (LivenessState::Dispatching, "\"dispatching\""),
    ];
    for (state, want) in cases {
        let json = serde_json::to_string(&state).expect("serialize state");
        assert_eq!(json, want, "{state:?} must serialize snake_case");
    }
}

#[test]
fn state_tag_matches_wire_form() {
    // The dashboard badge + log lines render `tag()`; it must equal the
    // serde discriminator so the visible label never drifts from the
    // persisted value.
    for state in [
        LivenessState::Idle,
        LivenessState::RedeployHold,
        LivenessState::AwaitingPermit,
        LivenessState::Dispatching,
    ] {
        let json = serde_json::to_string(&state).expect("serialize");
        let tag_quoted = format!("\"{}\"", state.tag());
        assert_eq!(json, tag_quoted, "tag() must equal the serde wire form");
    }
}

// ---------------------------------------------------------------------------
// Record: constructor + serde round-trip
// ---------------------------------------------------------------------------

#[test]
fn new_stamps_all_fields() {
    let ts = now();
    let liveness = DaemonLiveness::new(LivenessState::Idle, "1781285794728-0", ts);
    assert_eq!(liveness.state, LivenessState::Idle);
    assert_eq!(liveness.cursor, "1781285794728-0");
    assert_eq!(liveness.ts, ts);
}

#[test]
fn serde_round_trip() {
    let liveness = DaemonLiveness::new(LivenessState::RedeployHold, "1781285794728-5", now());
    let json = serde_json::to_string(&liveness).expect("serialize");
    let decoded: DaemonLiveness = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(decoded, liveness);
}

#[test]
fn cursor_accepts_str_and_string() {
    // `new` takes `impl Into<String>`; both the loop's `&last_id` (String)
    // and the stream-id `&sid` (String) must flow in without an explicit
    // conversion at the call site.
    let from_str = DaemonLiveness::new(LivenessState::Dispatching, "abc", now());
    let from_string = DaemonLiveness::new(LivenessState::Dispatching, String::from("abc"), now());
    assert_eq!(from_str.cursor, from_string.cursor);
}
