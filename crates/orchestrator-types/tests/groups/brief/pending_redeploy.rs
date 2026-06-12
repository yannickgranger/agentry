use orchestrator_types::pending_redeploy::pending_redeploy_key;
use orchestrator_types::{now, PendingRedeploy, RedeployTarget};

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
