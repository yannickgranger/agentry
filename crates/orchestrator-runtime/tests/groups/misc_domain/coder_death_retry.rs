//! Regression tests for INV-CoderDeathConsumesRetry (#1826)
//! (brief_retry_budget.md ## RetryBudget).
//!
//! A coder (entry-node) role that terminates WITHOUT a terminal `done` event
//! consumes ONE retry attempt and re-enters through the normal rework path
//! (workspace reset + FSM `RoleDone(Failed)` injection). It never blind-
//! respawns and never immediately terminal-fails while retries remain.
//!
//! Four test tiers:
//! 1. `partition_coder_no_done_failures` routing — pure, no Redis.
//!    (a) entry-node no-done-event death → coder_deaths (consumed by FSM).
//!    (b) non-entry-node (judge) death → remaining (handled by judge partition).
//!    (c) non-no_done_event entry-node death → remaining (normal failure).
//! 2. FSM behavior (pure, via `orchestrator_types::lifecycle::handle`):
//!    (a) coder death at attempt < max → `Walking{attempt+1}` (retry available).
//!    (b) coder death at attempt == max → `Failed{RetryExhausted}`.
//! 3. Judge routing unchanged — `partition_coder_no_done_failures` passes judge
//!    deaths through so `partition_judge_no_done_failures` still handles them.

use orchestrator_runtime::brief_execution_driver::{
    partition_coder_no_done_failures, partition_judge_no_done_failures,
};
use orchestrator_types::role::RoleName;
use orchestrator_types::{MessageEdge, RoleRef, TeamName, TeamTopology};
use std::collections::HashMap;

// ─── Topology helpers (shared across tiers) ──────────────────────────────────

fn coder_role() -> RoleRef {
    RoleRef {
        name: RoleName("coder-claude-agentry".to_string()),
        version: 1,
    }
}

fn judge_role() -> RoleRef {
    RoleRef {
        name: RoleName("ac-verifier-gemini-agentry".to_string()),
        version: 1,
    }
}

/// Minimal two-role topology: coder (entry node, no incoming edges) → judge.
fn two_role_topology() -> TeamTopology {
    let coder = coder_role();
    let judge = judge_role();
    TeamTopology {
        name: TeamName("test-team".to_string()),
        version: 1,
        roles: vec![coder.clone(), judge.clone()],
        message_graph: vec![MessageEdge {
            from: coder,
            to: judge.clone(),
            permit_overrides_from: None,
            rework_target: None,
            gate_policy: None,
        }],
        terminal_role: judge,
        max_retries: 2,
        node_classes: HashMap::new(),
    }
}

// ─── Tier 1: partition_coder_no_done_failures routing tests ──────────────────

#[test]
fn partition_coder_no_done_failures_extracts_entry_node_coder_death() {
    // INV-CoderDeathConsumesRetry: entry-node no-done-event death routes to
    // coder_deaths (budget-consuming FSM injection path), NOT remaining.
    let topology = two_role_topology();
    let attribution =
        "cause:no_done_event agent exited 1 without done event (self-exit, not signalled)";
    let failures = vec![(coder_role(), Some(attribution.to_string()))];

    let (remaining, coder_deaths) = partition_coder_no_done_failures(failures, &topology);

    assert!(
        remaining.is_empty(),
        "entry-node coder death must NOT land in remaining; got: {remaining:?}"
    );
    assert_eq!(
        coder_deaths.len(),
        1,
        "entry-node coder death must land in coder_deaths"
    );
    assert_eq!(
        coder_deaths[0].0,
        coder_role(),
        "coder_deaths must carry the coder role ref"
    );
    assert!(
        coder_deaths[0].1.contains("no_done_event"),
        "coder_deaths attribution must contain no_done_event; got: {}",
        coder_deaths[0].1
    );
}

#[test]
fn partition_coder_no_done_failures_passes_through_non_entry_node_death() {
    // Judge (non-entry) no-done-event deaths must pass through to remaining so
    // partition_judge_no_done_failures can handle them (budget-neutral path).
    let topology = two_role_topology();
    let attribution =
        "cause:no_done_event agent exited 1 without done event (self-exit, not signalled)";
    let failures = vec![(judge_role(), Some(attribution.to_string()))];

    let (remaining, coder_deaths) = partition_coder_no_done_failures(failures, &topology);

    assert!(
        coder_deaths.is_empty(),
        "judge death must NOT land in coder_deaths; got: {coder_deaths:?}"
    );
    assert_eq!(
        remaining.len(),
        1,
        "judge death must pass through to remaining for the judge partition"
    );
    assert_eq!(
        remaining[0].0,
        judge_role(),
        "remaining must carry the judge role ref"
    );
}

#[test]
fn partition_coder_no_done_failures_passes_through_non_no_done_event_entry_failure() {
    // Regular (non-no_done_event) coder failures must pass through to remaining.
    // Only no-done-event deaths are the INV-CoderDeathConsumesRetry scope.
    let topology = two_role_topology();
    let failures = vec![(
        coder_role(),
        Some("acceptance failed: tests failed".to_string()),
    )];

    let (remaining, coder_deaths) = partition_coder_no_done_failures(failures, &topology);

    assert!(
        coder_deaths.is_empty(),
        "non-no_done_event failure must NOT land in coder_deaths; got: {coder_deaths:?}"
    );
    assert_eq!(
        remaining.len(),
        1,
        "non-no_done_event coder failure must pass through to remaining"
    );
}

// ─── Tier 2: FSM behavior (pure; `orchestrator_types::lifecycle::handle`) ────

/// Minimal `WalkConfig` for the two-role coder → judge topology.
fn minimal_walk_config() -> orchestrator_types::lifecycle::WalkConfig {
    use orchestrator_types::lifecycle::{GatePolicy, NodeConfig, WalkConfig};
    use orchestrator_types::team::{NodeClass, NodeId};

    let coder_id = NodeId("coder-claude-agentry".to_string());
    let judge_id = NodeId("ac-verifier-gemini-agentry".to_string());

    let mut adjacency = HashMap::new();
    adjacency.insert(coder_id.clone(), vec![judge_id.clone()]);
    adjacency.insert(judge_id.clone(), vec![]);

    let mut node_configs = HashMap::new();
    node_configs.insert(
        coder_id.clone(),
        NodeConfig {
            class: NodeClass("coder".to_string()),
            expected_inbound: vec![],
            policy: GatePolicy::AllMustPass,
        },
    );
    node_configs.insert(
        judge_id,
        NodeConfig {
            class: NodeClass("verifier".to_string()),
            expected_inbound: vec![coder_id.clone()],
            policy: GatePolicy::AllMustPass,
        },
    );

    WalkConfig {
        adjacency,
        node_configs,
        max_attempts: 2,
    }
}

#[test]
fn fsm_coder_death_below_max_consumes_attempt_and_returns_walking() {
    // INV-CoderDeathConsumesRetry: first coder death at attempt=1, max=2
    // increments attempt and returns Walking at the entry node (retry available).
    // This pins the FSM behavior that inject_coder_death_role_done relies on.
    use orchestrator_types::lifecycle::{BriefEvent, BriefState, RetryBudget};
    use orchestrator_types::run_data::RunData;
    use orchestrator_types::team::NodeId;
    use orchestrator_types::EventVerdict;
    use std::collections::BTreeMap;

    let walk_config = minimal_walk_config();
    let coder_id = NodeId("coder-claude-agentry".to_string());
    let state = BriefState::Walking {
        node_id: coder_id.clone(),
        evidence: BTreeMap::new(),
        run_data: RunData::None,
        retry: RetryBudget { attempt: 1, max: 2 },
        prior_round_findings: vec![],
        waived_findings: vec![],
    };
    let event = BriefEvent::RoleDone {
        node_id: coder_id.clone(),
        verdict: EventVerdict::Failed,
        findings: vec![],
        run_data: None,
    };

    let next = orchestrator_types::lifecycle::handle(&state, &event, &walk_config, &coder_id)
        .expect("RoleDone(Failed) on Walking must be a valid transition");

    match next {
        BriefState::Walking { node_id, retry, .. } => {
            assert_eq!(node_id, coder_id, "respawn must be at the entry node");
            assert_eq!(retry.attempt, 2, "attempt must be incremented by one");
            assert_eq!(retry.max, 2, "max must be unchanged");
        }
        other => panic!("expected Walking after coder death below max, got: {other:?}"),
    }
}

#[test]
fn fsm_coder_death_at_max_terminates_with_retry_exhausted() {
    // INV-CoderDeathConsumesRetry: coder death at attempt==max terminates
    // Failed{RetryExhausted} — the distinct reason from BudgetExhausted.
    use orchestrator_types::lifecycle::{BriefEvent, BriefState, Reason, RetryBudget};
    use orchestrator_types::run_data::RunData;
    use orchestrator_types::team::NodeId;
    use orchestrator_types::EventVerdict;
    use std::collections::BTreeMap;

    let walk_config = minimal_walk_config();
    let coder_id = NodeId("coder-claude-agentry".to_string());
    let state = BriefState::Walking {
        node_id: coder_id.clone(),
        evidence: BTreeMap::new(),
        run_data: RunData::None,
        retry: RetryBudget { attempt: 2, max: 2 },
        prior_round_findings: vec![],
        waived_findings: vec![],
    };
    let event = BriefEvent::RoleDone {
        node_id: coder_id.clone(),
        verdict: EventVerdict::Failed,
        findings: vec![],
        run_data: None,
    };

    let next = orchestrator_types::lifecycle::handle(&state, &event, &walk_config, &coder_id)
        .expect("RoleDone(Failed) on Walking must be a valid transition");

    assert_eq!(
        next,
        BriefState::Failed {
            reason: Reason::RetryExhausted
        },
        "coder death at attempt==max must terminate with RetryExhausted"
    );
}

// ─── Tier 3: judge routing unchanged after coder death extraction ─────────────

#[test]
fn judge_routing_unaffected_by_coder_death_extraction() {
    // After partition_coder_no_done_failures extracts coder deaths, the
    // remaining failures are passed to partition_judge_no_done_failures.
    // This test verifies that a judge death in the remaining slice still
    // routes to budget-neutral respawn (INV-JudgeNoDoneEventRespawnOnce
    // is unaffected by the new coder extraction step).
    let topology = two_role_topology();
    let judge_attribution =
        "cause:no_done_event agent exited 1 without done event (self-exit, not signalled)";
    let coder_attribution =
        "cause:no_done_event agent killed by signal 9 (exit 137) without done event — not a spawner-initiated stop";

    // Both a coder death and a judge death in the same batch.
    let failures = vec![
        (coder_role(), Some(coder_attribution.to_string())),
        (judge_role(), Some(judge_attribution.to_string())),
    ];

    // Step 1: extract coder deaths.
    let (remaining, coder_deaths) = partition_coder_no_done_failures(failures, &topology);
    assert_eq!(coder_deaths.len(), 1, "one coder death must be extracted");
    assert_eq!(remaining.len(), 1, "one judge death must remain");

    // Step 2: pass remaining to judge partition (as the driver does).
    let mut judge_state: HashMap<String, String> = HashMap::new();
    let (regular, respawn) =
        partition_judge_no_done_failures(remaining, &topology, &mut judge_state);

    assert!(
        regular.is_empty(),
        "judge first-death must NOT land in regular_failures after coder extraction"
    );
    assert_eq!(
        respawn.len(),
        1,
        "judge first-death must still route to budget-neutral respawn"
    );
    assert_eq!(
        respawn[0].0,
        judge_role(),
        "respawn must carry the judge role ref"
    );
}
