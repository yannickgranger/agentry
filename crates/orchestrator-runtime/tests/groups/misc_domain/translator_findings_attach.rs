//! Findings plumbing regression (the gap that made the #1762
//! INV-ConvergingRoundNoBump fix inert in production): the translator
//! must accumulate `EventKind::Finding` events per agent and attach them
//! to the agent's `RoleDone` on the rewind verdicts
//! (`ReworkNeeded`/`Failed`), realizing the `brief_lifecycle.md`
//! mapping-table row `reviewer-* → RoleDone { findings: [...] }`. Before
//! the plumbing, `translate_generic_role_done` hardcoded
//! `findings: vec![]`, so the FSM's `prior_round_findings` stayed
//! permanently empty and every rework round was judged non-converging.

use orchestrator_runtime::lifecycle_driver::build_walk_config;
use orchestrator_runtime::lifecycle_ports::{translate_trace_entry, ShipperMsg};
use orchestrator_types::event::{Event, EventKind, EventVerdict};
use orchestrator_types::lifecycle::BriefEvent;
use orchestrator_types::review::{FindingOrigin, ReviewFinding, Severity};
use serde_json::json;
use std::collections::HashMap;

type FindingsAcc = HashMap<String, Vec<ReviewFinding>>;

fn spawned(role: &str) -> Event {
    Event {
        kind: EventKind::Event {
            payload: json!({ "agent_event": "spawned", "role_name": role }),
        },
        at: chrono::Utc::now(),
    }
}

fn done(verdict: EventVerdict) -> Event {
    Event {
        kind: EventKind::Done {
            verdict,
            reason: None,
            refusal_count: 0,
        },
        at: chrono::Utc::now(),
    }
}

fn finding_event(file: &str, msg: &str) -> Event {
    Event {
        kind: EventKind::Finding {
            finding: ReviewFinding {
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
            },
        },
        at: chrono::Utc::now(),
    }
}

/// Drive `spawned → events → done` for one downstream reviewer agent and
/// return the translated `Done` BriefEvent.
fn drive_reviewer(
    findings_acc: &mut FindingsAcc,
    role_by_agent: &mut HashMap<String, String>,
    agent_id: &str,
    events: Vec<Event>,
    verdict: EventVerdict,
) -> Option<BriefEvent> {
    let mut last_shipper_msg: Option<ShipperMsg> = None;
    // Pre-populate the entry node so the reviewer spawn is a downstream
    // spawn (no entry-side lifecycle event).
    role_by_agent.insert(
        "agt_coder_entry".to_string(),
        "coder-claude-agentry".to_string(),
    );
    let _ = translate_trace_entry(
        role_by_agent,
        &mut last_shipper_msg,
        findings_acc,
        agent_id.to_string(),
        spawned("reviewer-claude-agentry"),
        "coder-claude-agentry",
    )
    .expect("spawn translates");
    for ev in events {
        let _ = translate_trace_entry(
            role_by_agent,
            &mut last_shipper_msg,
            findings_acc,
            agent_id.to_string(),
            ev,
            "coder-claude-agentry",
        )
        .expect("event translates");
    }
    translate_trace_entry(
        role_by_agent,
        &mut last_shipper_msg,
        findings_acc,
        agent_id.to_string(),
        done(verdict),
        "coder-claude-agentry",
    )
    .expect("done translates")
}

#[test]
fn rework_done_carries_accumulated_findings_in_order() {
    let mut acc: FindingsAcc = HashMap::new();
    let mut roles = HashMap::new();
    let out = drive_reviewer(
        &mut acc,
        &mut roles,
        "agt_r1",
        vec![
            finding_event("src/a.rs", "blocker A"),
            finding_event("src/b.rs", "blocker B"),
        ],
        EventVerdict::ReworkNeeded,
    );
    match out {
        Some(BriefEvent::RoleDone { findings, .. }) => {
            assert_eq!(findings.len(), 2);
            assert_eq!(findings[0].message, "blocker A");
            assert_eq!(findings[1].message, "blocker B");
        }
        other => panic!("expected RoleDone with findings, got {other:?}"),
    }
}

#[test]
fn shipped_done_stays_lean_even_after_finding_events() {
    let mut acc: FindingsAcc = HashMap::new();
    let mut roles = HashMap::new();
    let out = drive_reviewer(
        &mut acc,
        &mut roles,
        "agt_r2",
        vec![finding_event("src/a.rs", "advisory noted")],
        EventVerdict::Shipped,
    );
    match out {
        Some(BriefEvent::RoleDone { findings, .. }) => {
            assert!(findings.is_empty(), "Shipped RoleDone must stay lean");
        }
        other => panic!("expected RoleDone, got {other:?}"),
    }
}

#[test]
fn accumulation_drains_on_done_so_rounds_never_leak() {
    let mut acc: FindingsAcc = HashMap::new();
    let mut roles = HashMap::new();
    let _ = drive_reviewer(
        &mut acc,
        &mut roles,
        "agt_r3",
        vec![finding_event("src/a.rs", "round-1 blocker")],
        EventVerdict::ReworkNeeded,
    );
    assert!(
        acc.is_empty(),
        "Done must drain the agent's accumulation: {acc:?}"
    );
    // A second round for the same agent id starts fresh.
    let out = drive_reviewer(
        &mut acc,
        &mut roles,
        "agt_r3",
        vec![],
        EventVerdict::ReworkNeeded,
    );
    match out {
        Some(BriefEvent::RoleDone { findings, .. }) => {
            assert!(findings.is_empty(), "no leak from the prior round");
        }
        other => panic!("expected RoleDone, got {other:?}"),
    }
}

/// `build_walk_config` seeds the FSM budget from the topology: the FSM is
/// the single budget authority (`brief_retry_budget.md`), so the
/// topology's `max_retries` must reach `RetryBudget.max` via
/// `WalkConfig.max_attempts` — `0` ("no retry") maps to one attempt.
#[test]
fn walk_config_seeds_max_attempts_from_topology() {
    let team_json = |max_retries: u32| {
        serde_json::from_value::<orchestrator_types::TeamTopology>(json!({
            "name": "t",
            "version": 1,
            "roles": [{ "name": "coder-claude-agentry", "version": 1 }],
            "message_graph": [],
            "terminal_role": { "name": "coder-claude-agentry", "version": 1 },
            "max_retries": max_retries,
        }))
        .expect("topology parses")
    };
    assert_eq!(build_walk_config(&team_json(2)).max_attempts, 2);
    assert_eq!(
        build_walk_config(&team_json(0)).max_attempts,
        1,
        "max_retries=0 means no retry — exactly one attempt"
    );
}
