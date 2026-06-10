//! Behavior tests for the two-lane disagreement resolution (#1741a).
//!
//! Covers:
//! - `classify_self_review_unapplied` assigns `GroundedSelfAdjudication` when
//!   `spec_ref` is present, `Park` when absent.
//! - Existing park sources (`rework_noop_disagreements`) always carry `lane: Park`.
//! - `DisagreementSummary` JSON without the `lane` field parses as `Park`
//!   (backward-compat default).
//! - Lane-1 disagreement (all `GroundedSelfAdjudication`) routes through the
//!   disagreement arm of `run_self_review` — commit and push are called —
//!   and the function returns `Err(())` (the Done event itself is on stdout,
//!   emitted by `handle_self_review_disagreement`).

use agentry_role_runtime::bundle::{parse_brief_context, PriorFinding};
use agentry_role_runtime::coder_self_retry::{CoderIo, CoderSelfRetry};
use agentry_role_runtime::git_diff::CommitDisagreementOutcome;
use agentry_role_runtime::precommit_gate::{
    classify_self_review_unapplied, rework_noop_disagreements, SelfReviewClassification,
    UnappliedVerb,
};
use orchestrator_types::lifecycle::{DisagreementLane, DisagreementSummary, SpecSliceRef};
use serde_json::json;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn stub_spec_ref() -> SpecSliceRef {
    SpecSliceRef {
        concept_doc: "agent_contract.md".to_owned(),
        heading: "DisagreementLane".to_owned(),
    }
}

fn stub_ctx() -> agentry_role_runtime::bundle::BriefContext {
    let bundle = json!({
        "brief": {
            "id": "brf_lane_test",
            "payload": {
                "base_branch": "develop",
                "issue_title": "lane test",
                "issue_body": "UPDATE foo.rs:1",
                "acceptance": "true"
            },
            "topology": { "name": "agentry-self-host-v0" }
        }
    });
    parse_brief_context(&bundle)
}

// Minimal stub for CoderIo — only commit/push methods matter here.
struct StubIo {
    stream_reply: Option<String>,
    commit_calls: u32,
    push_calls: u32,
}

impl StubIo {
    fn with_reply(reply: String) -> Self {
        Self {
            stream_reply: Some(reply),
            commit_calls: 0,
            push_calls: 0,
        }
    }
}

impl CoderIo for StubIo {
    fn run_acceptance(&mut self, _cmd: &str) -> Result<(), Vec<u8>> {
        Ok(())
    }

    fn stage_all(&mut self) -> std::io::Result<()> {
        Ok(())
    }

    fn diff_staged_against_base(&mut self, _base_branch: &str) -> String {
        String::new()
    }

    fn stream_claude(&mut self, _brief_id: &str, _tag: &str, _prompt: &str) -> Option<String> {
        self.stream_reply.take()
    }

    fn diff_working_tree_head(&mut self) -> String {
        String::new()
    }

    fn commit_disagreement(
        &mut self,
        _brief_id: &str,
        _issue_title: &str,
    ) -> Result<CommitDisagreementOutcome, String> {
        self.commit_calls += 1;
        Ok(CommitDisagreementOutcome::Committed("sha_stub".into()))
    }

    fn push_disagreement(&mut self, _brief_id: &str) -> Result<(), String> {
        self.push_calls += 1;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Test 1: spec_ref present → GroundedSelfAdjudication lane
// ---------------------------------------------------------------------------

#[test]
fn lane_1_assigned_when_spec_ref_present() {
    let unapplied = vec![UnappliedVerb {
        verb: "UPDATE foo.rs:10".into(),
        applied_form: "used a wider approach than the literal verb".into(),
        rationale: "the spec section mandates the wider form".into(),
        spec_ref: Some(stub_spec_ref()),
    }];

    let classification = classify_self_review_unapplied(&unapplied);
    match classification {
        SelfReviewClassification::Disagreement(records) => {
            assert_eq!(records.len(), 1, "one disagreement record expected");
            assert_eq!(
                records[0].lane,
                DisagreementLane::GroundedSelfAdjudication,
                "spec_ref present → GroundedSelfAdjudication"
            );
            assert_eq!(
                records[0]
                    .spec_ref
                    .as_ref()
                    .expect("spec_ref preserved")
                    .heading,
                "DisagreementLane"
            );
        }
        other => panic!("expected Disagreement variant, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// Test 2: spec_ref absent → Park lane (no citable authority)
// ---------------------------------------------------------------------------

#[test]
fn lane_2_assigned_when_spec_ref_absent() {
    let unapplied = vec![UnappliedVerb {
        verb: "UPDATE foo.rs:10".into(),
        applied_form: "approached differently".into(),
        rationale: "genuine intent ambiguity; no spec section adjudicates".into(),
        spec_ref: None,
    }];

    let classification = classify_self_review_unapplied(&unapplied);
    match classification {
        SelfReviewClassification::Disagreement(records) => {
            assert_eq!(records.len(), 1, "one disagreement record expected");
            assert_eq!(
                records[0].lane,
                DisagreementLane::Park,
                "spec_ref absent → Park (no citable authority)"
            );
        }
        other => panic!("expected Disagreement variant, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// Test 3: mixed — one lane-1 and one lane-2 verb → both lanes assigned
// ---------------------------------------------------------------------------

#[test]
fn mixed_verbs_get_correct_lanes() {
    let unapplied = vec![
        UnappliedVerb {
            verb: "UPDATE foo.rs:10".into(),
            applied_form: "realized per spec section".into(),
            rationale: "spec mandated the wider form".into(),
            spec_ref: Some(stub_spec_ref()),
        },
        UnappliedVerb {
            verb: "DELETE bar.rs:20".into(),
            applied_form: "retained the symbol instead".into(),
            rationale: "ambiguous whether retention is intended; no spec adjudicates".into(),
            spec_ref: None,
        },
    ];

    let classification = classify_self_review_unapplied(&unapplied);
    match classification {
        SelfReviewClassification::Disagreement(records) => {
            assert_eq!(records.len(), 2);
            assert_eq!(
                records[0].lane,
                DisagreementLane::GroundedSelfAdjudication,
                "first verb (spec_ref present) must be lane-1"
            );
            assert_eq!(
                records[1].lane,
                DisagreementLane::Park,
                "second verb (spec_ref absent) must be lane-2 (Park)"
            );
        }
        other => panic!("expected Disagreement variant, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// Test 4: rework_noop_disagreements always carries lane: Park
// ---------------------------------------------------------------------------

#[test]
fn rework_noop_disagreements_carry_park_lane() {
    let findings = vec![
        PriorFinding {
            message: "AC #3 not satisfied".into(),
            prohibitions: vec![],
            requirements: vec!["wire the handler".into()],
            ordinal: 0,
        },
        PriorFinding {
            message: "position-less blocker".into(),
            prohibitions: vec![],
            requirements: vec![],
            ordinal: 1,
        },
    ];

    let disagreements = rework_noop_disagreements(&findings);
    assert_eq!(disagreements.len(), 2, "one record per finding");
    for d in &disagreements {
        assert_eq!(
            d.lane,
            DisagreementLane::Park,
            "noop rework disagreements must always carry Park lane"
        );
        assert_eq!(d.spec_ref, None, "noop rework records carry no spec_ref");
    }
}

// ---------------------------------------------------------------------------
// Test 5: backward-compat serde — JSON without `lane` field parses as Park
// ---------------------------------------------------------------------------

#[test]
fn disagreement_summary_without_lane_field_parses_as_park() {
    let json_no_lane = r#"{
        "verb": "UPDATE legacy_module.rs:42",
        "applied_form": "used equivalent form",
        "rationale": "old record before lane field was introduced",
        "spec_ref": null
    }"#;

    let parsed: DisagreementSummary =
        serde_json::from_str(json_no_lane).expect("old record without lane field must parse");
    assert_eq!(
        parsed.lane,
        DisagreementLane::Park,
        "missing `lane` field must default to Park for backward compat"
    );
}

// ---------------------------------------------------------------------------
// Test 6: serde round-trip preserves GroundedSelfAdjudication lane
// ---------------------------------------------------------------------------

#[test]
fn disagreement_summary_lane_1_round_trips() {
    let original = DisagreementSummary {
        verb: "UPDATE foo.rs:10".into(),
        applied_form: "realized per spec".into(),
        rationale: "spec mandated this form".into(),
        spec_ref: Some(SpecSliceRef {
            concept_doc: "agent_contract.md".into(),
            heading: "DisagreementLane".into(),
        }),
        lane: DisagreementLane::GroundedSelfAdjudication,
    };

    let serialized = serde_json::to_string(&original).expect("serialize");
    let restored: DisagreementSummary = serde_json::from_str(&serialized).expect("deserialize");

    assert_eq!(restored.lane, DisagreementLane::GroundedSelfAdjudication);
    assert_eq!(
        restored
            .spec_ref
            .as_ref()
            .expect("spec_ref present")
            .heading,
        "DisagreementLane"
    );
}

// ---------------------------------------------------------------------------
// Test 7: lane-1 path routes through the disagreement arm of run_self_review
//         (commit and push are called; the Done event cause lives on stdout)
// ---------------------------------------------------------------------------

#[test]
fn lane_1_disagreement_json_routes_through_disagreement_arm() {
    // JSON where the single unapplied verb carries a spec_ref — this is
    // a lane-1 (GroundedSelfAdjudication) disagreement. The host
    // run_self_review should call handle_self_review_disagreement, which
    // commits and pushes the disagreement branch then emits Done(Shipped)
    // with cause self_review_lane_1 (verified on the stdout wire by
    // reviewer-mechanical; here we verify the IO side-effects only).
    let lane_1_json = r#"{"all_applied":false,"unapplied":[{"verb":"UPDATE foo.rs:1","applied_form":"realized per spec section","rationale":"spec mandated the wider form","spec_ref":{"concept_doc":"agent_contract.md","heading":"DisagreementLane"}}]}"#;

    let mut io = StubIo::with_reply(lane_1_json.to_string());
    let ctx = stub_ctx();
    let result = CoderSelfRetry::DEFAULT.run_self_review(&ctx, "", &mut io);

    assert!(
        result.is_err(),
        "lane-1 disagreement must return Err (Done event emitted inline)"
    );
    assert_eq!(
        io.commit_calls, 1,
        "commit_disagreement must be called once on the lane-1 path"
    );
    assert_eq!(
        io.push_calls, 1,
        "push_disagreement must be called once after commit on the lane-1 path"
    );
}

// ---------------------------------------------------------------------------
// Test 8: lane-2 disagreement still routes through the disagreement arm
//         (existing behavior preserved byte-for-byte)
// ---------------------------------------------------------------------------

#[test]
fn lane_2_disagreement_json_routes_through_disagreement_arm() {
    let lane_2_json = r#"{"all_applied":false,"unapplied":[{"verb":"UPDATE foo.rs:1","applied_form":"different approach","rationale":"genuine ambiguity"}]}"#;

    let mut io = StubIo::with_reply(lane_2_json.to_string());
    let ctx = stub_ctx();
    let result = CoderSelfRetry::DEFAULT.run_self_review(&ctx, "", &mut io);

    assert!(
        result.is_err(),
        "lane-2 disagreement must return Err (Done(Failed) emitted inline)"
    );
    assert_eq!(
        io.commit_calls, 1,
        "commit_disagreement must be called once on the lane-2 path"
    );
    assert_eq!(
        io.push_calls, 1,
        "push_disagreement must be called once after commit on the lane-2 path"
    );
}
