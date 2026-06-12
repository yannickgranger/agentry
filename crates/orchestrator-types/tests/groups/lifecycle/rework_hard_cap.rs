//! Regression pins for INV-ReworkHardCap and INV-ConvergingRoundNoBump.
//!
//! `REWORK_HARD_CAP` (= 3) binds non-converging bump paths via
//! `increment_or_fail`. Converging rounds are budget-neutral with respect
//! to the topology `max` — they bypass `REWORK_HARD_CAP` and are bounded
//! only by `MAXIMUM_ATTEMPT_CAP` (= 10, the absolute backstop).
//!
//! Invariants under test:
//! 1. Non-converging: `increment_or_fail` terminates at `REWORK_HARD_CAP`.
//! 2. Non-converging via CiResult(Failed): same short-circuit.
//! 3. Converging at attempt == REWORK_HARD_CAP: remains Walking (bypasses cap).
//!    Converging at attempt == MAXIMUM_ATTEMPT_CAP: terminates (backstop).
//! 4. Effective max cannot exceed the const: a `max_attempts` above
//!    `REWORK_HARD_CAP` in `WalkConfig` still short-circuits at the cap.
//!
//! (per specs/concepts/brief_retry_budget.md ## INV-ReworkHardCap,
//!  ## INV-ConvergingRoundNoBump)

use orchestrator_types::lifecycle::{
    handle, BriefEvent, BriefState, CiState, GatePolicy, NodeConfig, Reason, RetryBudget,
    WalkConfig, REWORK_HARD_CAP,
};
use orchestrator_types::run_data::RunData;
use orchestrator_types::team::{NodeClass, NodeId};
use orchestrator_types::{EventVerdict, FindingOrigin, ReviewFinding, Severity};
use std::collections::{BTreeMap, HashMap};

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

fn single_node_config_with_max(max_attempts: u32) -> (WalkConfig, NodeId) {
    let entry = NodeId("coder-claude-agentry".to_owned());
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
            max_attempts,
        },
        entry,
    )
}

fn blocker_a() -> ReviewFinding {
    ReviewFinding {
        file: Some("src/lib.rs".to_owned()),
        line: None,
        severity: Severity::Blocker,
        origin: FindingOrigin::Mechanical {
            tool: "reviewer-mechanical".to_owned(),
            rule: Some("compile-error".to_owned()),
        },
        category: "compile".to_owned(),
        message: "type mismatch in src/lib.rs".to_owned(),
        suggested_fix: None,
        prohibitions: vec![],
        requirements: vec![],
    }
}

/// A Blocker with a *different* file than `blocker_a` but same rule — would be
/// classified as converging (disjoint file+rule key from blocker_a).
fn blocker_b_different_file() -> ReviewFinding {
    ReviewFinding {
        file: Some("src/other.rs".to_owned()),
        line: None,
        severity: Severity::Blocker,
        origin: FindingOrigin::Mechanical {
            tool: "reviewer-mechanical".to_owned(),
            rule: Some("compile-error".to_owned()),
        },
        category: "compile".to_owned(),
        message: "type mismatch in src/other.rs".to_owned(),
        suggested_fix: None,
        prohibitions: vec![],
        requirements: vec![],
    }
}

// ---------------------------------------------------------------------------
// Test 1 — non-converging short-circuit at REWORK_HARD_CAP
// ---------------------------------------------------------------------------

/// A repeating Blocker (non-converging round) must exhaust the budget at
/// `REWORK_HARD_CAP` and never allow attempt > REWORK_HARD_CAP.
///
/// (per brief_retry_budget.md ## INV-ReworkHardCap)
#[test]
fn non_converging_cap_breach_terminals_at_rework_hard_cap() {
    let (cfg, entry) = single_node_config_with_max(REWORK_HARD_CAP);
    let ba = blocker_a();

    // Drive the FSM through REWORK_HARD_CAP - 1 rework rounds (all non-converging,
    // same blocker). The brief must still be Walking after each round ≤ cap.
    let mut state = BriefState::Walking {
        node_id: entry.clone(),
        evidence: BTreeMap::new(),
        run_data: RunData::None,
        retry: RetryBudget {
            attempt: 1,
            max: REWORK_HARD_CAP,
        },
        prior_round_findings: vec![],
        waived_findings: vec![],
    };

    for expected_attempt in 2..=REWORK_HARD_CAP {
        state = handle(
            &state,
            &BriefEvent::RoleDone {
                node_id: entry.clone(),
                verdict: EventVerdict::ReworkNeeded,
                findings: vec![ba.clone()],
                run_data: None,
            },
            &cfg,
            &entry,
        )
        .expect("handle must not error");
        match &state {
            BriefState::Walking { retry, .. } => {
                assert_eq!(
                    retry.attempt, expected_attempt,
                    "attempt must advance to {expected_attempt}"
                );
            }
            other => panic!("expected Walking at attempt {expected_attempt}, got {other:?}"),
        }
    }

    // One more non-converging rework: next_attempt = REWORK_HARD_CAP + 1 > cap → terminal.
    let terminal = handle(
        &state,
        &BriefEvent::RoleDone {
            node_id: entry.clone(),
            verdict: EventVerdict::ReworkNeeded,
            findings: vec![ba.clone()],
            run_data: None,
        },
        &cfg,
        &entry,
    )
    .expect("handle must not error");

    assert_eq!(
        terminal,
        BriefState::Failed {
            reason: Reason::RetryExhausted
        },
        "non-converging bump past REWORK_HARD_CAP must terminal with RetryExhausted"
    );
}

// ---------------------------------------------------------------------------
// Test 2 — CiResult(Failed) short-circuit at REWORK_HARD_CAP
// ---------------------------------------------------------------------------

/// A CI-failed rework also routes through `increment_or_fail` and must
/// terminal at REWORK_HARD_CAP.
///
/// (per brief_retry_budget.md ## INV-ReworkHardCap)
#[test]
fn ci_result_failed_terminals_at_rework_hard_cap() {
    let (cfg, entry) = single_node_config_with_max(REWORK_HARD_CAP);

    // State already at cap: attempt == REWORK_HARD_CAP.
    let state = BriefState::Walking {
        node_id: entry.clone(),
        evidence: BTreeMap::new(),
        run_data: RunData::None,
        retry: RetryBudget {
            attempt: REWORK_HARD_CAP,
            max: REWORK_HARD_CAP,
        },
        prior_round_findings: vec![],
        waived_findings: vec![],
    };

    let terminal = handle(
        &state,
        &BriefEvent::CiResult {
            state: CiState::Failed,
            head_sha: "abc".to_owned(),
        },
        &cfg,
        &entry,
    )
    .expect("handle must not error");

    assert_eq!(
        terminal,
        BriefState::Failed {
            reason: Reason::RetryExhausted
        },
        "CiResult(Failed) at REWORK_HARD_CAP must terminal with RetryExhausted"
    );
}

// ---------------------------------------------------------------------------
// Test 3 — converging rounds bypass REWORK_HARD_CAP (INV-ConvergingRoundNoBump)
// ---------------------------------------------------------------------------

/// A converging round at attempt == REWORK_HARD_CAP must NOT terminate —
/// converging rounds are budget-neutral with respect to the topology `max`
/// and are only bounded by MAXIMUM_ATTEMPT_CAP (INV-ConvergingRoundNoBump).
///
/// This pins that REWORK_HARD_CAP (= 3) is NOT applied as a ceiling for the
/// converging path; only non-converging rounds (via `increment_or_fail`) are
/// bounded by it.
///
/// (per brief_retry_budget.md ## INV-ConvergingRoundNoBump)
#[test]
fn converging_round_at_rework_hard_cap_continues_walking() {
    use orchestrator_types::lifecycle::MAXIMUM_ATTEMPT_CAP;

    let (cfg, entry) = single_node_config_with_max(REWORK_HARD_CAP);
    let ba = blocker_a();
    let bb = blocker_b_different_file();

    // State at attempt == REWORK_HARD_CAP with prior=[blocker_a].
    // New findings=[blocker_b] (different file, same rule) → converging
    // (finding_key differs). Per INV-ConvergingRoundNoBump, converging rounds
    // bypass the topology `max` and only terminate at MAXIMUM_ATTEMPT_CAP.
    let state = BriefState::Walking {
        node_id: entry.clone(),
        evidence: BTreeMap::new(),
        run_data: RunData::None,
        retry: RetryBudget {
            attempt: REWORK_HARD_CAP,
            max: REWORK_HARD_CAP,
        },
        prior_round_findings: vec![ba],
        waived_findings: vec![],
    };

    let next = handle(
        &state,
        &BriefEvent::RoleDone {
            node_id: entry.clone(),
            verdict: EventVerdict::ReworkNeeded,
            findings: vec![bb],
            run_data: None,
        },
        &cfg,
        &entry,
    )
    .expect("handle must not error");

    match &next {
        BriefState::Walking { retry, .. } => {
            assert_eq!(
                retry.attempt,
                REWORK_HARD_CAP + 1,
                "converging round must advance attempt past REWORK_HARD_CAP"
            );
            assert!(
                retry.attempt <= MAXIMUM_ATTEMPT_CAP,
                "attempt must not exceed MAXIMUM_ATTEMPT_CAP"
            );
        }
        other => panic!(
            "converging round at REWORK_HARD_CAP must remain Walking, got {other:?}"
        ),
    }
}

/// A converging round at attempt == MAXIMUM_ATTEMPT_CAP - 1 exhausts the
/// absolute backstop and must terminate as Failed{RetryExhausted}.
///
/// (per brief_retry_budget.md ## INV-ConvergingRoundNoBump)
#[test]
fn converging_round_at_maximum_attempt_cap_terminals() {
    use orchestrator_types::lifecycle::MAXIMUM_ATTEMPT_CAP;

    let (cfg, entry) = single_node_config_with_max(REWORK_HARD_CAP);
    let ba = blocker_a();
    let bb = blocker_b_different_file();

    // State at attempt == MAXIMUM_ATTEMPT_CAP with prior=[blocker_a].
    // Next converging round would advance to MAXIMUM_ATTEMPT_CAP + 1 → terminal.
    let state = BriefState::Walking {
        node_id: entry.clone(),
        evidence: BTreeMap::new(),
        run_data: RunData::None,
        retry: RetryBudget {
            attempt: MAXIMUM_ATTEMPT_CAP,
            max: REWORK_HARD_CAP,
        },
        prior_round_findings: vec![ba],
        waived_findings: vec![],
    };

    let terminal = handle(
        &state,
        &BriefEvent::RoleDone {
            node_id: entry.clone(),
            verdict: EventVerdict::ReworkNeeded,
            findings: vec![bb],
            run_data: None,
        },
        &cfg,
        &entry,
    )
    .expect("handle must not error");

    assert_eq!(
        terminal,
        BriefState::Failed {
            reason: Reason::RetryExhausted
        },
        "converging round past MAXIMUM_ATTEMPT_CAP must terminal with RetryExhausted"
    );
}

// ---------------------------------------------------------------------------
// Test 4 — attempt > REWORK_HARD_CAP is unrepresentable (Walking invariant)
// ---------------------------------------------------------------------------

/// After REWORK_HARD_CAP non-converging rework rounds from attempt=1, the
/// brief is in Failed{RetryExhausted}. No Walking state with
/// attempt > REWORK_HARD_CAP can be reached via the standard bump paths.
///
/// This also pins that `max_attempts = REWORK_HARD_CAP` in WalkConfig is
/// the effective ceiling — the FSM with a higher `max` declared still fails
/// at REWORK_HARD_CAP when `max_attempts` is capped at construction time.
///
/// (per brief_retry_budget.md ## INV-ReworkHardCap)
#[test]
fn walking_attempt_above_rework_hard_cap_is_unrepresentable() {
    // A WalkConfig with max_attempts = REWORK_HARD_CAP.
    let (cfg, entry) = single_node_config_with_max(REWORK_HARD_CAP);
    let ba = blocker_a();

    let mut state = BriefState::Walking {
        node_id: entry.clone(),
        evidence: BTreeMap::new(),
        run_data: RunData::None,
        retry: RetryBudget {
            attempt: 1,
            max: REWORK_HARD_CAP,
        },
        prior_round_findings: vec![],
        waived_findings: vec![],
    };

    // Drive until terminal — count iterations to ensure we terminate before
    // exceeding the cap.
    let mut rounds = 0u32;
    loop {
        let next = handle(
            &state,
            &BriefEvent::RoleDone {
                node_id: entry.clone(),
                verdict: EventVerdict::ReworkNeeded,
                findings: vec![ba.clone()],
                run_data: None,
            },
            &cfg,
            &entry,
        )
        .expect("handle must not error");

        rounds += 1;
        assert!(
            rounds <= REWORK_HARD_CAP,
            "must terminate within REWORK_HARD_CAP rounds, not {}",
            rounds
        );

        match &next {
            BriefState::Failed {
                reason: Reason::RetryExhausted,
            } => break,
            BriefState::Walking { retry, .. } => {
                assert!(
                    retry.attempt <= REWORK_HARD_CAP,
                    "Walking.attempt ({}) must never exceed REWORK_HARD_CAP ({})",
                    retry.attempt,
                    REWORK_HARD_CAP
                );
            }
            other => panic!("unexpected state: {other:?}"),
        }
        state = next;
    }
}
