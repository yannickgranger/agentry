//! Mission cluster — ORIENT fold tests.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.

use orchestrator_types::brief::BriefId;
use orchestrator_types::mission::{
    orient, MissionIntent, MissionObjective, ObjectiveState, OffensiveCandidate,
};
use orchestrator_types::target_repo::TargetRepo;

fn make_repo() -> TargetRepo {
    "yg/agentry".parse().expect("valid target_repo")
}

fn make_objective(issue_number: u64, priority: u8) -> MissionObjective {
    MissionObjective {
        issue_number,
        priority,
        rationale: format!("test objective {issue_number}"),
        derivation_source: "test".to_string(),
    }
}

#[test]
fn orient_empty_intent_produces_empty_state() {
    let intent = MissionIntent {
        target_repo: make_repo(),
        objectives: vec![],
        select_rationale: None,
    };
    let state = orient(&intent, vec![], vec![], &[], &[], &[]);
    assert_eq!(state.progress, 0);
    assert!(state.in_flight.is_empty());
    assert!(state.candidate_space.is_empty());
    assert!(state.objective_states.is_empty());
}

#[test]
fn orient_pending_when_no_snapshot_data() {
    let intent = MissionIntent {
        target_repo: make_repo(),
        objectives: vec![make_objective(100, 1), make_objective(200, 2)],
        select_rationale: None,
    };
    let state = orient(&intent, vec![], vec![], &[], &[], &[]);
    assert_eq!(state.objective_states[&100], ObjectiveState::Pending);
    assert_eq!(state.objective_states[&200], ObjectiveState::Pending);
    assert_eq!(state.progress, 0);
}

#[test]
fn orient_active_when_in_active_issue_numbers() {
    let intent = MissionIntent {
        target_repo: make_repo(),
        objectives: vec![make_objective(100, 1), make_objective(200, 2)],
        select_rationale: None,
    };
    let state = orient(&intent, vec![], vec![], &[100], &[], &[]);
    assert_eq!(state.objective_states[&100], ObjectiveState::Active);
    assert_eq!(state.objective_states[&200], ObjectiveState::Pending);
}

#[test]
fn orient_blocked_when_candidate_dep_not_ready() {
    let intent = MissionIntent {
        target_repo: make_repo(),
        objectives: vec![make_objective(100, 1)],
        select_rationale: None,
    };
    let candidates = vec![OffensiveCandidate {
        issue_ref: 100,
        dep_ready: false,
        blast_radius: 3,
        unblock_count: 0,
    }];
    let state = orient(&intent, candidates, vec![], &[], &[], &[]);
    assert_eq!(state.objective_states[&100], ObjectiveState::Blocked);
}

#[test]
fn orient_candidate_dep_ready_leaves_pending() {
    let intent = MissionIntent {
        target_repo: make_repo(),
        objectives: vec![make_objective(100, 1)],
        select_rationale: None,
    };
    let candidates = vec![OffensiveCandidate {
        issue_ref: 100,
        dep_ready: true,
        blast_radius: 2,
        unblock_count: 0,
    }];
    let state = orient(&intent, candidates, vec![], &[], &[], &[]);
    // dep_ready=true does not flip state; only dep_ready=false causes Blocked
    assert_eq!(state.objective_states[&100], ObjectiveState::Pending);
}

#[test]
fn orient_abandoned_takes_priority_over_active() {
    let intent = MissionIntent {
        target_repo: make_repo(),
        objectives: vec![make_objective(100, 1)],
        select_rationale: None,
    };
    // Both abandoned and active — Abandoned wins (terminal state)
    let state = orient(&intent, vec![], vec![], &[100], &[100], &[]);
    assert_eq!(state.objective_states[&100], ObjectiveState::Abandoned);
}

#[test]
fn orient_escalated_takes_priority_over_active() {
    let intent = MissionIntent {
        target_repo: make_repo(),
        objectives: vec![make_objective(100, 1)],
        select_rationale: None,
    };
    let state = orient(&intent, vec![], vec![], &[100], &[], &[100]);
    assert_eq!(state.objective_states[&100], ObjectiveState::Escalated);
}

#[test]
fn orient_in_flight_brief_ids_carried_to_state() {
    let intent = MissionIntent {
        target_repo: make_repo(),
        objectives: vec![],
        select_rationale: None,
    };
    let brief_ids = vec![
        BriefId("brf_abc".to_string()),
        BriefId("brf_def".to_string()),
    ];
    let state = orient(&intent, vec![], brief_ids.clone(), &[], &[], &[]);
    assert_eq!(state.in_flight, brief_ids);
}

#[test]
fn orient_candidate_space_carried_to_state() {
    let intent = MissionIntent {
        target_repo: make_repo(),
        objectives: vec![make_objective(100, 1)],
        select_rationale: None,
    };
    let candidates = vec![
        OffensiveCandidate {
            issue_ref: 100,
            dep_ready: true,
            blast_radius: 5,
            unblock_count: 0,
        },
        OffensiveCandidate {
            issue_ref: 200,
            dep_ready: false,
            blast_radius: 1,
            unblock_count: 0,
        },
    ];
    let state = orient(&intent, candidates.clone(), vec![], &[], &[], &[]);
    assert_eq!(state.candidate_space, candidates);
}

#[test]
fn orient_progress_always_zero_in_p2() {
    // Achieved is never set without BriefOutcome (gated B6); progress must be 0.
    let intent = MissionIntent {
        target_repo: make_repo(),
        objectives: vec![
            make_objective(1, 1),
            make_objective(2, 2),
            make_objective(3, 3),
        ],
        select_rationale: None,
    };
    let state = orient(&intent, vec![], vec![], &[1, 2], &[3], &[]);
    // 1 and 2 are Active, 3 is Abandoned — none are Achieved
    assert_eq!(state.progress, 0);
}

#[test]
fn orient_objective_not_in_intent_not_in_states() {
    let intent = MissionIntent {
        target_repo: make_repo(),
        objectives: vec![make_objective(100, 1)],
        select_rationale: None,
    };
    // Candidate for an issue not in the intent — does not appear in objective_states
    let candidates = vec![OffensiveCandidate {
        issue_ref: 999,
        dep_ready: false,
        blast_radius: 0,
        unblock_count: 0,
    }];
    let state = orient(&intent, candidates, vec![], &[], &[], &[]);
    assert!(!state.objective_states.contains_key(&999));
    assert_eq!(state.objective_states[&100], ObjectiveState::Pending);
}

#[test]
fn orient_state_serde_roundtrip() {
    let intent = MissionIntent {
        target_repo: make_repo(),
        objectives: vec![make_objective(42, 1)],
        select_rationale: None,
    };
    let state = orient(
        &intent,
        vec![OffensiveCandidate {
            issue_ref: 42,
            dep_ready: true,
            blast_radius: 7,
            unblock_count: 0,
        }],
        vec![BriefId("brf_test".to_string())],
        &[],
        &[],
        &[],
    );
    let json = serde_json::to_string(&state).expect("serialize");
    let back: orchestrator_types::mission::MissionState =
        serde_json::from_str(&json).expect("deserialize");
    assert_eq!(state, back);
}
