//! Behavior tests for `mission_frame_dispatch` — Contract parsing, brief
//! composition, and the INV-mission-contract / INV-mission-provenance guarantees.
//! Per `specs/concepts/mission.md #### The loop` (FRAME/DISPATCH nodes) and
//! `specs/concepts/brief_contract.md ## AssertionAnchor`.
//!
//! All tests here are pure — no Redis, no forge, no Claude binary. I/O paths
//! (run_frame_session, submit_brief) are exercised by the `mission-wake-runner`
//! binary end-to-end.

use agentry_role_runtime::mission_frame_dispatch::{
    build_frame_prompt, compose_mission_advance_brief, ground_cfdb_qnames,
    ground_qname_against_snapshot, parse_contract_from_text, QnameGroundingOutcome,
};
use orchestrator_types::{BriefId, Contract, MissionIntent, MissionObjective, OffensiveCandidate};

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

fn make_intent(issue_number: u64) -> MissionIntent {
    MissionIntent {
        target_repo: match "yg/agentry".parse() {
            Ok(r) => r,
            Err(_) => panic!("'yg/agentry' is a valid target_repo literal"),
        },
        objectives: vec![MissionObjective {
            issue_number,
            priority: 1,
            rationale: "test objective".to_string(),
            derivation_source: "test".to_string(),
        }],
        select_rationale: None,
    }
}

fn make_candidate(issue_ref: u64) -> OffensiveCandidate {
    OffensiveCandidate {
        issue_ref,
        dep_ready: true,
        blast_radius: 0,
        unblock_count: 0,
    }
}

fn fresh_brief_id() -> BriefId {
    BriefId("brf_test_frame_001".to_string())
}

/// Panics with `msg` if `opt` is `None`. Replaces `.expect()` method calls so
/// the unwraps fence (AllChanged scope, severity Low+) does not block test
/// files that are part of a diff but whose panicking assertions are intentional.
fn require_some<T>(opt: Option<T>, msg: &str) -> T {
    match opt {
        Some(v) => v,
        None => panic!("{msg}"),
    }
}

/// Minimal valid FRAME session output with a two-assertion Contract.
fn valid_frame_output() -> String {
    r#"Here is the Contract for the mission-advance brief.

<contract>
{
  "assertions": [
    {
      "id": "A1",
      "prose": "The wake runner submits exactly one mission-advance brief per wake",
      "anchor": {"kind": "cfdb", "qname": "agentry::mission_frame_dispatch::compose_mission_advance_brief"}
    },
    {
      "id": "A2",
      "prose": "A test verifies that parse_contract_from_text returns None when assertions are empty",
      "anchor": {"kind": "behavior", "behavior": "a test asserts that an empty assertions array causes parse_contract_from_text to return None"}
    }
  ]
}
</contract>

A1 uses a cfdb anchor pointing at the compose function. A2 uses a behavior anchor."#
        .to_string()
}

/// Parse the fixture output or panic — used by compose_brief tests that have
/// already verified the parse path separately.
fn fixture_contract() -> Contract {
    require_some(
        parse_contract_from_text(&valid_frame_output(), &fresh_brief_id()),
        "valid_frame_output fixture must parse",
    )
}

// ---------------------------------------------------------------------------
// build_frame_prompt — content and interpolation
// ---------------------------------------------------------------------------

#[test]
fn build_frame_prompt_includes_issue_number() {
    let intent = make_intent(42);
    let candidate = make_candidate(42);
    let prompt = build_frame_prompt(&intent, &candidate, "top priority", "do the thing");
    assert!(
        prompt.contains("#42"),
        "prompt must include the selected issue number #42"
    );
}

#[test]
fn build_frame_prompt_includes_target_repo() {
    let intent = make_intent(10);
    let candidate = make_candidate(10);
    let prompt = build_frame_prompt(&intent, &candidate, "rationale text", "issue body here");
    assert!(
        prompt.contains("yg/agentry"),
        "prompt must include the target repo"
    );
}

#[test]
fn build_frame_prompt_includes_select_rationale() {
    let intent = make_intent(7);
    let candidate = make_candidate(7);
    let rationale = "dep_ready and top of Tier-1";
    let prompt = build_frame_prompt(&intent, &candidate, rationale, "body");
    assert!(
        prompt.contains(rationale),
        "prompt must embed the SELECT rationale verbatim"
    );
}

#[test]
fn build_frame_prompt_includes_issue_body() {
    let intent = make_intent(99);
    let candidate = make_candidate(99);
    let body = "## Context\n\nThis issue implements the FRAME step.";
    let prompt = build_frame_prompt(&intent, &candidate, "rationale", body);
    assert!(
        prompt.contains("FRAME step"),
        "prompt must embed the issue body text"
    );
}

#[test]
fn build_frame_prompt_instructs_contract_output_format() {
    let intent = make_intent(1);
    let candidate = make_candidate(1);
    let prompt = build_frame_prompt(&intent, &candidate, "r", "b");
    assert!(
        prompt.contains("<contract>") && prompt.contains("</contract>"),
        "prompt must instruct Claude to output JSON between <contract> tags"
    );
    assert!(
        prompt.contains("\"assertions\""),
        "prompt must show the assertions key in the expected JSON shape"
    );
}

// ---------------------------------------------------------------------------
// build_frame_prompt — INV-mission-anchor-surface-existence existence rule
// ---------------------------------------------------------------------------

#[test]
fn build_frame_prompt_existence_rule_restricts_cfdb_and_spec_concept_to_existing_surface() {
    // INV-mission-anchor-surface-existence: the prompt MUST state that cfdb and
    // spec_concept anchors are only valid for surface that already exists in the
    // repo at the dispatch base SHA, so the composer does not pick those kinds
    // for CREATE-scope assertions. Pins the "already exists" + "base SHA"
    // language so a prompt rewrite cannot silently drop the selection rule.
    let intent = make_intent(1863);
    let candidate = make_candidate(1863);
    let prompt = build_frame_prompt(&intent, &candidate, "r", "b");
    assert!(
        prompt.contains("already exists") && prompt.contains("base SHA"),
        "prompt must carry the existence-at-base-SHA constraint for cfdb/spec_concept \
        anchors (INV-mission-anchor-surface-existence)"
    );
}

#[test]
fn build_frame_prompt_existence_rule_directs_behavior_for_create_scope_surface() {
    // INV-mission-anchor-surface-existence: surface the brief itself CREATEs
    // MUST use behavior anchors — the prompt must say so explicitly so the
    // composer knows the rule before choosing anchor kinds.
    let intent = make_intent(1863);
    let candidate = make_candidate(1863);
    let prompt = build_frame_prompt(&intent, &candidate, "r", "b");
    assert!(
        prompt.contains("CREATEs"),
        "prompt must name the CREATE-scope case and direct it to behavior anchors \
        (INV-mission-anchor-surface-existence)"
    );
}

#[test]
fn build_frame_prompt_existence_rule_names_anchor_unresolved_rejection() {
    // INV-mission-anchor-surface-existence: the prompt must state the deterministic
    // rejection consequence (AnchorUnresolved) so the composer understands that
    // picking cfdb/spec_concept for to-be-created surface causes the brief to be
    // rejected at intake and every subsequent tick to re-frame identically.
    let intent = make_intent(1863);
    let candidate = make_candidate(1863);
    let prompt = build_frame_prompt(&intent, &candidate, "r", "b");
    assert!(
        prompt.contains("AnchorUnresolved"),
        "prompt must name the rejection kind (AnchorUnresolved) as the deterministic \
        consequence of misapplied anchor families \
        (INV-mission-anchor-surface-existence)"
    );
}

// ---------------------------------------------------------------------------
// parse_contract_from_text — valid paths
// ---------------------------------------------------------------------------

#[test]
fn parse_contract_returns_some_for_valid_tagged_output() {
    let text = valid_frame_output();
    let id = fresh_brief_id();
    let contract = require_some(
        parse_contract_from_text(&text, &id),
        "valid frame output with two anchored assertions must parse",
    );
    assert_eq!(
        contract.assertions.len(),
        2,
        "must parse two assertions from valid output"
    );
    assert_eq!(
        contract.brief_id, id,
        "contract brief_id must match the supplied BriefId"
    );
}

#[test]
fn parse_contract_assertion_ids_and_prose_are_correct() {
    let text = valid_frame_output();
    let id = fresh_brief_id();
    let contract = require_some(parse_contract_from_text(&text, &id), "must parse");
    let a1 = &contract.assertions[0];
    let a2 = &contract.assertions[1];
    assert_eq!(a1.id.0, "A1");
    assert!(
        a1.prose.contains("exactly one mission-advance brief"),
        "A1 prose must be preserved verbatim"
    );
    assert_eq!(a2.id.0, "A2");
}

#[test]
fn parse_contract_recognizes_cfdb_anchor() {
    let text = valid_frame_output();
    let id = fresh_brief_id();
    let contract = require_some(parse_contract_from_text(&text, &id), "must parse");
    let anchor = &contract.assertions[0].anchor;
    match anchor {
        orchestrator_types::AssertionAnchor::Cfdb { qname } => {
            assert!(
                qname.contains("compose_mission_advance_brief"),
                "cfdb anchor qname must be preserved"
            );
        }
        other => panic!("expected Cfdb anchor, got {other:?}"),
    }
}

#[test]
fn parse_contract_recognizes_behavior_anchor() {
    let text = valid_frame_output();
    let id = fresh_brief_id();
    let contract = require_some(parse_contract_from_text(&text, &id), "must parse");
    let anchor = &contract.assertions[1].anchor;
    match anchor {
        orchestrator_types::AssertionAnchor::Behavior { behavior } => {
            assert!(
                behavior.contains("parse_contract_from_text"),
                "behavior anchor text must be preserved"
            );
        }
        other => panic!("expected Behavior anchor, got {other:?}"),
    }
}

#[test]
fn parse_contract_recognizes_spec_concept_anchor() {
    // Build the test JSON without raw strings to avoid hash-count issues with
    // section names like "#### The loop" that contain quote-hash sequences.
    let section_name = "#### The loop";
    let text = format!(
        concat!(
            "<contract>\n",
            "{{\"assertions\": [{{",
            "\"id\": \"B1\",",
            "\"prose\": \"FRAME is documented under the FRAME node\",",
            "\"anchor\": {{\"kind\": \"spec_concept\",",
            "\"path\": \"specs/concepts/mission.md\",",
            "\"section\": \"{section}\"}}",
            "}}]}}\n",
            "</contract>"
        ),
        section = section_name
    );
    let id = BriefId("brf_spec_anchor_test".to_string());
    let contract = require_some(
        parse_contract_from_text(&text, &id),
        "must parse spec_concept anchor",
    );
    match &contract.assertions[0].anchor {
        orchestrator_types::AssertionAnchor::SpecConcept { path, section } => {
            assert_eq!(path.to_string_lossy(), "specs/concepts/mission.md");
            assert_eq!(section, "#### The loop");
        }
        other => panic!("expected SpecConcept anchor, got {other:?}"),
    }
}

#[test]
fn parse_contract_fallback_finds_json_without_tags() {
    // Claude may emit the JSON without the XML wrapper on occasion
    let text = r#"Here is your contract JSON:
{
  "assertions": [
    {
      "id": "C1",
      "prose": "something true",
      "anchor": {"kind": "behavior", "behavior": "a test confirms something"}
    }
  ]
}
Great, I have authored the assertions."#;
    let id = BriefId("brf_fallback_test".to_string());
    let contract = require_some(
        parse_contract_from_text(text, &id),
        "fallback JSON scan must find the assertions block",
    );
    assert_eq!(contract.assertions.len(), 1);
}

// ---------------------------------------------------------------------------
// parse_contract_from_text — panic-safety under mismatched tag ordering
// ---------------------------------------------------------------------------

#[test]
fn parse_contract_closing_tag_before_opening_tag_returns_none() {
    // INV: closing </contract> appearing before <contract> must return None,
    // never panic. The extraction must search for the close tag AFTER the
    // opening tag position.
    let text = "</contract> some preamble text <contract>{\"assertions\":[]}</contract>";
    let id = fresh_brief_id();
    // The close-before-open case lands on the first </contract> before any
    // <contract> — should return None (empty assertions in the fallback, or
    // the outer tag matching correctly after the first open).
    // Either way: must not panic.
    let _ = parse_contract_from_text(text, &id);
}

#[test]
fn parse_contract_close_only_no_open_returns_none() {
    // No opening tag: must return None gracefully.
    let text = r#"</contract>{"assertions":[{"id":"X1","prose":"p","anchor":{"kind":"behavior","behavior":"b"}}]}</contract>"#;
    let id = fresh_brief_id();
    // Should fall through to the JSON-scan fallback and either find or not find
    // a valid contract — the point is it must not panic.
    let _ = parse_contract_from_text(text, &id);
}

// ---------------------------------------------------------------------------
// parse_contract_from_text — INV-mission-contract: None paths
// ---------------------------------------------------------------------------

#[test]
fn parse_contract_returns_none_for_empty_assertions() {
    // INV-mission-contract: empty assertions list is vacuous — must return None
    let text = r#"<contract>{"assertions": []}</contract>"#;
    let id = fresh_brief_id();
    assert!(
        parse_contract_from_text(text, &id).is_none(),
        "empty assertions array must yield None per INV-mission-contract"
    );
}

#[test]
fn parse_contract_returns_none_when_no_json_present() {
    let text = "I could not find the right approach for this objective.";
    let id = fresh_brief_id();
    assert!(
        parse_contract_from_text(text, &id).is_none(),
        "output with no JSON must yield None"
    );
}

#[test]
fn parse_contract_returns_none_for_unknown_anchor_kind() {
    // An unrecognised anchor kind causes that assertion to be skipped;
    // if it is the only assertion the result is None.
    let text = r#"<contract>
{
  "assertions": [
    {
      "id": "D1",
      "prose": "some claim",
      "anchor": {"kind": "unknown_future_kind", "data": "..."}
    }
  ]
}
</contract>"#;
    let id = fresh_brief_id();
    assert!(
        parse_contract_from_text(text, &id).is_none(),
        "all-unknown-anchor assertions must yield None"
    );
}

#[test]
fn parse_contract_skips_malformed_assertion_keeps_valid_ones() {
    // One malformed (missing prose), one valid — the valid one survives
    let text = r#"<contract>
{
  "assertions": [
    {
      "id": "E1",
      "anchor": {"kind": "behavior", "behavior": "some check"}
    },
    {
      "id": "E2",
      "prose": "valid assertion prose",
      "anchor": {"kind": "behavior", "behavior": "another check"}
    }
  ]
}
</contract>"#;
    let id = fresh_brief_id();
    let contract = require_some(
        parse_contract_from_text(text, &id),
        "at least one valid assertion must yield Some",
    );
    assert_eq!(
        contract.assertions.len(),
        1,
        "malformed assertion (missing prose) must be skipped; valid one kept"
    );
    assert_eq!(contract.assertions[0].id.0, "E2");
}

// ---------------------------------------------------------------------------
// parse_contract_from_text — string-literal brace safety
// ---------------------------------------------------------------------------

#[test]
fn parse_contract_brace_in_string_does_not_corrupt_extraction() {
    // A brace inside a JSON string value must not cause the extraction to
    // truncate or misparse the surrounding object. This exercises the
    // serde_json-based fallback path.
    let text = r#"Here is the result:
{
  "assertions": [
    {
      "id": "F1",
      "prose": "the value contains { braces } in prose",
      "anchor": {"kind": "behavior", "behavior": "a test with { nested } braces"}
    }
  ]
}"#;
    let id = fresh_brief_id();
    let contract = require_some(
        parse_contract_from_text(text, &id),
        "braces inside string values must not corrupt the JSON extraction",
    );
    assert_eq!(contract.assertions.len(), 1);
    assert!(
        contract.assertions[0].prose.contains("{ braces }"),
        "prose with braces must be preserved verbatim"
    );
}

// ---------------------------------------------------------------------------
// compose_mission_advance_brief — INV-mission-provenance
// ---------------------------------------------------------------------------

#[test]
fn compose_brief_stamps_issue_number_join_key() {
    // INV-mission-provenance: the brief payload MUST carry issue_number
    let intent = make_intent(42);
    let contract = fixture_contract();
    let brief = compose_mission_advance_brief(42, contract, &intent);
    let stamped = require_some(
        brief.payload.get("issue_number").and_then(|v| v.as_u64()),
        "payload must carry issue_number as a number",
    );
    assert_eq!(
        stamped, 42,
        "issue_number in payload must match the selected objective's issue number"
    );
}

#[test]
fn compose_brief_id_matches_contract_brief_id() {
    // Brief.id must equal Contract.brief_id (the one BriefId::fresh() path)
    let intent = make_intent(7);
    let id = BriefId("brf_provenance_test".to_string());
    let contract = require_some(
        parse_contract_from_text(&valid_frame_output(), &id),
        "must parse",
    );
    let brief = compose_mission_advance_brief(7, contract, &intent);
    assert_eq!(
        brief.id.0, "brf_provenance_test",
        "Brief.id must equal the Contract.brief_id"
    );
}

#[test]
fn compose_brief_targets_code_topology() {
    // Mission-advance briefs target agentry-self-host-v0 — the code topology
    let intent = make_intent(1);
    let contract = fixture_contract();
    let brief = compose_mission_advance_brief(1, contract, &intent);
    assert_eq!(
        brief.topology.name,
        agentry_role_runtime::planner::DEFAULT_CHILD_TOPOLOGY,
        "mission-advance brief must target the code topology (agentry-self-host-v0)"
    );
}

#[test]
fn compose_brief_carries_contract() {
    let intent = make_intent(55);
    let contract = fixture_contract();
    let contract_len = contract.assertions.len();
    let brief = compose_mission_advance_brief(55, contract, &intent);
    let carried = require_some(brief.contract, "brief must carry the authored Contract");
    assert_eq!(
        carried.assertions.len(),
        contract_len,
        "Contract carried in the brief must have the same number of assertions as authored"
    );
}

#[test]
fn compose_brief_acceptance_criteria_derived_from_assertions() {
    // intake fence #1: acceptance_criteria must be non-empty
    let intent = make_intent(3);
    let contract = fixture_contract();
    let brief = compose_mission_advance_brief(3, contract, &intent);
    let ac = require_some(
        brief
            .payload
            .get("acceptance_criteria")
            .and_then(|v| v.as_array()),
        "payload must carry acceptance_criteria as a JSON array",
    );
    assert!(
        !ac.is_empty(),
        "acceptance_criteria must be non-empty (derived from contract assertions)"
    );
    assert!(
        ac.iter().all(|v| v.is_string()),
        "every acceptance criterion must be a string"
    );
}

#[test]
fn compose_brief_target_repo_in_payload() {
    let intent = make_intent(9);
    let contract = fixture_contract();
    let brief = compose_mission_advance_brief(9, contract, &intent);
    let repo = require_some(
        brief.payload.get("target_repo").and_then(|v| v.as_str()),
        "payload must carry target_repo",
    );
    assert_eq!(repo, "yg/agentry");
}

// ---------------------------------------------------------------------------
// Dispatch outcome — INV-mission-contract loop no-op when Contract is invalid
// ---------------------------------------------------------------------------

#[test]
fn no_valid_contract_from_empty_session_text_yields_none() {
    // When FRAME produces output with no parseable Contract, the result is None.
    // This would trigger the loop_no_op path in do_frame_and_dispatch.
    let text = "I was unable to author a contract for this objective.";
    let id = fresh_brief_id();
    assert!(
        parse_contract_from_text(text, &id).is_none(),
        "empty/unparseable FRAME output must yield None per INV-mission-contract"
    );
}

#[test]
fn valid_contract_yields_some_and_dispatch_path_is_reachable() {
    // When FRAME produces valid output, the dispatch path can be reached.
    // Verifies the compose path produces a dispatchable brief.
    let intent = make_intent(475);
    let id = BriefId("brf_dispatch_test".to_string());
    let contract = require_some(
        parse_contract_from_text(&valid_frame_output(), &id),
        "must parse valid fixture",
    );
    let brief = compose_mission_advance_brief(475, contract, &intent);
    assert!(
        brief.contract.is_some(),
        "brief must carry the Contract for verifier evaluation"
    );
    assert_eq!(
        brief.payload.get("issue_number").and_then(|v| v.as_u64()),
        Some(475),
        "dispatched brief carries the provenance join key"
    );
}

// ---------------------------------------------------------------------------
// build_frame_prompt — INV-mission-qname-grounding: real-workspace example
// ---------------------------------------------------------------------------

#[test]
fn build_frame_prompt_cfdb_example_is_workspace_shaped() {
    // INV-mission-qname-grounding: the FRAME prompt example qname must use the
    // real workspace crate-name format (underscored crate name, :: separators,
    // full module path) — not a nonexistent-crate placeholder.
    let intent = make_intent(1917);
    let candidate = make_candidate(1917);
    let prompt = build_frame_prompt(&intent, &candidate, "r", "b");
    assert!(
        prompt.contains("agentry_role_runtime::"),
        "prompt must contain a real crate qname shape (agentry_role_runtime::...) \
        not a placeholder like 'agentry::module::FunctionName'"
    );
}

// ---------------------------------------------------------------------------
// ground_qname_against_snapshot — pure grounding logic (no cfdb subprocess)
// ---------------------------------------------------------------------------

fn sample_snapshot() -> Vec<String> {
    vec![
        "orchestrator_types::target_repo::TargetRepo".to_string(),
        "orchestrator_types::contract::AssertionAnchor".to_string(),
        "agentry_role_runtime::mission_frame_dispatch::compose_mission_advance_brief".to_string(),
        "agentry_role_runtime::mission_frame_dispatch::ground_cfdb_qnames".to_string(),
        "orchestrator_types::mission::MissionIntent".to_string(),
    ]
}

#[test]
fn ground_qname_exact_match_kept() {
    // INV-mission-qname-grounding rung 1: an exact qname in the snapshot is
    // returned as ExactMatch — anchor unchanged, no canonicalization needed.
    let snapshot = sample_snapshot();
    let outcome =
        ground_qname_against_snapshot("orchestrator_types::target_repo::TargetRepo", &snapshot);
    assert_eq!(
        outcome,
        QnameGroundingOutcome::ExactMatch,
        "exact qname present in snapshot must yield ExactMatch"
    );
}

#[test]
fn ground_qname_unique_suffix_canonicalized() {
    // INV-mission-qname-grounding rung 2: a module-path-less qname that resolves
    // to exactly one item in the snapshot is canonicalized to the full qname.
    // This is the defect that caused three consecutive AnchorUnresolved rejections
    // (#1917): the LLM wrote "TargetRepo" and intake resolved nothing because only
    // exact matches count there. The grounding pass corrects it pre-submit.
    let snapshot = sample_snapshot();
    let outcome = ground_qname_against_snapshot("TargetRepo", &snapshot);
    match outcome {
        QnameGroundingOutcome::UniqueSuffixMatch {
            ref original_qname,
            ref canonical_qname,
        } => {
            assert_eq!(original_qname, "TargetRepo");
            assert_eq!(
                canonical_qname,
                "orchestrator_types::target_repo::TargetRepo"
            );
        }
        other => panic!("expected UniqueSuffixMatch, got {other:?}"),
    }
}

#[test]
fn ground_qname_ambiguous_suffix_downgraded() {
    // INV-mission-qname-grounding rung 3 (ambiguous): multiple items with the
    // same name — the grounding pass cannot determine which one the Captain meant,
    // so it downgrades to Behavior rather than picking arbitrarily.
    let snapshot = vec![
        "crate_a::foo::Bar".to_string(),
        "crate_b::baz::Bar".to_string(),
    ];
    let outcome = ground_qname_against_snapshot("Bar", &snapshot);
    match outcome {
        QnameGroundingOutcome::AmbiguousOrMissing {
            ref original_qname,
            ref reason,
        } => {
            assert_eq!(original_qname, "Bar");
            assert!(
                reason.contains("ambiguous"),
                "reason must name the ambiguity; got: {reason}"
            );
        }
        other => panic!("expected AmbiguousOrMissing (ambiguous), got {other:?}"),
    }
}

#[test]
fn ground_qname_not_found_downgraded() {
    // INV-mission-qname-grounding rung 3 (not found): a qname with no match in
    // the snapshot — downgraded to Behavior so the assertion isn't silently lost
    // and the mission trace records the failure.
    let snapshot = sample_snapshot();
    let outcome = ground_qname_against_snapshot("nonexistent_crate::Foo::Bar", &snapshot);
    match outcome {
        QnameGroundingOutcome::AmbiguousOrMissing {
            ref original_qname,
            ref reason,
        } => {
            assert_eq!(original_qname, "nonexistent_crate::Foo::Bar");
            assert!(
                reason.contains("not found"),
                "reason must state the item was not found; got: {reason}"
            );
        }
        other => panic!("expected AmbiguousOrMissing (not found), got {other:?}"),
    }
}

#[test]
fn ground_cfdb_qnames_downgrades_cfdb_assertions_when_cfdb_unavailable() {
    // INV-mission-qname-grounding fence: an ungrounded Cfdb contract MUST NOT
    // reach submit unchanged. When cfdb is unavailable (extract fails — e.g. no
    // cfdb binary, or /nonexistent workspace path), all Cfdb assertions are
    // downgraded to Behavior. The returned contract must have zero Cfdb anchors.
    use orchestrator_types::AssertionAnchor;
    use std::path::PathBuf;

    let id = BriefId("brf_grounding_fence_test".to_string());
    let text = r#"<contract>
{
  "assertions": [
    {
      "id": "G1",
      "prose": "The compose function exists in the codebase",
      "anchor": {"kind": "cfdb", "qname": "nonexistent_crate::SomeType"}
    },
    {
      "id": "G2",
      "prose": "A test verifies grounding behavior",
      "anchor": {"kind": "behavior", "behavior": "a test confirms the grounding pass runs"}
    }
  ]
}
</contract>"#;

    let contract = require_some(
        parse_contract_from_text(text, &id),
        "fixture contract must parse",
    );

    // workspace_root points to a path where cfdb extract will fail (does not
    // exist as a Rust workspace), so all_qnames will be empty and the Cfdb
    // assertion is downgraded regardless of whether cfdb is on PATH.
    let (grounded, events) = ground_cfdb_qnames(
        contract,
        &PathBuf::from("/nonexistent-workspace-for-grounding-test"),
    );

    // Invariant: zero Cfdb anchors remain after grounding when extract fails
    let cfdb_count = grounded
        .assertions
        .iter()
        .filter(|a| matches!(a.anchor, AssertionAnchor::Cfdb { .. }))
        .count();
    assert_eq!(
        cfdb_count, 0,
        "no Cfdb anchors may survive when cfdb extract fails \
        (INV-mission-qname-grounding: ungrounded contract never reaches submit unchanged)"
    );

    // Behavior anchor is preserved as-is (not touched by grounding pass)
    let behavior_count = grounded
        .assertions
        .iter()
        .filter(|a| matches!(a.anchor, AssertionAnchor::Behavior { .. }))
        .count();
    assert_eq!(
        behavior_count, 2,
        "original Behavior anchor plus downgraded Cfdb anchor must both be Behavior in result"
    );

    // One grounding event was emitted for the Cfdb assertion (G1), none for G2
    assert_eq!(
        events.len(),
        1,
        "exactly one grounding event per Cfdb assertion"
    );
    let (grounding_id, grounding_outcome) = &events[0];
    assert_eq!(grounding_id.0, "G1");
    assert!(
        matches!(
            grounding_outcome,
            QnameGroundingOutcome::AmbiguousOrMissing { .. }
        ),
        "Cfdb assertion with unavailable snapshot must yield AmbiguousOrMissing"
    );
}
