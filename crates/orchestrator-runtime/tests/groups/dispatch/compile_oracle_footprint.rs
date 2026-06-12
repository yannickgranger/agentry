//! Regression pins for the compile-oracle footprint detector.
//!
//! `scan_trace_for_oracle_footprint` is the pure core of the detection;
//! these tests drive all four behavioral scenarios without a live Redis
//! fixture (no sleeps, no hardcoded connection strings):
//!
//! 1. Positive footprint: compile-class blocker + zero ra-query ToolCalls
//!    in the coder write-pass window → terminal cause naming the absent surface.
//! 2. Compile-class blocker present but coder DID invoke ra-query → clear.
//! 3. Non-compile blocker (Model origin) → `is_compile_class_blocker` false,
//!    detection never runs — caller guard tested here for correctness.
//! 4. No coder spawn event in the trace slice → clear (can't confirm footprint).

use orchestrator_runtime::rework_dispatch::{
    is_compile_class_blocker, scan_trace_for_oracle_footprint,
};
use orchestrator_types::{
    event::ToolCall, Event, EventKind, FindingOrigin, ReviewFinding, Severity,
};
use serde_json::json;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn make_spawn_event(role_name: &str) -> Event {
    Event::new(EventKind::Event {
        payload: json!({
            "agent_event": "spawned",
            "role_name": role_name,
        }),
    })
}

fn make_tool_call_event(tool: &str) -> Event {
    Event::new(EventKind::ToolCall {
        call: ToolCall {
            tool: tool.to_string(),
            args: json!({}),
        },
    })
}

fn make_done_event() -> Event {
    use orchestrator_types::EventVerdict;
    Event::new(EventKind::Done {
        verdict: EventVerdict::Shipped,
        reason: None,
        refusal_count: 0,
    })
}

fn mechanical_blocker(tool: &str) -> ReviewFinding {
    ReviewFinding {
        file: None,
        line: None,
        severity: Severity::Blocker,
        origin: FindingOrigin::Mechanical {
            tool: tool.to_string(),
            rule: None,
        },
        category: "compile".into(),
        message: "type error".into(),
        suggested_fix: None,
        prohibitions: vec![],
        requirements: vec![],
    }
}

fn model_blocker() -> ReviewFinding {
    ReviewFinding {
        file: None,
        line: None,
        severity: Severity::Blocker,
        origin: FindingOrigin::Model {
            reviewer_agent_id: "rev-agent-uuid".into(),
        },
        category: "invariant".into(),
        message: "design issue".into(),
        suggested_fix: None,
        prohibitions: vec![],
        requirements: vec![],
    }
}

// ---------------------------------------------------------------------------
// is_compile_class_blocker
// ---------------------------------------------------------------------------

#[test]
fn cargo_blocker_is_compile_class() {
    assert!(
        is_compile_class_blocker(&mechanical_blocker("cargo")),
        "Mechanical Blocker with tool=cargo must be compile-class"
    );
}

#[test]
fn non_cargo_mechanical_blocker_is_not_compile_class() {
    assert!(
        !is_compile_class_blocker(&mechanical_blocker("ra-query")),
        "Mechanical Blocker with tool=ra-query is not compile-class"
    );
}

#[test]
fn model_blocker_is_not_compile_class() {
    assert!(
        !is_compile_class_blocker(&model_blocker()),
        "Model-origin Blocker must not be classified as compile-class"
    );
}

#[test]
fn mechanical_warn_is_not_compile_class() {
    let warn = ReviewFinding {
        severity: Severity::Warn,
        ..mechanical_blocker("cargo")
    };
    assert!(
        !is_compile_class_blocker(&warn),
        "Mechanical Warn (not Blocker) must not be classified as compile-class"
    );
}

// ---------------------------------------------------------------------------
// scan_trace_for_oracle_footprint — positive footprint
// ---------------------------------------------------------------------------

#[test]
fn positive_footprint_when_coder_has_zero_ra_query_calls() {
    // Trace (reversed = newest first):
    //   [reviewer Done] [reviewer Spawn] [coder Done] [coder Bash call] [coder Spawn]
    let coder_uuid = "agt_coder_001";
    let rev_uuid = "agt_rev_001";
    let reversed: Vec<(String, Event)> = vec![
        (rev_uuid.into(), make_done_event()),
        (
            rev_uuid.into(),
            make_spawn_event("reviewer-mechanical-agentry"),
        ),
        (coder_uuid.into(), make_done_event()),
        (coder_uuid.into(), make_tool_call_event("Bash")),
        (coder_uuid.into(), make_spawn_event("coder-claude-agentry")),
    ];

    let result = scan_trace_for_oracle_footprint(&reversed, "coder-claude-agentry");
    assert!(
        result.is_some(),
        "zero ra-query calls in coder window must be detected as footprint"
    );
    let surface = result.expect("result is Some — asserted above");
    assert!(
        surface.contains("mcp__ra-query__"),
        "footprint cause must name the absent surface: {surface}"
    );
}

// ---------------------------------------------------------------------------
// scan_trace_for_oracle_footprint — clear (ra-query present)
// ---------------------------------------------------------------------------

#[test]
fn clear_when_coder_invoked_ra_query_hover() {
    let coder_uuid = "agt_coder_002";
    let reversed: Vec<(String, Event)> = vec![
        (coder_uuid.into(), make_done_event()),
        (
            coder_uuid.into(),
            make_tool_call_event("mcp__ra-query__ra_query_hover"),
        ),
        (coder_uuid.into(), make_tool_call_event("Bash")),
        (coder_uuid.into(), make_spawn_event("coder-claude-agentry")),
    ];

    let result = scan_trace_for_oracle_footprint(&reversed, "coder-claude-agentry");
    assert!(
        result.is_none(),
        "ra_query_hover present in coder window must clear the footprint check"
    );
}

#[test]
fn clear_when_coder_invoked_ra_query_callers() {
    let coder_uuid = "agt_coder_003";
    let reversed: Vec<(String, Event)> = vec![
        (coder_uuid.into(), make_done_event()),
        (
            coder_uuid.into(),
            make_tool_call_event("mcp__ra-query__ra_query_callers"),
        ),
        (coder_uuid.into(), make_spawn_event("coder-claude-agentry")),
    ];

    let result = scan_trace_for_oracle_footprint(&reversed, "coder-claude-agentry");
    assert!(
        result.is_none(),
        "ra_query_callers present in coder window must clear the footprint check"
    );
}

// ---------------------------------------------------------------------------
// scan_trace_for_oracle_footprint — non-compile blocker path
// ---------------------------------------------------------------------------

#[test]
fn non_compile_blocker_does_not_trigger_detection() {
    // Detection is gated by is_compile_class_blocker in the caller;
    // verify the guard is correct so the combination is safe.
    let f = model_blocker();
    assert!(
        !is_compile_class_blocker(&f),
        "Model-origin blocker must not trigger the footprint check gate"
    );
    // Confirm scan_trace_for_oracle_footprint itself is pure and would have
    // returned a positive result if it were called — proving the gate prevents it.
    let coder_uuid = "agt_coder_004";
    let reversed: Vec<(String, Event)> = vec![
        (coder_uuid.into(), make_done_event()),
        (coder_uuid.into(), make_tool_call_event("Read")),
        (coder_uuid.into(), make_spawn_event("coder-claude-agentry")),
    ];
    let hypothetical = scan_trace_for_oracle_footprint(&reversed, "coder-claude-agentry");
    assert!(
        hypothetical.is_some(),
        "without the compile-class gate, zero ra-query would detect a footprint"
    );
}

// ---------------------------------------------------------------------------
// scan_trace_for_oracle_footprint — no spawn event (can't detect)
// ---------------------------------------------------------------------------

#[test]
fn clear_when_no_coder_spawn_event_in_slice() {
    // Trace slice too short or wrong role name — no spawn event found.
    let coder_uuid = "agt_coder_005";
    let reversed: Vec<(String, Event)> = vec![
        (coder_uuid.into(), make_done_event()),
        (coder_uuid.into(), make_tool_call_event("Bash")),
        // No spawn event for "coder-claude-agentry".
    ];

    let result = scan_trace_for_oracle_footprint(&reversed, "coder-claude-agentry");
    assert!(
        result.is_none(),
        "missing spawn event must result in clear (conservative — cannot confirm footprint)"
    );
}

// ---------------------------------------------------------------------------
// scan_trace_for_oracle_footprint — reviewer tool calls don't count
// ---------------------------------------------------------------------------

#[test]
fn reviewer_ra_query_calls_do_not_clear_coder_footprint() {
    // The reviewer (different agent_id) invoking ra-query must NOT count as
    // a coder query-surface invocation.
    let coder_uuid = "agt_coder_006";
    let rev_uuid = "agt_rev_006";
    let reversed: Vec<(String, Event)> = vec![
        (rev_uuid.into(), make_done_event()),
        (
            rev_uuid.into(),
            make_tool_call_event("mcp__ra-query__ra_query_hover"),
        ),
        (
            rev_uuid.into(),
            make_spawn_event("reviewer-mechanical-agentry"),
        ),
        (coder_uuid.into(), make_done_event()),
        (coder_uuid.into(), make_tool_call_event("Read")),
        (coder_uuid.into(), make_spawn_event("coder-claude-agentry")),
    ];

    let result = scan_trace_for_oracle_footprint(&reversed, "coder-claude-agentry");
    assert!(
        result.is_some(),
        "ra-query calls from the reviewer (different agent_id) must not clear the coder footprint"
    );
}
