//! Mission cluster — MissionIntent serde round-trip.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.

use orchestrator_types::mission::{MissionIntent, MissionObjective};
use orchestrator_types::target_repo::TargetRepo;

#[test]
fn mission_intent_roundtrip() {
    let intent = MissionIntent {
        target_repo: "yg/agentry"
            .parse::<TargetRepo>()
            .expect("valid target_repo"),
        objectives: vec![MissionObjective {
            issue_number: 692,
            priority: 1,
            rationale: "P2 wake/dispatch precursor".to_string(),
            derivation_source: "roadmap current-the-agentry-way.md P2".to_string(),
        }],
        select_rationale: Some("top of active cluster".to_string()),
    };
    let json = serde_json::to_string(&intent).expect("serialize");
    let back: MissionIntent = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(intent, back, "MissionIntent must serde round-trip exactly");
    assert_eq!(
        back.objectives[0].derivation_source, "roadmap current-the-agentry-way.md P2",
        "objectives carry their derivation source (auditable seed)"
    );
}
