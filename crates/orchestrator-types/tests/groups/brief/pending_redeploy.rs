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
    };
    let json = serde_json::to_string(&marker).expect("serialize");
    let decoded: PendingRedeploy = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(decoded.targets, Vec::<RedeployTarget>::new());
}
