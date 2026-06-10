//! B7 regression fence — the translator must carry the shipper's
//! `head_sha` from its pre-Done `Message` (to the ci-watcher) onto the
//! shipper `RoleDone`'s `RunData::PrTracking`. Before the fix the
//! `EventKind::Message` payload was dropped (`_ => Ok(None)`), so the
//! shipper `RoleDone` emitted `run_data: None` and the FSM never saw the
//! PR identifiers. Drive the synthetic `spawned → Message → Done`
//! sequence through `translate_trace_entry` and pin the PrTracking it
//! must now produce.

use orchestrator_runtime::lifecycle_ports::{translate_trace_entry, ShipperMsg};
use orchestrator_types::event::{Event, EventKind, EventVerdict};
use orchestrator_types::lifecycle::BriefEvent;
use orchestrator_types::run_data::RunData;
use orchestrator_types::NodeId;
use serde_json::json;
use std::collections::HashMap;

#[test]
fn shipper_done_emits_pr_tracking_from_prior_message() {
    let mut role_by_agent = HashMap::new();
    let mut last_shipper_msg: Option<ShipperMsg> = None;
    let mut findings_acc: HashMap<String, Vec<orchestrator_types::ReviewFinding>> = HashMap::new();

    let agent_id = "agt_s".to_string();

    // (1) spawned — registers role mapping.
    let spawned = Event {
        kind: EventKind::Event {
            payload: json!({
                "agent_event": "spawned",
                "role_name": "shipper-agentry",
            }),
        },
        at: chrono::Utc::now(),
    };
    let _ = translate_trace_entry(
        &mut role_by_agent,
        &mut last_shipper_msg,
        &mut findings_acc,
        agent_id.clone(),
        spawned,
        "coder-claude-agentry",
    )
    .expect("spawned ok");

    // (2) Message — memoizes pr_number + head_sha.
    let msg = Event {
        kind: EventKind::Message {
            to: "ci-watcher-agentry".to_string(),
            payload: json!({ "pr_number": 42, "pr_url": "https://...", "head_sha": "abc123def" }),
        },
        at: chrono::Utc::now(),
    };
    let _ = translate_trace_entry(
        &mut role_by_agent,
        &mut last_shipper_msg,
        &mut findings_acc,
        agent_id.clone(),
        msg,
        "coder-claude-agentry",
    )
    .expect("msg ok");

    assert!(
        last_shipper_msg.is_some(),
        "Message arm should populate memo"
    );
    let memo = last_shipper_msg
        .as_ref()
        .expect("memo set after Message arm");
    assert_eq!(memo.pr_number, 42);
    assert_eq!(memo.head_sha, "abc123def");

    // (3) Done — should emit RoleDone with PrTracking.
    let done = Event {
        kind: EventKind::Done {
            verdict: EventVerdict::Shipped,
            reason: None,
            refusal_count: 0,
        },
        at: chrono::Utc::now(),
    };
    let out = translate_trace_entry(
        &mut role_by_agent,
        &mut last_shipper_msg,
        &mut findings_acc,
        agent_id,
        done,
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
            assert_eq!(node_id, NodeId("shipper-agentry".to_string()));
            assert_eq!(verdict, EventVerdict::Shipped);
            assert!(findings.is_empty());
            match run_data {
                Some(RunData::PrTracking {
                    pr_number,
                    head_sha,
                }) => {
                    assert_eq!(pr_number, 42);
                    assert_eq!(head_sha, "abc123def");
                }
                other => panic!("expected PrTracking; got {other:?}"),
            }
        }
        other => panic!("expected RoleDone; got {other:?}"),
    }
}
