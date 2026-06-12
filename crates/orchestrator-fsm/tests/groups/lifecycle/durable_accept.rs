//! Regression tests for INV-DurableAccept (#1857).
//!
//! A `CaptainAccepted` decision is durable for the life of the brief. At the
//! accept transition the FSM captures the park-round Blocker identities from
//! `prior_round_findings` as the brief's waived findings. On every later
//! `RoleDone(ReworkNeeded/Failed)`, findings matching a waived identity are
//! discarded before the rewind classification; when no Blockers survive the
//! filter, the verdict is treated as `Shipped` and the walker advances.
//!
//! Three invariants under test:
//! 1. brf_work_1787c reproducer: parked at attempt >= max, captain accepts,
//!    downstream reviewer re-emits the SAME park-round blocker identity →
//!    brief advances as Shipped instead of terminating Failed.
//! 2. Non-waived blocker after accept: reviewer finds a NEW blocker (not in
//!    the waived set) → normal rework, not Shipped.
//! 3. Empty-waiver invariant: a brief that was never captain-accepted has an
//!    empty waived set → behaviour is byte-identical to today's classification.
//!
//! (per specs/concepts/brief_retry_budget.md ## INV-DurableAccept)

use orchestrator_fsm::handle;
use orchestrator_types::lifecycle::{
    BriefEvent, BriefState, GatePolicy, NodeConfig, Reason, RetryBudget, WalkConfig,
    DEFAULT_ATTEMPT_CAP,
};
use orchestrator_types::run_data::RunData;
use orchestrator_types::team::{NodeClass, NodeId};
use orchestrator_types::{EventVerdict, FindingOrigin, ReviewFinding, Severity};
use std::collections::{BTreeMap, HashMap};

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

/// Linear two-node topology: coder → reviewer (single edge, no fan-out).
/// The reviewer has no downstream, so `Shipped` from the reviewer is terminal.
fn coder_reviewer_config() -> (WalkConfig, NodeId) {
    let coder = NodeId("coder-claude-agentry".to_owned());
    let reviewer = NodeId("reviewer-claude-agentry".to_owned());

    let mut adjacency: HashMap<NodeId, Vec<NodeId>> = HashMap::new();
    adjacency.insert(coder.clone(), vec![reviewer.clone()]);
    adjacency.insert(reviewer.clone(), vec![]);

    let mut node_configs: HashMap<NodeId, NodeConfig> = HashMap::new();
    node_configs.insert(
        coder.clone(),
        NodeConfig {
            class: NodeClass("container_bound".to_owned()),
            expected_inbound: vec![],
            policy: GatePolicy::AllMustPass,
        },
    );
    node_configs.insert(
        reviewer.clone(),
        NodeConfig {
            class: NodeClass("container_bound".to_owned()),
            expected_inbound: vec![coder.clone()],
            policy: GatePolicy::AllMustPass,
        },
    );

    (
        WalkConfig {
            adjacency,
            node_configs,
            max_attempts: DEFAULT_ATTEMPT_CAP,
        },
        coder,
    )
}

/// Named-rule Mechanical Blocker — the same shape that deterministic fences emit.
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

/// Model (prose) Blocker — identity is (file, message).
fn model_blocker(file: &str, msg: &str) -> ReviewFinding {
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

fn coder_node() -> NodeId {
    NodeId("coder-claude-agentry".to_owned())
}

fn reviewer_node() -> NodeId {
    NodeId("reviewer-claude-agentry".to_owned())
}

// ---------------------------------------------------------------------------
// Test 1 — brf_work_1787c reproducer: accept at max, reviewer re-flags same
//          blocker → Shipped, not Failed{RetryExhausted}
// ---------------------------------------------------------------------------

/// Replay the brf_work_1787c death sequence:
///   1. Brief is at attempt=max (retry exhausted under the old rule).
///   2. The fence-backed Blocker caused the park (prior_round_findings=[fence_blocker]).
///   3. Captain accepts (CaptainAccepted) → waived_findings=[fence_blocker].
///   4. Coder ships the work as-is; walker advances to reviewer node.
///   5. Reviewer re-emits the SAME fence blocker (deterministic fence: unchanged code).
///   6. INV-DurableAccept: fence_blocker is waived → 0 surviving Blockers → Shipped.
///
/// Without the waiver, step 6 would call rewind_to_entry, which finds prior is
/// empty (post-accept round) so is_converging_round=false → increment_or_fail →
/// attempt > max → Failed{RetryExhausted}. That is the brf_work_1787c death.
///
/// (per brief_retry_budget.md ## INV-DurableAccept)
#[test]
fn accept_then_reviewer_re_flags_same_blocker_advances_as_shipped() {
    let (cfg, entry) = coder_reviewer_config();
    let fence_blocker = mechanical_blocker("src/lib.rs", "no_complex_fn");

    // State: coder is parked with the fence blocker in prior_round_findings,
    // at attempt=max (retry budget exhausted from the coder's perspective).
    // waived_findings is empty (CaptainAccepted not yet fired).
    let parked = BriefState::Walking {
        node_id: coder_node(),
        evidence: BTreeMap::new(),
        run_data: RunData::OperatorDecision {
            disagreements: vec![],
        },
        retry: RetryBudget {
            attempt: DEFAULT_ATTEMPT_CAP,
            max: DEFAULT_ATTEMPT_CAP,
        },
        prior_round_findings: vec![fence_blocker.clone()],
        waived_findings: vec![],
    };

    // Captain accepts: FSM should capture prior_round_findings as waived_findings
    // and advance the walker to the reviewer node.
    let after_accept = handle(&parked, &BriefEvent::CaptainAccepted, &cfg, &entry)
        .expect("CaptainAccepted must not be an invalid transition");

    let (reviewer_state, waived) = match &after_accept {
        BriefState::Walking {
            node_id,
            waived_findings,
            ..
        } => {
            assert_eq!(node_id, &reviewer_node(), "walker must advance to reviewer");
            (after_accept.clone(), waived_findings.clone())
        }
        other => panic!("expected Walking at reviewer after CaptainAccepted, got {other:?}"),
    };
    assert_eq!(
        waived.len(),
        1,
        "waived_findings must carry the park-round blocker"
    );
    assert_eq!(
        waived[0].origin, fence_blocker.origin,
        "waived finding identity must match park-round blocker"
    );

    // Reviewer re-emits the SAME fence blocker (deterministic fence; code unchanged).
    // INV-DurableAccept: the blocker is in waived_findings → 0 surviving Blockers
    // → advance as Shipped (the topology sink has no downstream, so Shipped is terminal).
    let terminal = handle(
        &reviewer_state,
        &BriefEvent::RoleDone {
            node_id: reviewer_node(),
            verdict: EventVerdict::ReworkNeeded,
            findings: vec![fence_blocker.clone()],
            run_data: None,
        },
        &cfg,
        &entry,
    )
    .expect("RoleDone must not be an invalid transition");

    assert_eq!(
        terminal,
        BriefState::Shipped,
        "reviewer re-flagging a waived identity must advance as Shipped, not Failed — brf_work_1787c regression"
    );
}

// ---------------------------------------------------------------------------
// Test 2 — non-waived blocker after accept: new blocker triggers rework
// ---------------------------------------------------------------------------

/// After CaptainAccepted, a reviewer finds a NEW Blocker not in the waived set.
/// The brief must rewind normally (not advance as Shipped).
///
/// (per brief_retry_budget.md ## INV-DurableAccept — only waived identities are filtered)
#[test]
fn accept_then_reviewer_finds_new_blocker_triggers_rework() {
    let (cfg, entry) = coder_reviewer_config();
    let park_blocker = mechanical_blocker("src/lib.rs", "no_complex_fn");
    let new_blocker = model_blocker("src/new_module.rs", "null pointer dereference");

    // State: parked at attempt=1, max=3, prior=[park_blocker].
    let parked = BriefState::Walking {
        node_id: coder_node(),
        evidence: BTreeMap::new(),
        run_data: RunData::OperatorDecision {
            disagreements: vec![],
        },
        retry: RetryBudget { attempt: 1, max: 3 },
        prior_round_findings: vec![park_blocker.clone()],
        waived_findings: vec![],
    };

    // Captain accepts: waived_findings = [park_blocker].
    let after_accept = handle(&parked, &BriefEvent::CaptainAccepted, &cfg, &entry)
        .expect("CaptainAccepted transition");

    // Reviewer finds a NEW blocker (not park_blocker).
    let result = handle(
        &after_accept,
        &BriefEvent::RoleDone {
            node_id: reviewer_node(),
            verdict: EventVerdict::ReworkNeeded,
            findings: vec![new_blocker.clone()],
            run_data: None,
        },
        &cfg,
        &entry,
    )
    .expect("RoleDone must not be an invalid transition");

    // The new_blocker is NOT waived → rewind to coder entry, not Shipped.
    match &result {
        BriefState::Walking {
            node_id,
            waived_findings,
            retry,
            ..
        } => {
            assert_eq!(
                node_id, &entry,
                "new non-waived blocker must rewind to entry"
            );
            assert_eq!(
                waived_findings.len(),
                1,
                "waived_findings must persist through rework rewind"
            );
            assert_eq!(
                retry.attempt, 2,
                "non-waived rework increments attempt normally"
            );
        }
        other => {
            panic!("expected Walking at entry (rework) after non-waived blocker, got {other:?}")
        }
    }
}

// ---------------------------------------------------------------------------
// Test 3 — empty-waiver invariant: no-accept brief behaves identically to today
// ---------------------------------------------------------------------------

/// A brief with an empty waived_findings set (no CaptainAccepted ever fired)
/// must produce exactly today's classification and advancement behaviour.
/// Specifically: a reviewer ReworkNeeded at attempt=max → Failed{RetryExhausted}.
///
/// (per brief_retry_budget.md ## INV-DurableAccept — empty waiver must not alter behaviour)
#[test]
fn empty_waiver_preserves_prior_classification() {
    let (cfg, entry) = coder_reviewer_config();
    let blocker = model_blocker("src/lib.rs", "logic error");

    // State: reviewer node, attempt=max (topology budget exhausted), empty waiver.
    let at_reviewer = BriefState::Walking {
        node_id: reviewer_node(),
        evidence: {
            let mut ev = BTreeMap::new();
            ev.insert(coder_node(), EventVerdict::Shipped);
            ev
        },
        run_data: RunData::None,
        retry: RetryBudget {
            attempt: DEFAULT_ATTEMPT_CAP,
            max: DEFAULT_ATTEMPT_CAP,
        },
        prior_round_findings: vec![],
        waived_findings: vec![],
    };

    let result = handle(
        &at_reviewer,
        &BriefEvent::RoleDone {
            node_id: reviewer_node(),
            verdict: EventVerdict::ReworkNeeded,
            findings: vec![blocker.clone()],
            run_data: None,
        },
        &cfg,
        &entry,
    )
    .expect("RoleDone must not be an invalid transition");

    assert_eq!(
        result,
        BriefState::Failed {
            reason: Reason::RetryExhausted
        },
        "empty waiver must not alter behaviour: attempt > max → RetryExhausted"
    );
}

// ---------------------------------------------------------------------------
// Test 4 — waived_findings threads through CaptainRework unchanged
// ---------------------------------------------------------------------------

/// After CaptainAccepted sets the waived set, if a subsequent CaptainRework
/// fires (e.g. the captain decides more work is needed), the waived_findings
/// must persist into the rewound Walking state so they remain effective on
/// the next reviewer round.
///
/// (per brief_retry_budget.md ## INV-DurableAccept — waiver is brief-scoped)
#[test]
fn waived_findings_survive_captain_rework() {
    let (cfg, entry) = coder_reviewer_config();
    let fence_blocker = mechanical_blocker("src/lib.rs", "no_unwrap_used");

    // State after CaptainAccepted: at coder node, waived=[fence_blocker].
    let after_accept = BriefState::Walking {
        node_id: coder_node(),
        evidence: BTreeMap::new(),
        run_data: RunData::OperatorDecision {
            disagreements: vec![],
        },
        retry: RetryBudget { attempt: 2, max: 3 },
        prior_round_findings: vec![],
        waived_findings: vec![fence_blocker.clone()],
    };

    // Captain decides rework (budget-preserving rewind).
    let after_rework = handle(
        &after_accept,
        &BriefEvent::CaptainRework {
            directives: "reconsider approach".to_owned(),
        },
        &cfg,
        &entry,
    )
    .expect("CaptainRework must not be an invalid transition");

    match &after_rework {
        BriefState::Walking {
            node_id,
            waived_findings,
            retry,
            ..
        } => {
            assert_eq!(node_id, &entry, "CaptainRework rewinds to entry");
            assert_eq!(
                retry.attempt, 2,
                "CaptainRework preserves budget (no increment)"
            );
            assert_eq!(
                waived_findings.len(),
                1,
                "waived_findings must survive CaptainRework"
            );
        }
        other => panic!("expected Walking at entry after CaptainRework, got {other:?}"),
    }
}
