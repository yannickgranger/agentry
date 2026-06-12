//! Property tests over the pure FSM transition function `orchestrator_fsm::handle`.
//!
//! Four invariants:
//! 1. Totality — every (state, event) pair returns Ok or Err, never panics.
//! 2. Terminal absorbing — Shipped rejects all events; Failed accepts only RetryRequested.
//! 3. Retry attempt is monotonic non-decreasing across rework-class transitions.
//! 4. Retry breach short-circuits to Failed{RetryExhausted}.
//!
//! No async, no I/O, no infrastructure. std-only.

use orchestrator_fsm::handle;
use orchestrator_types::lifecycle::{
    BriefEvent, BriefState, CiState, GatePolicy, NodeConfig, Reason, RetryBudget, WalkConfig,
    DEFAULT_ATTEMPT_CAP,
};
use orchestrator_types::run_data::RunData;
use orchestrator_types::team::{NodeClass, NodeId};
use orchestrator_types::{now, EventVerdict};
use std::collections::{BTreeMap, HashMap};

// ---------------------------------------------------------------------------
// Fixture — minimal single-coder-node topology (entry is also the sink)
// ---------------------------------------------------------------------------

fn single_node_config() -> (WalkConfig, NodeId) {
    let entry = NodeId("coder-test".to_owned());
    let mut adjacency: HashMap<NodeId, Vec<NodeId>> = HashMap::new();
    adjacency.insert(entry.clone(), vec![]);
    let mut node_configs: HashMap<NodeId, NodeConfig> = HashMap::new();
    node_configs.insert(
        entry.clone(),
        NodeConfig {
            class: NodeClass("container_bound".to_owned()),
            expected_inbound: vec![],
            policy: GatePolicy::AllMustPass,
        },
    );
    (
        WalkConfig {
            adjacency,
            node_configs,
            max_attempts: DEFAULT_ATTEMPT_CAP,
        },
        entry,
    )
}

fn representative_states(entry: &NodeId) -> Vec<BriefState> {
    let retry = RetryBudget {
        attempt: 1,
        max: DEFAULT_ATTEMPT_CAP,
    };
    vec![
        BriefState::Submitted,
        BriefState::Walking {
            node_id: entry.clone(),
            evidence: BTreeMap::new(),
            run_data: RunData::None,
            retry,
            prior_round_findings: vec![],
            waived_findings: vec![],
        },
        BriefState::Walking {
            node_id: entry.clone(),
            evidence: BTreeMap::new(),
            run_data: RunData::Coder {
                agent_id: "a".to_owned(),
            },
            retry,
            prior_round_findings: vec![],
            waived_findings: vec![],
        },
        BriefState::Walking {
            node_id: entry.clone(),
            evidence: BTreeMap::new(),
            run_data: RunData::PrTracking {
                pr_number: 1,
                head_sha: "h".to_owned(),
            },
            retry,
            prior_round_findings: vec![],
            waived_findings: vec![],
        },
        BriefState::Walking {
            node_id: entry.clone(),
            evidence: BTreeMap::new(),
            run_data: RunData::OperatorDecision {
                disagreements: vec![],
            },
            retry,
            prior_round_findings: vec![],
            waived_findings: vec![],
        },
        BriefState::Shipped,
        BriefState::Failed {
            reason: Reason::BudgetExhausted,
        },
    ]
}

fn representative_events(entry: &NodeId) -> Vec<BriefEvent> {
    let ts = now();
    vec![
        BriefEvent::CoderStarted {
            agent_id: "a".to_owned(),
            role_name: entry.0.clone(),
            started_at: ts,
        },
        BriefEvent::RoleStarted {
            agent_id: "a".to_owned(),
            role_name: entry.0.clone(),
            started_at: ts,
        },
        BriefEvent::CoderDoneNoOp {
            reason: "no diff".to_owned(),
        },
        BriefEvent::CoderDisagreed {
            disagreements: vec![],
        },
        BriefEvent::CiResult {
            state: CiState::Pending,
            head_sha: "h".to_owned(),
        },
        BriefEvent::CiResult {
            state: CiState::Success,
            head_sha: "h".to_owned(),
        },
        BriefEvent::CiResult {
            state: CiState::Failed,
            head_sha: "h".to_owned(),
        },
        BriefEvent::RebaseStarted,
        BriefEvent::Rebased {
            new_head_sha: "n".to_owned(),
        },
        BriefEvent::RetryRequested {
            actor: "a".to_owned(),
            reason: "r".to_owned(),
        },
        BriefEvent::AbortRequested {
            actor: "a".to_owned(),
            message: "m".to_owned(),
        },
        BriefEvent::CaptainAccepted,
        BriefEvent::CaptainRejected {
            reason: "r".to_owned(),
        },
        BriefEvent::BudgetExhausted,
        BriefEvent::PreflightSmellDetected {
            smell_id: "s".to_owned(),
            criterion: "c".to_owned(),
            baseline: "b".to_owned(),
        },
        BriefEvent::RoleDone {
            node_id: entry.clone(),
            verdict: EventVerdict::Shipped,
            findings: vec![],
            run_data: None,
        },
        BriefEvent::RoleDone {
            node_id: entry.clone(),
            verdict: EventVerdict::ReworkNeeded,
            findings: vec![],
            run_data: None,
        },
        BriefEvent::RoleDone {
            node_id: entry.clone(),
            verdict: EventVerdict::Failed,
            findings: vec![],
            run_data: None,
        },
        BriefEvent::RoleDone {
            node_id: entry.clone(),
            verdict: EventVerdict::Escalated,
            findings: vec![],
            run_data: None,
        },
        BriefEvent::RoleDone {
            node_id: entry.clone(),
            verdict: EventVerdict::Rejected,
            findings: vec![],
            run_data: None,
        },
    ]
}

// ---------------------------------------------------------------------------
// Property 1 — totality
// ---------------------------------------------------------------------------

/// Every (state, event) pair has a defined result. A panic aborts the test;
/// not panicking means Ok or Err — that IS the totality assertion.
/// (per brief_lifecycle.md ## BriefState #### Operational invariants —
/// INV-brief_lifecycle-no-silent-fsm-drops)
#[test]
fn handle_is_total_never_panics() {
    let (cfg, entry) = single_node_config();
    let states = representative_states(&entry);
    let events = representative_events(&entry);
    for state in &states {
        for event in &events {
            let _ = handle(state, event, &cfg, &entry);
        }
    }
}

// ---------------------------------------------------------------------------
// Property 2 — terminal states are absorbing
// ---------------------------------------------------------------------------

/// Shipped rejects every event (fully absorbing, no outbound edge, no payload).
/// Failed rejects every event except RetryRequested, which resets to Submitted.
/// (per brief_lifecycle.md ## BriefState and ## BriefEvent)
#[test]
fn terminals_are_absorbing() {
    let (cfg, entry) = single_node_config();
    let events = representative_events(&entry);

    let shipped = BriefState::Shipped;
    for event in &events {
        assert!(
            handle(&shipped, event, &cfg, &entry).is_err(),
            "Shipped must reject every event, but accepted {event:?}"
        );
    }

    let failed = BriefState::Failed {
        reason: Reason::BudgetExhausted,
    };
    let retry_event = BriefEvent::RetryRequested {
        actor: "operator".to_owned(),
        reason: "manual retry".to_owned(),
    };
    assert_eq!(
        handle(&failed, &retry_event, &cfg, &entry).expect("Failed + RetryRequested must succeed"),
        BriefState::Submitted,
        "Failed + RetryRequested must produce Submitted"
    );
    for event in &events {
        if matches!(event, BriefEvent::RetryRequested { .. }) {
            continue;
        }
        assert!(
            handle(&failed, event, &cfg, &entry).is_err(),
            "Failed must reject {event:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Property 3 — retry attempt is monotonic non-decreasing
// ---------------------------------------------------------------------------

/// Rework-class transitions never decrease attempt and never produce attempt > max.
/// (per brief_retry_budget.md ## RetryBudget)
#[test]
fn retry_attempt_is_monotonic_nondecreasing() {
    let (cfg, entry) = single_node_config();
    let max = DEFAULT_ATTEMPT_CAP;
    for attempt in 1..max {
        let none_state = BriefState::Walking {
            node_id: entry.clone(),
            evidence: BTreeMap::new(),
            run_data: RunData::None,
            retry: RetryBudget { attempt, max },
            prior_round_findings: vec![],
            waived_findings: vec![],
        };
        let pr_state = BriefState::Walking {
            node_id: entry.clone(),
            evidence: BTreeMap::new(),
            run_data: RunData::PrTracking {
                pr_number: 1,
                head_sha: "h".to_owned(),
            },
            retry: RetryBudget { attempt, max },
            prior_round_findings: vec![],
            waived_findings: vec![],
        };
        let rework_pairs: Vec<(&BriefState, BriefEvent)> = vec![
            (
                &none_state,
                BriefEvent::RoleDone {
                    node_id: entry.clone(),
                    verdict: EventVerdict::ReworkNeeded,
                    findings: vec![],
                    run_data: None,
                },
            ),
            (
                &none_state,
                BriefEvent::RoleDone {
                    node_id: entry.clone(),
                    verdict: EventVerdict::Failed,
                    findings: vec![],
                    run_data: None,
                },
            ),
            (
                &pr_state,
                BriefEvent::CiResult {
                    state: CiState::Failed,
                    head_sha: "h".to_owned(),
                },
            ),
            (
                // CiResult arm accepts any run_data; this asserts the None-run_data retry path.
                &none_state,
                BriefEvent::CiResult {
                    state: CiState::Failed,
                    head_sha: "h".to_owned(),
                },
            ),
        ];
        for (state, event) in &rework_pairs {
            let next = handle(state, event, &cfg, &entry)
                .expect("rework transition must succeed when attempt < max");
            match next {
                BriefState::Walking { retry: r, .. } => {
                    assert!(
                        r.attempt >= attempt,
                        "attempt must be non-decreasing: was {attempt}, became {}",
                        r.attempt
                    );
                    assert!(
                        r.attempt <= max,
                        "attempt must not exceed max: attempt={}, max={max}",
                        r.attempt
                    );
                }
                other => {
                    panic!("expected Walking when attempt({attempt}) < max({max}), got {other:?}")
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Property 4 — retry breach short-circuits to Failed{RetryExhausted}
// ---------------------------------------------------------------------------

/// When attempt equals max, rework-class transitions produce Failed{RetryExhausted},
/// never a Walking state with attempt > max.
/// (per brief_retry_budget.md ## RetryBudget — retry fails when attempt + 1 > max)
#[test]
fn retry_budget_breach_short_circuits_to_failed_retry_exhausted() {
    let (cfg, entry) = single_node_config();
    let max = DEFAULT_ATTEMPT_CAP;
    let none_state = BriefState::Walking {
        node_id: entry.clone(),
        evidence: BTreeMap::new(),
        run_data: RunData::None,
        retry: RetryBudget { attempt: max, max },
        prior_round_findings: vec![],
        waived_findings: vec![],
    };
    let pr_state = BriefState::Walking {
        node_id: entry.clone(),
        evidence: BTreeMap::new(),
        run_data: RunData::PrTracking {
            pr_number: 1,
            head_sha: "h".to_owned(),
        },
        retry: RetryBudget { attempt: max, max },
        prior_round_findings: vec![],
        waived_findings: vec![],
    };
    let rework_pairs: Vec<(&BriefState, BriefEvent)> = vec![
        (
            &none_state,
            BriefEvent::RoleDone {
                node_id: entry.clone(),
                verdict: EventVerdict::ReworkNeeded,
                findings: vec![],
                run_data: None,
            },
        ),
        (
            &none_state,
            BriefEvent::RoleDone {
                node_id: entry.clone(),
                verdict: EventVerdict::Failed,
                findings: vec![],
                run_data: None,
            },
        ),
        (
            &pr_state,
            BriefEvent::CiResult {
                state: CiState::Failed,
                head_sha: "h".to_owned(),
            },
        ),
        (
            // CiResult arm accepts any run_data; this asserts the None-run_data retry path.
            &none_state,
            BriefEvent::CiResult {
                state: CiState::Failed,
                head_sha: "h".to_owned(),
            },
        ),
    ];
    for (state, event) in &rework_pairs {
        let next = handle(state, event, &cfg, &entry)
            .expect("budget-breach transition must return Ok (not InvalidTransition)");
        assert_eq!(
            next,
            BriefState::Failed {
                reason: Reason::RetryExhausted
            },
            "attempt=max rework must produce Failed{{RetryExhausted}}: event={event:?}"
        );
    }
}
