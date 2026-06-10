//! #758/#773 regression — the translator must fold a non-coder role's
//! `Done` into a `RoleDone` so the FSM advances. Before the fix, the
//! `role_by_agent` insert in `translate_trace_entry` was gated on
//! `role_kind(role).is_some()` and the `None` Done-arm dropped any role
//! outside role_kind's allowlist. A `behavior-anchor-verifier` (whose name
//! does not match the `verifier-` prefix) thus had its `Done` silently
//! dropped: the FSM never folded its evidence, the downstream node never
//! spawned, and the brief froze at the verifier node. Drive
//! `spawned → Done` through `translate_trace_entry` and pin the `RoleDone`
//! it must now produce.

use orchestrator_runtime::lifecycle_ports::{translate_trace_entry, ShipperMsg};
use orchestrator_types::event::{Event, EventKind, EventVerdict};
use orchestrator_types::lifecycle::BriefEvent;
use orchestrator_types::NodeId;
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

/// A `spawned → Done` for `role` must register the agent→role mapping and
/// fold the `Done` into a generic `RoleDone` pinned to the role's node.
fn assert_done_folds_to_roledone(role: &str) {
    let mut role_by_agent = HashMap::new();
    let mut last_shipper_msg: Option<ShipperMsg> = None;
    let mut findings_acc: HashMap<String, Vec<orchestrator_types::ReviewFinding>> = HashMap::new();
    let agent_id = "agt_x".to_string();

    // S1b: pre-populate a prior entry node so this non-coder role's spawn
    // is a DOWNSTREAM spawn (role_by_agent non-empty), not the topology
    // entry node. After S1b the entry-node non-coder spawn emits
    // RoleStarted; this #758/#773 test guards the DONE-fold, so it must
    // drive the downstream-spawn path that still yields no BriefEvent.
    role_by_agent.insert(
        "agt_coder_entry".to_string(),
        "coder-claude-agentry".to_string(),
    );

    let out = translate_trace_entry(
        &mut role_by_agent,
        &mut last_shipper_msg,
        &mut findings_acc,
        agent_id.clone(),
        spawned(role),
        "coder-claude-agentry",
    )
    .expect("spawned ok");
    assert!(
        out.is_none(),
        "a downstream non-coder spawn emits no BriefEvent (entry-node non-coder spawns emit RoleStarted — covered by fsm_entry_all_topologies_test)"
    );
    assert_eq!(
        role_by_agent.get(&agent_id).map(String::as_str),
        Some(role),
        "spawned must record the agent→role mapping regardless of role_kind"
    );

    let out = translate_trace_entry(
        &mut role_by_agent,
        &mut last_shipper_msg,
        &mut findings_acc,
        agent_id,
        done_shipped(),
        "coder-claude-agentry",
    )
    .expect("done ok");
    match out {
        Some(BriefEvent::RoleDone {
            node_id,
            verdict,
            findings,
            run_data,
        }) => {
            assert_eq!(node_id, NodeId(role.to_string()));
            assert_eq!(verdict, EventVerdict::Shipped);
            assert!(findings.is_empty());
            assert!(run_data.is_none());
        }
        other => panic!("expected RoleDone for {role}; got {other:?}"),
    }
}

#[test]
fn behavior_anchor_verifier_done_folds_as_roledone() {
    // The #773 case: the role name does not match the `verifier-` prefix,
    // so before the fix role_kind returned None and the Done was dropped.
    assert_done_folds_to_roledone("behavior-anchor-verifier-agentry");
}

#[test]
fn unrecognized_role_done_folds_as_roledone() {
    // The de-gate + None-arm robustness: a role role_kind does not know
    // still completes its topology node and must fold — no silent drop.
    assert_done_folds_to_roledone("null-agent-agentry");
}
