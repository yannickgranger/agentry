//! Mission cluster — SELECT chooser tests.
//! Exercises INV-mission-valuation-reaches-select: two MissionStates whose top
//! Tier-1 candidates differ in valuation produce a different chosen candidate.
//! Per specs/concepts/mission.md ## MissionTier.

use orchestrator_types::mission::{
    select, MissionIntent, MissionObjective, MissionState, OffensiveCandidate,
};
use orchestrator_types::target_repo::TargetRepo;
use std::collections::HashMap;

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

fn make_state(candidates: Vec<OffensiveCandidate>) -> MissionState {
    MissionState {
        progress: 0,
        in_flight: vec![],
        candidate_space: candidates,
        objective_states: HashMap::new(),
    }
}

fn make_candidate(issue_ref: u64, dep_ready: bool, unblock_count: u32) -> OffensiveCandidate {
    OffensiveCandidate {
        issue_ref,
        dep_ready,
        blast_radius: 0,
        unblock_count,
    }
}

#[test]
fn select_empty_candidate_space_returns_none() {
    let intent = MissionIntent {
        target_repo: make_repo(),
        objectives: vec![make_objective(100, 1)],
        select_rationale: None,
    };
    let state = make_state(vec![]);
    assert!(select(&intent, &state).is_none());
}

#[test]
fn select_single_candidate_returns_it_with_rationale() {
    let intent = MissionIntent {
        target_repo: make_repo(),
        objectives: vec![make_objective(100, 1)],
        select_rationale: None,
    };
    let state = make_state(vec![make_candidate(100, true, 2)]);
    let (chosen, rationale) = select(&intent, &state).expect("non-empty candidate space");
    assert_eq!(chosen.issue_ref, 100);
    assert!(!rationale.is_empty());
}

#[test]
fn select_tier1_lower_priority_wins() {
    // INV-mission-valuation-reaches-select: different priority → different pick.
    // Issue 100 has priority 1, issue 200 has priority 2 — issue 100 wins.
    let intent = MissionIntent {
        target_repo: make_repo(),
        objectives: vec![make_objective(100, 1), make_objective(200, 2)],
        select_rationale: None,
    };
    let state = make_state(vec![
        make_candidate(200, true, 0),
        make_candidate(100, true, 0),
    ]);
    let (chosen, _) = select(&intent, &state).expect("non-empty");
    assert_eq!(chosen.issue_ref, 100, "priority 1 beats priority 2");
}

#[test]
fn select_tier1_dep_ready_wins_at_equal_priority() {
    // INV-mission-valuation-reaches-select: dep_ready=true beats dep_ready=false.
    // Both issues share priority 1; dep_ready=true (issue 200) wins.
    let intent = MissionIntent {
        target_repo: make_repo(),
        objectives: vec![make_objective(100, 1), make_objective(200, 1)],
        select_rationale: None,
    };
    let state = make_state(vec![
        make_candidate(100, false, 5),
        make_candidate(200, true, 0),
    ]);
    let (chosen, _) = select(&intent, &state).expect("non-empty");
    assert_eq!(
        chosen.issue_ref, 200,
        "dep_ready=true beats dep_ready=false"
    );
}

#[test]
fn select_tier1_higher_unblock_count_wins() {
    // INV-mission-valuation-reaches-select: higher unblock_count wins.
    // Both share priority 1 and dep_ready=true; issue 200 has more unblock_count.
    let intent = MissionIntent {
        target_repo: make_repo(),
        objectives: vec![make_objective(100, 1), make_objective(200, 1)],
        select_rationale: None,
    };
    let state = make_state(vec![
        make_candidate(100, true, 1),
        make_candidate(200, true, 5),
    ]);
    let (chosen, _) = select(&intent, &state).expect("non-empty");
    assert_eq!(
        chosen.issue_ref, 200,
        "unblock_count=5 beats unblock_count=1"
    );
}

#[test]
fn select_rationale_records_key_components() {
    let intent = MissionIntent {
        target_repo: make_repo(),
        objectives: vec![make_objective(42, 3)],
        select_rationale: None,
    };
    let state = make_state(vec![make_candidate(42, true, 7)]);
    let (_, rationale) = select(&intent, &state).expect("non-empty");
    // Rationale must reference the issue, priority, dep_ready, and unblock_count.
    assert!(rationale.contains("42"), "rationale records issue_ref");
    assert!(rationale.contains("3"), "rationale records priority");
    assert!(rationale.contains("7"), "rationale records unblock_count");
}

#[test]
fn select_valuation_flip_changes_pick() {
    // INV-mission-valuation-reaches-select core: swapping unblock_count values
    // flips the chosen candidate — the ranked valuation reaches and changes the pick.
    let intent = MissionIntent {
        target_repo: make_repo(),
        objectives: vec![make_objective(100, 1), make_objective(200, 1)],
        select_rationale: None,
    };

    // State A: issue 100 has higher unblock_count → issue 100 wins.
    let state_a = make_state(vec![
        make_candidate(100, true, 10),
        make_candidate(200, true, 1),
    ]);
    let (chosen_a, _) = select(&intent, &state_a).expect("non-empty");
    assert_eq!(chosen_a.issue_ref, 100);

    // State B: issue 200 has higher unblock_count → issue 200 wins.
    let state_b = make_state(vec![
        make_candidate(100, true, 1),
        make_candidate(200, true, 10),
    ]);
    let (chosen_b, _) = select(&intent, &state_b).expect("non-empty");
    assert_eq!(chosen_b.issue_ref, 200);

    // The two states produce different picks — valuation reaches the chooser.
    assert_ne!(chosen_a.issue_ref, chosen_b.issue_ref);
}
