//! S1b contract fence — every topology shape walks
//! `Submitted → … → terminal Shipped` through the FSM + translator,
//! including the non-coder-entry shapes the S1b RoleStarted wiring
//! rescued.
//!
//! Before S1b, the translator emitted a `CoderStarted` only for a coder
//! entry node and `Ok(None)` for any other spawn — so a non-coder entry
//! node (e.g. `agentry-self-dream-v0`'s sole `post-mortem-clusterer-agentry`
//! or `agentry-null-v0`'s sole `null-agent-agentry`) produced no entry
//! BriefEvent and the brief stranded in `Submitted` forever. S1b emits
//! `RoleStarted` for a non-coder ENTRY node so it leaves `Submitted` the
//! same way a coder entry does via `CoderStarted`.
//!
//! This is the regression fence that catches non-coder-entry stranding at
//! PR time: for each entry shape it drives the translator's `spawned` →
//! entry BriefEvent, walks the FSM `Submitted → Walking`, then folds the
//! entry node's `Done` → `RoleDone` and asserts the single-node topology
//! reaches terminal `Shipped`. It also pins that a `RoleDone` arriving in
//! `Submitted` without a prior entry event is `InvalidTransition`.

use orchestrator_fsm::handle;
use orchestrator_runtime::lifecycle_ports::{translate_trace_entry, ShipperMsg};
use orchestrator_types::event::{Event, EventKind, EventVerdict};
use orchestrator_types::lifecycle::{BriefEvent, BriefState, GatePolicy, NodeConfig, WalkConfig};
use orchestrator_types::team::{NodeClass, NodeId};
use orchestrator_types::RunData;
use serde_json::json;
use std::collections::HashMap;

fn spawned(role: &str) -> Event {
    Event {
        kind: EventKind::Event {
            payload: json!({ "agent_event": "spawned", "role_name": role }),
        },
        at: chrono::Utc::now(),
    }
}

fn done_shipped() -> Event {
    Event {
        kind: EventKind::Done {
            verdict: EventVerdict::Shipped,
            reason: None,
            refusal_count: 0,
        },
        at: chrono::Utc::now(),
    }
}

/// A single-node topology: one sink node, no edges. The walk terminates at
/// this node's `RoleDone` — `advance_walker` finds no downstream and yields
/// terminal `Shipped`. Models the `agentry-self-dream-v0` /
/// `agentry-null-v0` shape (`message_graph []`, sole role).
fn single_node_walk(role: &str) -> (WalkConfig, NodeId) {
    let node = NodeId(role.to_string());
    let mut node_configs: HashMap<NodeId, NodeConfig> = HashMap::new();
    node_configs.insert(
        node.clone(),
        NodeConfig {
            class: NodeClass("container_bound".into()),
            expected_inbound: vec![],
            policy: GatePolicy::AllMustPass,
        },
    );
    (
        WalkConfig {
            adjacency: HashMap::new(),
            node_configs,
            max_attempts: orchestrator_types::lifecycle::DEFAULT_ATTEMPT_CAP,
        },
        node,
    )
}

#[derive(Clone, Copy)]
enum Entry {
    Coder,
    NonCoder,
}

/// Walk one single-node topology shape `Submitted → Walking → Shipped`
/// through the translator + FSM, asserting the entry BriefEvent variant the
/// translator selects and the `Walking.run_data` the entry produces.
fn assert_shape_walks_to_shipped(role: &str, entry: Entry) {
    let (walk, entry_node) = single_node_walk(role);
    let mut role_by_agent: HashMap<String, String> = HashMap::new();
    let mut last_shipper_msg: Option<ShipperMsg> = None;
    let mut findings_acc: HashMap<String, Vec<orchestrator_types::ReviewFinding>> = HashMap::new();
    let agent_id = "agt_entry".to_string();

    // 1. The entry node's spawn (role_by_agent empty) → the entry
    //    BriefEvent the translator selects by entry-node identity.
    let entry_event = translate_trace_entry(
        &mut role_by_agent,
        &mut last_shipper_msg,
        &mut findings_acc,
        agent_id.clone(),
        spawned(role),
        entry_node.0.as_str(),
    )
    .expect("spawned translate ok")
    .expect("an entry-node spawn must yield an entry BriefEvent");

    match (entry, &entry_event) {
        (Entry::Coder, BriefEvent::CoderStarted { role_name, .. }) => {
            assert_eq!(
                role_name.as_str(),
                role,
                "CoderStarted carries the entry role name"
            );
        }
        (
            Entry::NonCoder,
            BriefEvent::RoleStarted {
                agent_id: aid,
                role_name,
                ..
            },
        ) => {
            assert_eq!(
                role_name.as_str(),
                role,
                "RoleStarted carries the entry role name"
            );
            assert_eq!(
                aid.as_str(),
                agent_id.as_str(),
                "RoleStarted carries the spawned agent id"
            );
        }
        (Entry::Coder, other) => panic!("coder entry must emit CoderStarted; got {other:?}"),
        (Entry::NonCoder, other) => panic!("non-coder entry must emit RoleStarted; got {other:?}"),
    }

    // 2. The entry event from Submitted → Walking at the entry node, with
    //    run_data keyed off the entry kind (Coder for a coder entry, None
    //    for a non-coder entry).
    let walking = handle(&BriefState::Submitted, &entry_event, &walk, &entry_node)
        .expect("the entry event is valid from Submitted");
    match &walking {
        BriefState::Walking {
            node_id, run_data, ..
        } => {
            assert_eq!(node_id, &entry_node, "Walking pins the entry node");
            match (entry, run_data) {
                (Entry::Coder, RunData::Coder { agent_id: aid }) => {
                    assert_eq!(
                        aid.as_str(),
                        agent_id.as_str(),
                        "a coder entry carries the coder agent id"
                    );
                }
                (Entry::NonCoder, RunData::None) => {}
                (_, other) => panic!("unexpected run_data {other:?} for this entry kind"),
            }
        }
        other => panic!("the entry event must reach Walking; got {other:?}"),
    }

    // 3. The entry node's Done folds (via the translator) to a RoleDone;
    //    with no downstream the sole node is a sink → terminal Shipped.
    let role_done = translate_trace_entry(
        &mut role_by_agent,
        &mut last_shipper_msg,
        &mut findings_acc,
        agent_id,
        done_shipped(),
        entry_node.0.as_str(),
    )
    .expect("done translate ok")
    .expect("the entry node's Done must fold to a RoleDone");
    assert!(
        matches!(role_done, BriefEvent::RoleDone { .. }),
        "the entry node's Done folds to RoleDone; got {role_done:?}"
    );
    let shipped =
        handle(&walking, &role_done, &walk, &entry_node).expect("RoleDone is valid while Walking");
    assert_eq!(
        shipped,
        BriefState::Shipped,
        "a single-node topology terminates at its sole node's RoleDone"
    );
}

#[test]
fn coder_entry_topology_walks_submitted_to_shipped() {
    // (a) coder-entry: the entry role is a coder, so the translator emits
    // CoderStarted and the FSM enters Walking with RunData::Coder.
    assert_shape_walks_to_shipped("coder-claude-agentry", Entry::Coder);
}

#[test]
fn agentry_self_dream_v0_walks_submitted_to_shipped() {
    // (b) agentry-self-dream-v0: sole node post-mortem-clusterer-agentry,
    // message_graph []. A non-coder entry node — pre-S1b it stranded in
    // Submitted; now it leaves via RoleStarted with RunData::None.
    assert_shape_walks_to_shipped("post-mortem-clusterer-agentry", Entry::NonCoder);
}

#[test]
fn agentry_null_v0_walks_submitted_to_shipped() {
    // (c) agentry-null-v0: sole non-coder node null-agent-agentry. Same
    // non-coder-entry shape as the dream topology.
    assert_shape_walks_to_shipped("null-agent-agentry", Entry::NonCoder);
}

#[test]
fn role_done_from_submitted_without_entry_event_is_invalid() {
    // The regression fence: a RoleDone arriving in Submitted (no prior
    // CoderStarted / RoleStarted) is not a legal transition. This is the
    // failure shape a dropped entry event would produce — the brief cannot
    // skip straight from Submitted to a node-completion.
    let (walk, entry_node) = single_node_walk("null-agent-agentry");
    let role_done = BriefEvent::RoleDone {
        node_id: entry_node.clone(),
        verdict: EventVerdict::Shipped,
        findings: vec![],
        run_data: None,
    };
    let out = handle(&BriefState::Submitted, &role_done, &walk, &entry_node);
    assert!(
        out.is_err(),
        "RoleDone in Submitted without a prior entry event must be InvalidTransition; got {out:?}"
    );
}
