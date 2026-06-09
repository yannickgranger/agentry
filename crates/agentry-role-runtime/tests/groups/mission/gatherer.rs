//! Behavior tests for `mission_gatherer` — intent loading, candidate derivation,
//! and pure wake assembly. Per `specs/concepts/mission.md`.
//!
//! All tests here are pure or use tempdir fixtures — no Redis, no forge
//! connections, no hardcoded URLs. I/O-dependent paths are exercised by the
//! `mission-wake-runner` binary end-to-end.

use agentry_role_runtime::mission_gatherer::{
    assemble_from_snapshot, derive_candidate_fields, load_mission_intent,
};
use orchestrator_types::{
    BriefId, MissionIntent, MissionObjective, ObjectiveState, OffensiveCandidate,
};

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

fn make_intent_with_objective(issue_number: u64, priority: u8) -> MissionIntent {
    MissionIntent {
        target_repo: "yg/agentry".parse().expect("parse target_repo"),
        objectives: vec![MissionObjective {
            issue_number,
            priority,
            rationale: "test objective".to_string(),
            derivation_source: "test".to_string(),
        }],
        select_rationale: None,
    }
}

const MINIMAL_MISSION_TOML: &str = r#"
target_repo = "yg/agentry"

[[objectives]]
issue_number = 42
priority = 1
rationale = "P2 frontier spine"
derivation_source = "docs/roadmap.md"
"#;

const TWO_OBJECTIVE_TOML: &str = r#"
target_repo = "yg/agentry"

[[objectives]]
issue_number = 10
priority = 1
rationale = "high priority"
derivation_source = "docs/roadmap.md"

[[objectives]]
issue_number = 20
priority = 2
rationale = "lower priority"
derivation_source = "docs/roadmap.md"
"#;

// ---------------------------------------------------------------------------
// load_mission_intent — absent-artifact and present-artifact cases
// ---------------------------------------------------------------------------

#[test]
fn load_intent_absent_artifact_returns_no_mission() {
    let dir = tempfile::tempdir().expect("tempdir");
    let result = load_mission_intent(dir.path()).expect("should not error on absent artifact");
    assert!(
        result.is_none(),
        "absent .agentry/mission.toml must yield no-mission (None)"
    );
}

#[test]
fn load_intent_parses_valid_toml() {
    let dir = tempfile::tempdir().expect("tempdir");
    let agentry_dir = dir.path().join(".agentry");
    std::fs::create_dir_all(&agentry_dir).expect("create .agentry dir");
    std::fs::write(agentry_dir.join("mission.toml"), MINIMAL_MISSION_TOML)
        .expect("write mission.toml");

    let result = load_mission_intent(dir.path())
        .expect("should not error on valid toml")
        .expect("should find the artifact");
    assert_eq!(result.objectives.len(), 1);
    assert_eq!(result.objectives[0].issue_number, 42);
    assert_eq!(result.objectives[0].priority, 1);
}

#[test]
fn load_intent_parses_two_objectives() {
    let dir = tempfile::tempdir().expect("tempdir");
    let agentry_dir = dir.path().join(".agentry");
    std::fs::create_dir_all(&agentry_dir).expect("create .agentry dir");
    std::fs::write(agentry_dir.join("mission.toml"), TWO_OBJECTIVE_TOML)
        .expect("write mission.toml");

    let result = load_mission_intent(dir.path())
        .expect("should not error on valid toml")
        .expect("should find the artifact");
    assert_eq!(result.objectives.len(), 2);
    assert_eq!(result.objectives[0].issue_number, 10);
    assert_eq!(result.objectives[1].issue_number, 20);
}

// ---------------------------------------------------------------------------
// derive_candidate_fields — dep_ready and unblock_count derivation
// ---------------------------------------------------------------------------

#[test]
fn derive_candidate_returns_none_for_closed_issue() {
    // Issue 5 is NOT in the open set → closed → not a candidate
    let open = vec![(1u64, "some work"), (2u64, "other work")];
    assert!(
        derive_candidate_fields(5, &open).is_none(),
        "closed issue (not in open set) must return None"
    );
}

#[test]
fn derive_candidate_dep_ready_when_no_blocked_by() {
    let open = vec![(1u64, "standalone issue")];
    let (dep_ready, unblock_count) =
        derive_candidate_fields(1, &open).expect("open issue must yield Some");
    assert!(dep_ready, "issue with no blocked-by must be dep_ready");
    assert_eq!(unblock_count, 0);
}

#[test]
fn derive_candidate_dep_not_ready_when_dep_is_open() {
    // Issue 1 is blocked by #2; #2 is open
    let open = vec![(1u64, "blocked by #2"), (2u64, "upstream")];
    let (dep_ready, _) = derive_candidate_fields(1, &open).expect("issue 1 is open");
    assert!(
        !dep_ready,
        "dep_ready must be false when blocked-by #2 is open"
    );
}

#[test]
fn derive_candidate_dep_ready_when_dep_is_closed() {
    // Issue 1 is blocked by #99; #99 is NOT in the open set (closed)
    let open = vec![(1u64, "blocked by #99")];
    let (dep_ready, _) = derive_candidate_fields(1, &open).expect("issue 1 is open");
    assert!(
        dep_ready,
        "dep_ready must be true when blocked-by #99 is not in the open set (closed)"
    );
}

#[test]
fn derive_candidate_unblock_count_reflects_downstream_blockers() {
    // Issues 2 and 3 both reference issue 1 as a blocker
    let open = vec![
        (1u64, "the upstream"),
        (2u64, "blocked by #1"),
        (3u64, "blocked by #1 and needs review"),
        (4u64, "independent"),
    ];
    let (_, unblock_count) = derive_candidate_fields(1, &open).expect("issue 1 is open");
    assert_eq!(
        unblock_count, 2,
        "unblock_count must be 2: issues 2 and 3 reference #1"
    );
}

#[test]
fn derive_candidate_does_not_count_self_in_unblock() {
    // Pathological: issue 1 references itself — should not count in unblock_count
    let open = vec![(1u64, "blocked by #1")];
    let (_, unblock_count) = derive_candidate_fields(1, &open).expect("issue 1 is open");
    assert_eq!(
        unblock_count, 0,
        "self-reference must not count in unblock_count"
    );
}

#[test]
fn derive_candidate_unblock_count_zero_when_none_downstream() {
    let open = vec![(1u64, "no blockers"), (2u64, "independent")];
    let (_, unblock_count) = derive_candidate_fields(1, &open).expect("issue 1 is open");
    assert_eq!(
        unblock_count, 0,
        "unblock_count must be 0 when no other issue references #1"
    );
}

// ---------------------------------------------------------------------------
// assemble_from_snapshot — pure orient + select composition
// ---------------------------------------------------------------------------

#[test]
fn assemble_selects_only_candidate_when_dep_ready() {
    let intent = make_intent_with_objective(42, 1);
    let candidates = vec![OffensiveCandidate {
        issue_ref: 42,
        dep_ready: true,
        blast_radius: 0,
        unblock_count: 0,
    }];
    let (chosen, state) = assemble_from_snapshot(&intent, candidates, vec![], vec![]);
    let (candidate, rationale) = chosen.expect("should select the single dep_ready candidate");
    assert_eq!(candidate.issue_ref, 42);
    assert!(
        rationale.contains("42"),
        "rationale must reference issue number 42"
    );
    assert_eq!(state.candidate_space.len(), 1);
}

#[test]
fn assemble_returns_none_chosen_when_no_candidates() {
    let intent = make_intent_with_objective(42, 1);
    let (chosen, state) = assemble_from_snapshot(&intent, vec![], vec![], vec![]);
    assert!(
        chosen.is_none(),
        "empty candidate space must yield no chosen candidate"
    );
    assert!(state.candidate_space.is_empty());
}

#[test]
fn assemble_selects_higher_priority_over_lower() {
    let intent = MissionIntent {
        target_repo: "yg/agentry".parse().expect("parse target_repo"),
        objectives: vec![
            MissionObjective {
                issue_number: 10,
                priority: 2,
                rationale: "lower priority".to_string(),
                derivation_source: "test".to_string(),
            },
            MissionObjective {
                issue_number: 20,
                priority: 1,
                rationale: "higher priority".to_string(),
                derivation_source: "test".to_string(),
            },
        ],
        select_rationale: None,
    };
    let candidates = vec![
        OffensiveCandidate {
            issue_ref: 10,
            dep_ready: true,
            blast_radius: 0,
            unblock_count: 0,
        },
        OffensiveCandidate {
            issue_ref: 20,
            dep_ready: true,
            blast_radius: 0,
            unblock_count: 0,
        },
    ];
    let (chosen, _) = assemble_from_snapshot(&intent, candidates, vec![], vec![]);
    let (candidate, _) = chosen.expect("must select one");
    assert_eq!(
        candidate.issue_ref, 20,
        "priority=1 (issue 20) must beat priority=2 (issue 10)"
    );
}

#[test]
fn assemble_in_flight_ids_carried_to_state() {
    let intent = make_intent_with_objective(42, 1);
    let in_flight = vec![BriefId("brf_test_001".to_string())];
    let (_, state) = assemble_from_snapshot(&intent, vec![], in_flight.clone(), vec![]);
    assert_eq!(
        state.in_flight, in_flight,
        "in-flight brief IDs must be passed through to MissionState"
    );
}

#[test]
fn assemble_active_issue_marks_objective_active() {
    let intent = make_intent_with_objective(42, 1);
    let candidates = vec![OffensiveCandidate {
        issue_ref: 42,
        dep_ready: true,
        blast_radius: 0,
        unblock_count: 0,
    }];
    let (_, state) = assemble_from_snapshot(&intent, candidates, vec![], vec![42]);
    let obj_state = state
        .objective_states
        .get(&42)
        .expect("objective 42 must be in state map");
    assert_eq!(
        *obj_state,
        ObjectiveState::Active,
        "objective whose issue is in active_issue_numbers must be Active"
    );
}
