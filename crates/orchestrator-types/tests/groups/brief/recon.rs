//! Peer tests for the recon decision artifact (`ReconDecision` / `Citation`,
//! EPIC #1499 slice 1502). Pin the serde round-trip the executor's write-pass
//! gate relies on when it reads `/recon/decision.json` back off the shared
//! scratch dir between the recon and write passes.

use std::path::PathBuf;

use orchestrator_types::{Citation, ReconDecision};

#[test]
fn recon_decision_round_trips_through_serde() {
    let decision = ReconDecision {
        citations: vec![
            Citation {
                claim: "Spawner::run_agent(ctx, conn) -> Result<AgentOutcome>".to_string(),
                file: PathBuf::from("crates/orchestrator-runtime/src/spawner.rs"),
                line_start: 116,
                line_end: 120,
            },
            Citation {
                claim: "AgentOutcome.handle is moved out, not borrowed".to_string(),
                file: PathBuf::from("crates/orchestrator-runtime/src/spawner.rs"),
                line_start: 58,
                line_end: 63,
            },
        ],
    };

    let json = serde_json::to_string(&decision).expect("serialize ReconDecision");
    let back: ReconDecision = serde_json::from_str(&json).expect("deserialize ReconDecision");

    assert_eq!(
        back, decision,
        "ReconDecision must survive a serde round-trip"
    );
}

#[test]
fn recon_decision_deserializes_from_canonical_wire_shape() {
    // The exact shape the recon pass writes to /recon/decision.json.
    let raw = r#"{
        "citations": [
            {
                "claim": "WorkPermit.agent_id is the spawn agent id",
                "file": "crates/orchestrator-types/src/permit.rs",
                "line_start": 16,
                "line_end": 16
            }
        ]
    }"#;

    let decision: ReconDecision = serde_json::from_str(raw).expect("deserialize wire shape");
    assert_eq!(decision.citations.len(), 1);
    assert_eq!(
        decision.citations[0].file,
        PathBuf::from("crates/orchestrator-types/src/permit.rs")
    );
    assert_eq!(decision.citations[0].line_start, 16);
    assert_eq!(decision.citations[0].line_end, 16);
}

#[test]
fn recon_decision_with_empty_citations_round_trips() {
    let decision = ReconDecision { citations: vec![] };
    let json = serde_json::to_string(&decision).expect("serialize empty ReconDecision");
    let back: ReconDecision = serde_json::from_str(&json).expect("deserialize empty ReconDecision");
    assert!(
        back.citations.is_empty(),
        "an empty-citation decision must round-trip as empty (the gate rejects it, serde does not)"
    );
}
