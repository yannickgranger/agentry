//! Order-dependence characterization for FSM fan-in behavior.
//!
//! Two properties under test:
//! 1. fan_in_all_shipped_is_order_independent — permuting the arrival order of
//!    all-Shipped sibling verdicts does not change the final state.
//! 2. fan_in_mixed_verdict_is_order_dependent — CHARACTERIZATION: a mixed fan-in
//!    (one Shipped, one ReworkNeeded) IS order-dependent. The two orderings
//!    reach distinct terminal states.
//!
//! std-only. No proptest, no itertools, no Cargo.toml changes.

use orchestrator_fsm::handle;
use orchestrator_types::lifecycle::{
    BriefEvent, BriefState, GatePolicy, NodeConfig, RetryBudget, WalkConfig, DEFAULT_ATTEMPT_CAP,
};
use orchestrator_types::run_data::RunData;
use orchestrator_types::team::{NodeClass, NodeId};
use orchestrator_types::EventVerdict;
use std::collections::{BTreeMap, HashMap};

// ---------------------------------------------------------------------------
// Fixture — fan-in topology with two sibling verifiers
// ---------------------------------------------------------------------------
//
// Adjacency:
//   coder → [ac-verifier-a, ac-verifier-b]
//   ac-verifier-a → [reviewer]
//   ac-verifier-b → [reviewer]
//   reviewer → []  (sink)
//
// Gate policy: AllMustPass on every node.
// Expected inbound:
//   coder: []
//   ac-verifier-a: [coder]
//   ac-verifier-b: [coder]
//   reviewer: [ac-verifier-a, ac-verifier-b]
//
// Returns (WalkConfig, entry NodeId).

fn fan_in_config() -> (WalkConfig, NodeId) {
    let coder = NodeId("coder".to_owned());
    let a = NodeId("ac-verifier-a".to_owned());
    let b = NodeId("ac-verifier-b".to_owned());
    let reviewer = NodeId("reviewer".to_owned());

    let mut adjacency: HashMap<NodeId, Vec<NodeId>> = HashMap::new();
    adjacency.insert(coder.clone(), vec![a.clone(), b.clone()]);
    adjacency.insert(a.clone(), vec![reviewer.clone()]);
    adjacency.insert(b.clone(), vec![reviewer.clone()]);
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
        a.clone(),
        NodeConfig {
            class: NodeClass("container_bound".to_owned()),
            expected_inbound: vec![coder.clone()],
            policy: GatePolicy::AllMustPass,
        },
    );
    node_configs.insert(
        b.clone(),
        NodeConfig {
            class: NodeClass("container_bound".to_owned()),
            expected_inbound: vec![coder.clone()],
            policy: GatePolicy::AllMustPass,
        },
    );
    node_configs.insert(
        reviewer.clone(),
        NodeConfig {
            class: NodeClass("container_bound".to_owned()),
            expected_inbound: vec![a.clone(), b.clone()],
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

// ---------------------------------------------------------------------------
// Heap's algorithm — permutations(n) -> Vec<Vec<usize>>
// ---------------------------------------------------------------------------

fn permutations(n: usize) -> Vec<Vec<usize>> {
    let mut result = Vec::new();
    let mut arr: Vec<usize> = (0..n).collect();
    heap_generate(&mut arr, n, &mut result);
    result
}

fn heap_generate(arr: &mut Vec<usize>, k: usize, result: &mut Vec<Vec<usize>>) {
    if k == 1 {
        result.push(arr.clone());
        return;
    }
    for i in 0..k {
        heap_generate(arr, k - 1, result);
        if k % 2 == 0 {
            arr.swap(i, k - 1);
        } else {
            arr.swap(0, k - 1);
        }
    }
}

// ---------------------------------------------------------------------------
// Test (c) — all-Shipped fan-in is order-independent
// ---------------------------------------------------------------------------

/// From a post-coder Walking state, all permutations of the two sibling
/// Shipped verdicts, followed by the reviewer's Shipped, lead to the same
/// terminal BriefState::Shipped.
///
/// This property IS true: AllMustPass accumulates evidence without prejudice
/// to sibling arrival order; once both siblings report Shipped, the gate
/// opens identically regardless of which arrived first.
///
/// (per brief_lifecycle.md ## BriefState evidence multiset;
/// #### Operational invariants INV-brief_lifecycle-no-silent-fsm-drops;
/// ## BriefEvent RoleDone)
#[test]
fn fan_in_all_shipped_is_order_independent() {
    let (cfg, entry) = fan_in_config();
    let a = NodeId("ac-verifier-a".to_owned());
    let b = NodeId("ac-verifier-b".to_owned());
    let reviewer = NodeId("reviewer".to_owned());

    // Post-coder state: advance_walker moved the walker to ac-verifier-a
    // (the first sibling whose gate [coder] is satisfied by {coder:Shipped}).
    let mut coder_evidence = BTreeMap::new();
    coder_evidence.insert(NodeId("coder".to_owned()), EventVerdict::Shipped);
    let start = BriefState::Walking {
        node_id: a.clone(),
        evidence: coder_evidence,
        run_data: RunData::None,
        retry: RetryBudget {
            attempt: 1,
            max: DEFAULT_ATTEMPT_CAP,
        },
        prior_round_findings: vec![],
        waived_findings: vec![],
    };

    let sibling_events = [
        BriefEvent::RoleDone {
            node_id: a.clone(),
            verdict: EventVerdict::Shipped,
            findings: vec![],
            run_data: None,
        },
        BriefEvent::RoleDone {
            node_id: b.clone(),
            verdict: EventVerdict::Shipped,
            findings: vec![],
            run_data: None,
        },
    ];
    let reviewer_event = BriefEvent::RoleDone {
        node_id: reviewer.clone(),
        verdict: EventVerdict::Shipped,
        findings: vec![],
        run_data: None,
    };

    let perms = permutations(sibling_events.len());

    // Compute reference from permutation 0 (the identity ordering).
    let reference = {
        let mut s = start.clone();
        for &idx in &perms[0] {
            s = handle(&s, &sibling_events[idx], &cfg, &entry).expect("valid sibling transition");
        }
        handle(&s, &reviewer_event, &cfg, &entry).expect("reviewer transition")
    };
    assert_eq!(
        reference,
        BriefState::Shipped,
        "reference permutation must reach Shipped"
    );

    for perm in &perms {
        let mut s = start.clone();
        for &idx in perm {
            s = handle(&s, &sibling_events[idx], &cfg, &entry).expect("valid sibling transition");
        }
        let final_state = handle(&s, &reviewer_event, &cfg, &entry).expect("reviewer transition");
        assert_eq!(
            final_state, reference,
            "all-Shipped fan-in must be order-independent: permutation {perm:?} diverged"
        );
    }
}

// ---------------------------------------------------------------------------
// Test (d) — mixed-verdict fan-in is order-DEPENDENT (characterization)
// ---------------------------------------------------------------------------

/// CHARACTERIZATION TEST — pins the ACTUAL divergent behavior of a mixed
/// [Shipped, ReworkNeeded] fan-in. The two orderings reach DIFFERENT states.
///
/// WHY they diverge (per brief_lifecycle.md ## BriefEvent RoleDone):
///   EventVerdict::Shipped routes through advance_walker, which consults the
///   downstream gate and WAITS at the fan-in until both siblings report.
///   EventVerdict::ReworkNeeded routes through increment_or_fail, which
///   IMMEDIATELY rewinds to the entry node and clears all evidence — without
///   waiting for any outstanding siblings.
///
///   Therefore:
///   - order1 [a:Shipped, b:ReworkNeeded]: a's Shipped parks at the fan-in
///     (ac-verifier-b not yet reported), then b's ReworkNeeded triggers an
///     immediate entry rewind → Walking{coder, evidence:{}, retry.attempt=2}.
///   - order2 [b:ReworkNeeded, a:Shipped]: b's ReworkNeeded immediately
///     rewinds → Walking{coder, evidence:{}, retry.attempt=2}, then a's
///     late-arriving Shipped is NOT a late event (ac-verifier-a is downstream
///     of coder, not upstream), so advance_walker folds it into the cleared
///     state and parks at Walking{ac-verifier-a, evidence:{ac-verifier-a:Shipped},
///     retry.attempt=2} — still waiting for b's next report.
#[test]
fn fan_in_mixed_verdict_is_order_dependent() {
    let (cfg, entry) = fan_in_config();
    let a = NodeId("ac-verifier-a".to_owned());
    let b = NodeId("ac-verifier-b".to_owned());

    let mut coder_evidence = BTreeMap::new();
    coder_evidence.insert(NodeId("coder".to_owned()), EventVerdict::Shipped);
    // Post-coder start: node_id=ac-verifier-a, evidence={coder:Shipped}, retry attempt 1.
    let start = BriefState::Walking {
        node_id: a.clone(),
        evidence: coder_evidence,
        run_data: RunData::None,
        retry: RetryBudget {
            attempt: 1,
            max: DEFAULT_ATTEMPT_CAP,
        },
        prior_round_findings: vec![],
        waived_findings: vec![],
    };

    // order1 = [a:Shipped, then b:ReworkNeeded]
    let final_1 = {
        let s1 = handle(
            &start,
            &BriefEvent::RoleDone {
                node_id: a.clone(),
                verdict: EventVerdict::Shipped,
                findings: vec![],
                run_data: None,
            },
            &cfg,
            &entry,
        )
        .expect("order1 step1: a:Shipped");
        handle(
            &s1,
            &BriefEvent::RoleDone {
                node_id: b.clone(),
                verdict: EventVerdict::ReworkNeeded,
                findings: vec![],
                run_data: None,
            },
            &cfg,
            &entry,
        )
        .expect("order1 step2: b:ReworkNeeded")
    };

    // order2 = [b:ReworkNeeded, then a:Shipped]
    let final_2 = {
        let s1 = handle(
            &start,
            &BriefEvent::RoleDone {
                node_id: b.clone(),
                verdict: EventVerdict::ReworkNeeded,
                findings: vec![],
                run_data: None,
            },
            &cfg,
            &entry,
        )
        .expect("order2 step1: b:ReworkNeeded");
        handle(
            &s1,
            &BriefEvent::RoleDone {
                node_id: a.clone(),
                verdict: EventVerdict::Shipped,
                findings: vec![],
                run_data: None,
            },
            &cfg,
            &entry,
        )
        .expect("order2 step2: a:Shipped")
    };

    // The two orderings MUST diverge — this is the order-dependence assertion.
    assert_ne!(
        final_1, final_2,
        "mixed-verdict fan-in must be order-dependent: the two orderings must produce different states"
    );

    // Pin order1: a:Shipped waits at the fan-in gate; b:ReworkNeeded then
    // triggers an immediate increment_or_fail rewind to the entry node.
    assert_eq!(
        final_1,
        BriefState::Walking {
            node_id: entry.clone(),
            evidence: BTreeMap::new(),
            run_data: RunData::None,
            retry: RetryBudget {
                attempt: 2,
                max: DEFAULT_ATTEMPT_CAP,
            },
            prior_round_findings: vec![],
            waived_findings: vec![],
        },
        "order1 [a:Shipped, b:ReworkNeeded] must rewind to entry with attempt=2"
    );

    // Pin order2: b:ReworkNeeded immediately rewinds to entry; a's Shipped
    // then arrives on the cleared state and advance_walker parks at
    // ac-verifier-a (still waiting for b to report again).
    let mut expected_evidence_2 = BTreeMap::new();
    expected_evidence_2.insert(a.clone(), EventVerdict::Shipped);
    assert_eq!(
        final_2,
        BriefState::Walking {
            node_id: a.clone(),
            evidence: expected_evidence_2,
            run_data: RunData::None,
            retry: RetryBudget {
                attempt: 2,
                max: DEFAULT_ATTEMPT_CAP,
            },
            prior_round_findings: vec![],
            waived_findings: vec![],
        },
        "order2 [b:ReworkNeeded, a:Shipped] must park at ac-verifier-a with attempt=2"
    );
}
