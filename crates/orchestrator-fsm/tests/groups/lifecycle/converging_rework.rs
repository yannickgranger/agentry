//! Regression tests for INV-ConvergingRoundNoBump.
//!
//! A rework round is "converging" when none of its Blocker findings repeats a
//! Blocker from the immediately-prior round (same file + same rule/message key).
//! A converging round MUST NOT consume the topology retry budget (`max`); it
//! counts only against the absolute `MAXIMUM_ATTEMPT_CAP` backstop.
//!
//! Three invariants under test:
//! 1. 475-reproducer: round-1 blockers all cleared, round-2 has a new blocker,
//!    max_retries=2 → brief continues rather than failing.
//! 2. nil-rework guard: a round that repeats a prior Blocker is non-converging
//!    and exhausts the topology budget normally.
//! 3. backstop: converging rounds beyond MAXIMUM_ATTEMPT_CAP terminate.
//!
//! (per specs/concepts/brief_retry_budget.md ## INV-ConvergingRoundNoBump)

use orchestrator_fsm::handle;
use orchestrator_types::lifecycle::{
    BriefEvent, BriefState, GatePolicy, NodeConfig, Reason, RetryBudget, WalkConfig,
    DEFAULT_ATTEMPT_CAP, MAXIMUM_ATTEMPT_CAP,
};
use orchestrator_types::run_data::RunData;
use orchestrator_types::team::{NodeClass, NodeId};
use orchestrator_types::{EventVerdict, FindingOrigin, ReviewFinding, Severity};
use std::collections::{BTreeMap, HashMap};

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

fn single_node_config() -> (WalkConfig, NodeId) {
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
            max_attempts: DEFAULT_ATTEMPT_CAP,
        },
        entry,
    )
}

/// A Blocker finding with a unique (file, message) identity.
fn blocker(file: &str, msg: &str) -> ReviewFinding {
    ReviewFinding {
        file: Some(file.to_owned()),
        line: None,
        severity: Severity::Blocker,
        origin: FindingOrigin::Model {
            reviewer_agent_id: "reviewer-claude-agentry".to_owned(),
        },
        category: "correctness".to_owned(),
        message: msg.to_owned(),
        suggested_fix: None,
        prohibitions: vec![],
        requirements: vec![],
    }
}

/// A named-rule Mechanical Blocker — key is (file, rule), not message.
fn mechanical_blocker(file: &str, rule: &str) -> ReviewFinding {
    ReviewFinding {
        file: Some(file.to_owned()),
        line: None,
        severity: Severity::Blocker,
        origin: FindingOrigin::Mechanical {
            tool: "clippy".to_owned(),
            rule: Some(rule.to_owned()),
        },
        category: "lint".to_owned(),
        message: "clippy violation".to_owned(),
        suggested_fix: None,
        prohibitions: vec![],
        requirements: vec![],
    }
}

// ---------------------------------------------------------------------------
// Test 1 — 475 reproducer: converging round continues past max_retries
// ---------------------------------------------------------------------------

/// Round 1 finds blocker_A; round 2 finds blocker_B (new surface — converging).
/// With max_retries=2, round 1 bumps attempt to 2 (exhausting the budget under
/// the old rule). INV-ConvergingRoundNoBump: round 2 is converging, so it only
/// counts against MAXIMUM_ATTEMPT_CAP — the brief continues, not Failed.
///
/// (per brief_retry_budget.md ## INV-ConvergingRoundNoBump)
#[test]
fn converging_round_continues_past_topology_max() {
    let (cfg, entry) = single_node_config();
    let blocker_a = blocker("src/foo.rs", "null deref on foo");
    let blocker_b = blocker("src/bar.rs", "null deref on bar");

    // Start: Walking at entry, attempt=1, max=2 (topology max_retries=2).
    let s0 = BriefState::Walking {
        node_id: entry.clone(),
        evidence: BTreeMap::new(),
        run_data: RunData::None,
        retry: RetryBudget { attempt: 1, max: 2 },
        prior_round_findings: vec![],
        waived_findings: vec![],
    };

    // Round 1: RoleDone{ReworkNeeded, findings=[blocker_A]}.
    // prior is empty → not converging → increment_or_fail → attempt=2, max=2.
    let s1 = handle(
        &s0,
        &BriefEvent::RoleDone {
            node_id: entry.clone(),
            verdict: EventVerdict::ReworkNeeded,
            findings: vec![blocker_a.clone()],
            run_data: None,
        },
        &cfg,
        &entry,
    )
    .expect("round-1 rework must succeed");

    match &s1 {
        BriefState::Walking {
            retry,
            prior_round_findings,
            ..
        } => {
            assert_eq!(retry.attempt, 2, "round-1 bumps attempt to 2");
            assert_eq!(retry.max, 2, "max unchanged");
            assert_eq!(
                prior_round_findings.len(),
                1,
                "round-1 blocker carried forward"
            );
        }
        other => panic!("expected Walking after round-1 rework, got {other:?}"),
    }

    // Round 2: RoleDone{ReworkNeeded, findings=[blocker_B]} — blocker_A is fixed.
    // prior=[blocker_A], new=[blocker_B]: B not in A → converging.
    // Converging: attempt becomes 3, checked against MAXIMUM_ATTEMPT_CAP (10), not max (2).
    // 3 ≤ 10 → Walking, not Failed. This is the 475-reproducer fix.
    let s2 = handle(
        &s1,
        &BriefEvent::RoleDone {
            node_id: entry.clone(),
            verdict: EventVerdict::ReworkNeeded,
            findings: vec![blocker_b.clone()],
            run_data: None,
        },
        &cfg,
        &entry,
    )
    .expect("round-2 converging rework must succeed");

    match &s2 {
        BriefState::Walking {
            retry,
            prior_round_findings,
            ..
        } => {
            assert_eq!(retry.attempt, 3, "converging round increments attempt to 3");
            assert_eq!(retry.max, 2, "topology max unchanged at 2");
            assert_eq!(
                prior_round_findings.len(),
                1,
                "round-2 blocker_B carried as prior for next round"
            );
        }
        BriefState::Failed {
            reason: Reason::RetryExhausted,
        } => {
            panic!("converging round must NOT exhaust topology budget — 475 regression");
        }
        other => panic!("expected Walking after converging round-2, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// Test 2 — nil-rework guard: repeating blocker exhausts topology budget
// ---------------------------------------------------------------------------

/// When a rework round repeats the same Blocker (by file + rule/message),
/// the round is NOT converging and `increment_or_fail` exhausts the topology
/// budget normally.
///
/// (per brief_retry_budget.md ## INV-ConvergingRoundNoBump — conservative default)
#[test]
fn repeating_blocker_exhausts_topology_budget_normally() {
    let (cfg, entry) = single_node_config();
    let blocker_a = mechanical_blocker("src/lib.rs", "clippy::unwrap_used");

    // State: already at attempt=2, max=2. prior=[blocker_A].
    let s = BriefState::Walking {
        node_id: entry.clone(),
        evidence: BTreeMap::new(),
        run_data: RunData::None,
        retry: RetryBudget { attempt: 2, max: 2 },
        prior_round_findings: vec![blocker_a.clone()],
        waived_findings: vec![],
    };

    // Same blocker repeats: prior=[blocker_A], new=[blocker_A] → NOT converging.
    // increment_or_fail: attempt=2, max=2, next=3 > max=2 → Failed{RetryExhausted}.
    let result = handle(
        &s,
        &BriefEvent::RoleDone {
            node_id: entry.clone(),
            verdict: EventVerdict::ReworkNeeded,
            findings: vec![blocker_a.clone()],
            run_data: None,
        },
        &cfg,
        &entry,
    )
    .expect("handle must return Ok (not InvalidTransition)");

    assert_eq!(
        result,
        BriefState::Failed {
            reason: Reason::RetryExhausted
        },
        "repeating Blocker must exhaust retry budget (non-converging)"
    );
}

// ---------------------------------------------------------------------------
// Test 3 — backstop: converging round at MAXIMUM_ATTEMPT_CAP terminates
// ---------------------------------------------------------------------------

/// Even a converging round cannot proceed past MAXIMUM_ATTEMPT_CAP.
/// At attempt=MAXIMUM_ATTEMPT_CAP and a new-surface Blocker,
/// `next_attempt = MAXIMUM_ATTEMPT_CAP + 1 > MAXIMUM_ATTEMPT_CAP`
/// → `Failed{RetryExhausted}` regardless of topology max.
///
/// (per brief_retry_budget.md ## INV-ConvergingRoundNoBump — MAXIMUM_ATTEMPT_CAP backstop)
#[test]
fn converging_round_at_absolute_cap_terminates() {
    let (cfg, entry) = single_node_config();
    let blocker_a = blocker("src/alpha.rs", "type mismatch");
    let blocker_b = blocker("src/beta.rs", "ownership violation");

    // At the absolute cap. max is also MAXIMUM_ATTEMPT_CAP (it matches here —
    // the key is that attempt == MAXIMUM_ATTEMPT_CAP and next_attempt exceeds it).
    let s = BriefState::Walking {
        node_id: entry.clone(),
        evidence: BTreeMap::new(),
        run_data: RunData::None,
        retry: RetryBudget {
            attempt: MAXIMUM_ATTEMPT_CAP,
            max: MAXIMUM_ATTEMPT_CAP,
        },
        prior_round_findings: vec![blocker_a],
        waived_findings: vec![],
    };

    // New blocker (converging), but attempt+1 > MAXIMUM_ATTEMPT_CAP → terminate.
    let result = handle(
        &s,
        &BriefEvent::RoleDone {
            node_id: entry.clone(),
            verdict: EventVerdict::ReworkNeeded,
            findings: vec![blocker_b],
            run_data: None,
        },
        &cfg,
        &entry,
    )
    .expect("handle must return Ok (not InvalidTransition)");

    assert_eq!(
        result,
        BriefState::Failed {
            reason: Reason::RetryExhausted
        },
        "converging round at MAXIMUM_ATTEMPT_CAP must terminate with RetryExhausted"
    );
}
