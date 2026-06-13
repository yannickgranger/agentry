//! Regression pins for the compile-class round classifier (#1954, #1977).
//!
//! `classify_compile_round` is the pure core of the detection; these tests
//! drive the behavioral scenarios without a live Redis fixture (no sleeps,
//! no hardcoded connection strings):
//!
//! 1. First compile round, zero engagement anywhere (no recon, no ra-query)
//!    → terminal footprint naming the absent surface (the true gamer).
//! 2. First compile round with write-pass ra-query → normal rework (clear).
//! 3. First compile round with RECON-pass engagement only → clear — the
//!    #1977 false-positive regression: mandatory recon (#1962) moves
//!    discovery out of the write pass, so a write window with zero queries
//!    is the EXPECTED shape of a compliant coder, not the gaming signature.
//!    The first two briefs through the combined pipeline were killed by the
//!    pre-#1977 write-window-only scan.
//! 4. Second consecutive compile-failure round → terminal per
//!    brief_retry_budget.md INV-CompileOracleTerminal, engaged or not.
//! 5. Prior round non-compile → not consecutive; engaged → clear.
//! 6. No coder spawn event → clear (cannot confirm anything).
//! 7. Reviewer agents' ra-query calls never count as coder engagement.

use orchestrator_runtime::rework_dispatch::{classify_compile_round, is_compile_class_blocker};
use orchestrator_types::{Event, EventKind, FindingOrigin, ReviewFinding, Severity};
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

/// A coder tool invocation on the REAL trace wire: the role-runner wraps each
/// `claude` stream-json line as `EventKind::Event { payload: {"claude": <line>} }`
/// (`agentry-role-runtime::emit_claude_line`), and a tool call is a `tool_use`
/// block inside an `assistant` message. The detector that reads
/// `EventKind::ToolCall` (a variant the live coder path never emits) was the
/// #1977 blind spot; these fixtures pin the production shape so the regression
/// cannot return behind a green test.
fn make_tool_call_event(tool: &str) -> Event {
    Event::new(EventKind::Event {
        payload: json!({
            "claude": {
                "type": "assistant",
                "message": {
                    "content": [
                        { "type": "tool_use", "name": tool, "input": {} }
                    ]
                }
            }
        }),
    })
}

/// A coder `Bash` tool invocation carrying `input.command` — the wire shape of a
/// `cfdb` / `graph-specs` CLI discovery call.
fn make_bash_tool_call_event(command: &str) -> Event {
    Event::new(EventKind::Event {
        payload: json!({
            "claude": {
                "type": "assistant",
                "message": {
                    "content": [
                        { "type": "tool_use", "name": "Bash", "input": { "command": command } }
                    ]
                }
            }
        }),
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

fn make_rework_message(to: &str, findings: &[ReviewFinding]) -> Event {
    Event::new(EventKind::Message {
        to: to.to_string(),
        payload: json!({
            "findings": findings,
            "rework_round": 1,
            "rework_cap": 3,
        }),
    })
}

/// A prior rework Message whose `findings` payload is structurally malformed
/// (a string where the runner emits an array of `ReviewFinding`). Models a
/// serialization regression in the rework-dispatch emitter.
fn make_rework_message_malformed_findings(to: &str) -> Event {
    Event::new(EventKind::Message {
        to: to.to_string(),
        payload: json!({
            "findings": "not-an-array",
            "rework_round": 1,
            "rework_cap": 3,
        }),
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

/// The reviewer-side fail-closed substrate blocker: `ra-query` itself could not
/// run. `FindingOrigin::Mechanical { tool: "ra-query", rule: "ra_query_unavailable" }`
/// — the reviewer's tooling broke, not the diff (#1985).
fn substrate_blocker() -> ReviewFinding {
    ReviewFinding {
        file: None,
        line: None,
        severity: Severity::Blocker,
        origin: FindingOrigin::Mechanical {
            tool: "ra-query".into(),
            rule: Some("ra_query_unavailable".into()),
        },
        category: "fence".into(),
        message: "ra-query unavailable in reviewer container — substrate must be repaired".into(),
        suggested_fix: None,
        prohibitions: vec![],
        requirements: vec![],
    }
}

const CODER: &str = "coder-claude-agentry";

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

#[test]
fn substrate_blocker_is_not_compile_class() {
    // #1985: an ra_query_unavailable substrate blocker — the reviewer's tooling
    // broke, not the diff — must NEVER be compile-class. Classifying it
    // compile-class engagement-gates a healthy brief against irrelevant coder
    // ra-query usage and terminates it as a gamer (the third footprint-family
    // false terminal: brf_work_1917_composer_qname_grounding_v5).
    assert!(
        !is_compile_class_blocker(&substrate_blocker()),
        "ra_query_unavailable substrate blocker must not be compile-class (#1985)"
    );
    // Positive control: a genuine rustc compile failure is still compile-class.
    assert!(
        is_compile_class_blocker(&mechanical_blocker("cargo")),
        "a genuine cargo compile blocker stays compile-class"
    );
}

#[test]
fn substrate_marker_is_a_registry_not_a_single_literal() {
    // #1985 / T2: is_substrate_blocker keys off the SUBSTRATE_BLOCKER_RULES
    // registry, so the marker catches the CLASS of fence fail-closed signals.
    // The registry IS the discriminant — membership, not a suffix heuristic.
    assert!(
        substrate_blocker().is_substrate_blocker(),
        "the registered ra_query_unavailable rule is substrate"
    );
    // A coder-actionable ra-query rule (callers_zero — the diff's own pub-surface
    // defect) is NOT in the registry → not substrate, stays budget-consuming.
    let callers_zero = ReviewFinding {
        origin: FindingOrigin::Mechanical {
            tool: "ra-query".into(),
            rule: Some("callers_zero".into()),
        },
        ..substrate_blocker()
    };
    assert!(
        !callers_zero.is_substrate_blocker(),
        "a coder-actionable ra-query rule (callers_zero) is NOT substrate — membership, not tool name"
    );
    // Every registered rule must classify as substrate (guards a future
    // registry addition against a predicate that forgot to consult it).
    for rule in orchestrator_types::SUBSTRATE_BLOCKER_RULES {
        let f = ReviewFinding {
            origin: FindingOrigin::Mechanical {
                tool: "ra-query".into(),
                rule: Some((*rule).to_string()),
            },
            ..substrate_blocker()
        };
        assert!(
            f.is_substrate_blocker(),
            "every SUBSTRATE_BLOCKER_RULES member must be substrate: {rule}"
        );
    }
}

#[test]
fn substrate_only_round_is_not_compile_oracle_footprint() {
    // #1985 end-to-end: a review round whose ONLY blocker is ra_query_unavailable,
    // against a coder transcript with zero mcp__ra-query__ calls in the write pass
    // (the exact v5 shape — engagement is irrelevant because it's the REVIEWER's
    // substrate that broke). Because the substrate blocker is not compile-class,
    // the dispatch gate never enters classify_compile_round, so no footprint
    // terminal fires — the round flows to normal/infra handling.
    let coder_uuid = "agt_coder_011";
    let reversed: Vec<(String, Event)> = vec![
        (coder_uuid.into(), make_done_event()),
        (coder_uuid.into(), make_tool_call_event("Bash")),
        (coder_uuid.into(), make_spawn_event(CODER)),
    ];

    // The dispatch gate's trigger predicate over the round's findings.
    let round_findings = [substrate_blocker()];
    assert!(
        !round_findings.iter().any(is_compile_class_blocker),
        "a substrate-only round must not trigger the compile-oracle footprint gate (#1985)"
    );

    // Defensive: even if classify_compile_round were reached with zero engagement
    // (the gate now prevents this for a substrate-only round), the scenario the
    // bug produced — a footprint terminal — is exactly what the gate exclusion
    // removes. With a genuine cargo blocker present, classification still runs.
    let mixed = [substrate_blocker(), mechanical_blocker("cargo")];
    assert!(
        mixed.iter().any(is_compile_class_blocker),
        "a round carrying a genuine cargo blocker alongside a substrate blocker still classifies"
    );
    // The classifier for the mixed round: zero engagement, first round → footprint
    // (the cargo blocker is a real compile failure; the substrate blocker does not
    // shield a genuine compile-oracle).
    assert!(
        classify_compile_round(&reversed, CODER).is_some(),
        "a genuine first compile round with zero engagement is still a footprint"
    );
}

// ---------------------------------------------------------------------------
// classify_compile_round — first round, zero engagement = true gamer
// ---------------------------------------------------------------------------

#[test]
fn first_round_zero_engagement_is_terminal_footprint() {
    // No recon (every ToolCall agent has a spawned event), no ra-query.
    let coder_uuid = "agt_coder_001";
    let reversed: Vec<(String, Event)> = vec![
        (coder_uuid.into(), make_done_event()),
        (coder_uuid.into(), make_tool_call_event("Bash")),
        (coder_uuid.into(), make_spawn_event(CODER)),
    ];

    let result = classify_compile_round(&reversed, CODER);
    let detail = result.expect("zero engagement anywhere must be a terminal footprint");
    assert!(
        detail.contains("mcp__ra-query__"),
        "footprint cause must name the absent surface: {detail}"
    );
}

// ---------------------------------------------------------------------------
// classify_compile_round — engagement clears the first round
// ---------------------------------------------------------------------------

#[test]
fn first_round_with_write_pass_ra_query_is_normal_rework() {
    let coder_uuid = "agt_coder_002";
    let reversed: Vec<(String, Event)> = vec![
        (coder_uuid.into(), make_done_event()),
        (
            coder_uuid.into(),
            make_tool_call_event("mcp__ra-query__ra_query_hover"),
        ),
        (coder_uuid.into(), make_tool_call_event("Bash")),
        (coder_uuid.into(), make_spawn_event(CODER)),
    ];

    assert!(
        classify_compile_round(&reversed, CODER).is_none(),
        "write-pass ra-query engagement must clear a first compile round"
    );
}

#[test]
fn first_round_with_cfdb_engagement_is_normal_rework() {
    // cfdb is one of the three discovery surfaces the coder is provisioned with
    // (recon_gate.md #### Engagement rules). It runs via Bash, so engagement is a
    // `tool_use name=Bash` whose `input.command` leads with `cfdb` — NOT an
    // mcp__ra-query__ name. A coder that grounds its change in cfdb is engaged.
    let coder_uuid = "agt_coder_cfdb";
    let reversed: Vec<(String, Event)> = vec![
        (coder_uuid.into(), make_done_event()),
        (
            coder_uuid.into(),
            make_bash_tool_call_event("cfdb query --db /tmp/cfdb 'MATCH (i:Item) RETURN i'"),
        ),
        (coder_uuid.into(), make_spawn_event(CODER)),
    ];

    assert!(
        classify_compile_round(&reversed, CODER).is_none(),
        "write-pass cfdb engagement must clear a first compile round"
    );
}

#[test]
fn first_round_with_graph_specs_engagement_is_normal_rework() {
    // graph-specs is the spec↔code discovery surface, also run via Bash. An
    // `rtk` token-proxy wrapper in front of the command must not hide it.
    let coder_uuid = "agt_coder_gs";
    let reversed: Vec<(String, Event)> = vec![
        (coder_uuid.into(), make_done_event()),
        (
            coder_uuid.into(),
            make_bash_tool_call_event("rtk graph-specs check --specs specs/concepts/ --code ."),
        ),
        (coder_uuid.into(), make_spawn_event(CODER)),
    ];

    assert!(
        classify_compile_round(&reversed, CODER).is_none(),
        "write-pass graph-specs engagement (even rtk-wrapped) must clear a first compile round"
    );
}

#[test]
fn plain_bash_command_is_not_query_surface_engagement() {
    // A non-discovery Bash command (grep) in the write pass is NOT engagement:
    // the coder must use ra-query / cfdb / graph-specs, not grep its way around
    // the API. First compile round with only a grep → terminal footprint.
    let coder_uuid = "agt_coder_grep";
    let reversed: Vec<(String, Event)> = vec![
        (coder_uuid.into(), make_done_event()),
        (
            coder_uuid.into(),
            make_bash_tool_call_event("rg 'fn build_coder_prompt' crates/"),
        ),
        (coder_uuid.into(), make_spawn_event(CODER)),
    ];

    assert!(
        classify_compile_round(&reversed, CODER).is_some(),
        "a write-pass grep is not a query surface; first compile round stays a terminal footprint"
    );
}

#[test]
fn first_round_with_recon_pass_ra_query_is_normal_rework() {
    // The #1977 false-positive regression: the recon boot suppresses its
    // spawned event, so recon ToolCalls come from a spawnless agent_id.
    // Pre-#1977 the write-window scan excluded them and killed the brief.
    let recon_uuid = "agt_recon_003"; // no spawned event for this agent
    let coder_uuid = "agt_coder_003";
    let reversed: Vec<(String, Event)> = vec![
        (coder_uuid.into(), make_done_event()),
        (coder_uuid.into(), make_tool_call_event("Bash")),
        (coder_uuid.into(), make_spawn_event(CODER)),
        (
            recon_uuid.into(),
            make_tool_call_event("mcp__ra-query__ra_query_callers"),
        ),
        (recon_uuid.into(), make_tool_call_event("Read")),
    ];

    assert!(
        classify_compile_round(&reversed, CODER).is_none(),
        "recon-pass ra-query engagement must clear a first compile round (#1977)"
    );
}

#[test]
fn first_round_with_read_only_recon_pass_is_normal_rework() {
    // A recon pass that used only Read/Grep is still a recon pass — the
    // recon-verify gate already required its written decision before the
    // write boot started, so the coder is by construction not the
    // zero-discovery gamer. Spawnless-agent ToolCalls ARE the structural
    // recon marker.
    let recon_uuid = "agt_recon_004";
    let coder_uuid = "agt_coder_004";
    let reversed: Vec<(String, Event)> = vec![
        (coder_uuid.into(), make_done_event()),
        (coder_uuid.into(), make_tool_call_event("Bash")),
        (coder_uuid.into(), make_spawn_event(CODER)),
        (recon_uuid.into(), make_tool_call_event("Read")),
        (recon_uuid.into(), make_tool_call_event("Grep")),
    ];

    assert!(
        classify_compile_round(&reversed, CODER).is_none(),
        "a read-only recon pass is engagement; first compile round stays a normal rework (#1977)"
    );
}

// ---------------------------------------------------------------------------
// classify_compile_round — second consecutive compile round is terminal
// ---------------------------------------------------------------------------

#[test]
fn second_consecutive_compile_round_is_terminal_even_when_engaged() {
    let coder_uuid = "agt_coder_005";
    let blockers = [mechanical_blocker("cargo")];
    let reversed: Vec<(String, Event)> = vec![
        (coder_uuid.into(), make_done_event()),
        (
            coder_uuid.into(),
            make_tool_call_event("mcp__ra-query__ra_query_hover"),
        ),
        // Previous round's rework dispatch carried a compile-class Blocker.
        ("daemon".into(), make_rework_message(CODER, &blockers)),
        (coder_uuid.into(), make_spawn_event(CODER)),
    ];

    let detail = classify_compile_round(&reversed, CODER)
        .expect("second consecutive compile round must be terminal (INV-CompileOracleTerminal)");
    assert!(
        detail.contains("INV-CompileOracleTerminal"),
        "terminal detail must cite the governing invariant: {detail}"
    );
}

#[test]
fn second_consecutive_without_engagement_names_the_absent_surface() {
    let coder_uuid = "agt_coder_006";
    let blockers = [mechanical_blocker("cargo")];
    let reversed: Vec<(String, Event)> = vec![
        (coder_uuid.into(), make_done_event()),
        (coder_uuid.into(), make_tool_call_event("Bash")),
        ("daemon".into(), make_rework_message(CODER, &blockers)),
        (coder_uuid.into(), make_spawn_event(CODER)),
    ];

    let detail = classify_compile_round(&reversed, CODER)
        .expect("second consecutive compile round without engagement must be terminal");
    assert!(
        detail.contains("mcp__ra-query__") && detail.contains("INV-CompileOracleTerminal"),
        "detail must carry both the invariant and the absent surface: {detail}"
    );
}

#[test]
fn prior_non_compile_round_is_not_consecutive() {
    // Previous rework carried only a Model-origin finding — this compile
    // round is the FIRST of its class; engagement present → normal rework.
    let coder_uuid = "agt_coder_007";
    let prior = [model_blocker()];
    let reversed: Vec<(String, Event)> = vec![
        (coder_uuid.into(), make_done_event()),
        (
            coder_uuid.into(),
            make_tool_call_event("mcp__ra-query__ra_query_pub_surface"),
        ),
        ("daemon".into(), make_rework_message(CODER, &prior)),
        (coder_uuid.into(), make_spawn_event(CODER)),
    ];

    assert!(
        classify_compile_round(&reversed, CODER).is_none(),
        "a prior non-compile round must not count as consecutive; engaged first compile round reworks"
    );
}

#[test]
fn malformed_prior_findings_degrade_to_non_compile_class() {
    // A serialization regression makes the prior round's findings unparseable.
    // The classifier must degrade toward NON-terminal (an unconfirmable prior
    // round cannot escalate this round to terminal): with engagement present,
    // this reads as a first compile round → normal rework, not terminal.
    let coder_uuid = "agt_coder_010";
    let reversed: Vec<(String, Event)> = vec![
        (coder_uuid.into(), make_done_event()),
        (
            coder_uuid.into(),
            make_tool_call_event("mcp__ra-query__ra_query_hover"),
        ),
        (
            "daemon".into(),
            make_rework_message_malformed_findings(CODER),
        ),
        (coder_uuid.into(), make_spawn_event(CODER)),
    ];

    assert!(
        classify_compile_round(&reversed, CODER).is_none(),
        "unparseable prior-round findings must degrade to non-compile-class (no terminal escalation)"
    );
}

// ---------------------------------------------------------------------------
// classify_compile_round — guards
// ---------------------------------------------------------------------------

#[test]
fn clear_when_no_coder_spawn_event_in_slice() {
    let coder_uuid = "agt_coder_008";
    let reversed: Vec<(String, Event)> = vec![
        (coder_uuid.into(), make_done_event()),
        (coder_uuid.into(), make_tool_call_event("Bash")),
        // No spawn event for the coder role.
    ];

    assert!(
        classify_compile_round(&reversed, CODER).is_none(),
        "missing coder spawn must result in clear (conservative — cannot confirm anything)"
    );
}

#[test]
fn reviewer_ra_query_calls_do_not_count_as_coder_engagement() {
    // The reviewer (spawned under a non-coder role) invoking ra-query must
    // NOT count as coder engagement: zero coder-side engagement + first
    // compile round = terminal footprint.
    let coder_uuid = "agt_coder_009";
    let rev_uuid = "agt_rev_009";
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
        (coder_uuid.into(), make_spawn_event(CODER)),
    ];

    let result = classify_compile_round(&reversed, CODER);
    assert!(
        result.is_some(),
        "ra-query calls from the reviewer (non-coder spawned agent) must not clear the footprint"
    );
}
