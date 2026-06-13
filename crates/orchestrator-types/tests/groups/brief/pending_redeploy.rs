use orchestrator_types::pending_redeploy::pending_redeploy_key;
use orchestrator_types::{
    now, PendingRedeploy, RedeployTarget, PENDING_REDEPLOY_STALE_AFTER_SECONDS,
};

// ---------------------------------------------------------------------------
// Key accessor
// ---------------------------------------------------------------------------

#[test]
fn pending_redeploy_key_byte_shape() {
    assert_eq!(
        pending_redeploy_key(),
        "agentry:pending_redeploy",
        "well-known key shape must not change without a migration"
    );
}

// ---------------------------------------------------------------------------
// Serde round-trip
// ---------------------------------------------------------------------------

fn sample_marker() -> PendingRedeploy {
    PendingRedeploy {
        requesting_session: "captain-cli".to_string(),
        merged_base_sha: "abc123def456".to_string(),
        targets: vec![RedeployTarget::Daemon, RedeployTarget::CaptainCli],
        requested_at: now(),
        quiesced_at: None,
    }
}

#[test]
fn serde_round_trip() {
    let marker = sample_marker();
    let json = serde_json::to_string(&marker).expect("serialize");
    let decoded: PendingRedeploy = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(decoded, marker);
}

#[test]
fn old_record_without_quiesced_at_deserializes_as_none() {
    // Backward-compat: a marker written before the quiesced_at field was
    // added must deserialize with quiesced_at = None, not fail.
    let old_json = r#"{"requesting_session":"s","merged_base_sha":"sha","targets":[],"requested_at":"2026-01-01T00:00:00Z"}"#;
    let decoded: PendingRedeploy = serde_json::from_str(old_json)
        .expect("old record must deserialize even without quiesced_at");
    assert!(
        decoded.quiesced_at.is_none(),
        "quiesced_at must default to None for old records"
    );
}

#[test]
fn quiesced_at_none_is_omitted_from_json() {
    let marker = sample_marker(); // quiesced_at: None
    let json = serde_json::to_string(&marker).expect("serialize");
    assert!(
        !json.contains("quiesced_at"),
        "quiesced_at = None must be omitted from the serialized JSON (skip_serializing_if)"
    );
}

#[test]
fn targets_wire_form_is_snake_case() {
    let marker = PendingRedeploy {
        requesting_session: "s".to_string(),
        merged_base_sha: "sha".to_string(),
        targets: vec![
            RedeployTarget::Daemon,
            RedeployTarget::OrchestratorCli,
            RedeployTarget::CaptainCli,
            RedeployTarget::RoleRunner,
        ],
        requested_at: now(),
        quiesced_at: None,
    };
    let json = serde_json::to_string(&marker).expect("serialize");
    assert!(
        json.contains("\"daemon\""),
        "Daemon must serialize as snake_case 'daemon'"
    );
    assert!(
        json.contains("\"orchestrator_cli\""),
        "OrchestratorCli must serialize as snake_case 'orchestrator_cli'"
    );
    assert!(
        json.contains("\"captain_cli\""),
        "CaptainCli must serialize as snake_case 'captain_cli'"
    );
    assert!(
        json.contains("\"role_runner\""),
        "RoleRunner must serialize as snake_case 'role_runner'"
    );
}

// ---------------------------------------------------------------------------
// Marker age / staleness (#1969 — boot announce)
// ---------------------------------------------------------------------------

#[test]
fn age_seconds_is_elapsed_since_requested_at() {
    let mut marker = sample_marker();
    let base = now();
    marker.requested_at = base - chrono::Duration::seconds(120);
    assert_eq!(marker.age_seconds(base), 120);
}

#[test]
fn age_seconds_saturates_at_zero_for_future_requested_at() {
    // Clock skew: a marker stamped slightly in the future must not yield a
    // negative age (which would underflow the staleness comparison).
    let mut marker = sample_marker();
    let base = now();
    marker.requested_at = base + chrono::Duration::seconds(30);
    assert_eq!(marker.age_seconds(base), 0);
}

#[test]
fn fresh_marker_is_not_stale() {
    let mut marker = sample_marker();
    let base = now();
    marker.requested_at =
        base - chrono::Duration::seconds(PENDING_REDEPLOY_STALE_AFTER_SECONDS - 1);
    assert!(
        !marker.is_stale(base),
        "a marker just under the threshold must not be flagged stale"
    );
}

#[test]
fn marker_past_threshold_is_stale() {
    let mut marker = sample_marker();
    let base = now();
    marker.requested_at =
        base - chrono::Duration::seconds(PENDING_REDEPLOY_STALE_AFTER_SECONDS + 1);
    assert!(
        marker.is_stale(base),
        "a marker past the staleness threshold must be flagged suspect"
    );
}

#[test]
fn marker_exactly_at_threshold_is_not_stale() {
    // `is_stale` uses strict `>`; the boundary second is not yet suspect.
    let mut marker = sample_marker();
    let base = now();
    marker.requested_at = base - chrono::Duration::seconds(PENDING_REDEPLOY_STALE_AFTER_SECONDS);
    assert!(
        !marker.is_stale(base),
        "the exact-threshold marker must not be flagged stale (strict greater-than)"
    );
}

#[test]
fn empty_targets_round_trips() {
    let marker = PendingRedeploy {
        requesting_session: "session-id".to_string(),
        merged_base_sha: "deadbeef".to_string(),
        targets: vec![],
        requested_at: now(),
        quiesced_at: None,
    };
    let json = serde_json::to_string(&marker).expect("serialize");
    let decoded: PendingRedeploy = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(decoded.targets, Vec::<RedeployTarget>::new());
}
