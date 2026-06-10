//! Tests for `classify_self_review_unapplied` — the pure helper the coder
//! runner uses to decide whether an `all_applied=false` self-review reply is
//! a deliberate disagreement (route to `AwaitingCaptainDecision` via
//! `BriefEvent::CoderDisagreed`) or a bare failure (current
//! `self_review_unapplied` Failed path).

use agentry_role_runtime::bundle::PriorFinding;
use agentry_role_runtime::precommit_gate::{
    classify_self_review_unapplied, rework_noop_disagreements, SelfReviewClassification,
    UnappliedVerb,
};

#[test]
fn self_review_with_all_applied_forms_emits_disagreed() {
    let unapplied = vec![
        UnappliedVerb {
            verb: "UPDATE foo.rs:10".into(),
            applied_form: "UPDATE foo.rs:10 (with extra context)".into(),
            rationale: "literal verb context too narrow; widened to capture the surrounding fn"
                .into(),
            spec_ref: None,
        },
        UnappliedVerb {
            verb: "DELETE bar.rs:42".into(),
            applied_form: "REPLACE bar.rs:42 with safer guard".into(),
            rationale: "deletion would leave the call site unguarded; replaced instead".into(),
            spec_ref: None,
        },
    ];

    let classification = classify_self_review_unapplied(&unapplied);
    match classification {
        SelfReviewClassification::Disagreement(d) => {
            assert_eq!(d.len(), 2);
            assert_eq!(d[0].verb, "UPDATE foo.rs:10");
            assert_eq!(d[0].applied_form, "UPDATE foo.rs:10 (with extra context)");
            assert!(d[0].rationale.starts_with("literal verb context"));
            assert_eq!(d[1].verb, "DELETE bar.rs:42");
            assert_eq!(d[1].applied_form, "REPLACE bar.rs:42 with safer guard");
        }
        other => {
            panic!("expected Disagreement (every entry has applied_form+rationale), got {other:?}")
        }
    }
}

#[test]
fn self_review_with_one_bare_unapplied_emits_failed() {
    let unapplied = vec![
        UnappliedVerb {
            verb: "UPDATE foo.rs:10".into(),
            applied_form: "UPDATE foo.rs:10 (with extra context)".into(),
            rationale: "literal verb context too narrow".into(),
            spec_ref: None,
        },
        UnappliedVerb {
            verb: "DELETE bar.rs:42".into(),
            applied_form: String::new(),
            rationale: "couldn't find the symbol".into(),
            spec_ref: None,
        },
    ];

    let classification = classify_self_review_unapplied(&unapplied);
    assert_eq!(classification, SelfReviewClassification::BareFailure);
}

#[test]
fn self_review_with_empty_rationale_is_bare_failure() {
    let unapplied = vec![UnappliedVerb {
        verb: "UPDATE foo.rs:10".into(),
        applied_form: "something".into(),
        rationale: String::new(),
        spec_ref: None,
    }];

    let classification = classify_self_review_unapplied(&unapplied);
    assert_eq!(classification, SelfReviewClassification::BareFailure);
}

#[test]
fn self_review_with_empty_unapplied_is_bare_failure() {
    let unapplied: Vec<UnappliedVerb> = Vec::new();
    let classification = classify_self_review_unapplied(&unapplied);
    assert_eq!(classification, SelfReviewClassification::BareFailure);
}

// --- rework_noop_disagreements (#1661): no-op rework against blocker findings
//     is a coder<->verifier disagreement to park, not a Shipped that re-loops. ---

#[test]
fn noop_rework_with_findings_parks_one_disagreement_per_finding() {
    let findings = vec![
        PriorFinding {
            message: "AC #3 not satisfied".into(),
            prohibitions: vec![],
            requirements: vec!["wire the handler".into()],
            ordinal: 0,
        },
        PriorFinding {
            message: "position-less model blocker".into(),
            prohibitions: vec![],
            requirements: vec![],
            ordinal: 1,
        },
    ];
    let disagreements = rework_noop_disagreements(&findings);
    assert_eq!(
        disagreements.len(),
        2,
        "one disagreement per blocker finding"
    );
    assert_eq!(disagreements[0].verb, "AC #3 not satisfied");
    assert_eq!(disagreements[1].verb, "position-less model blocker");
    // The disagreement records that the coder made no change (the loop-breaking
    // signal), so the captain can adjudicate accept/reject.
    assert!(disagreements[0].applied_form.contains("no change"));
    assert!(!disagreements[0].rationale.is_empty());
    assert_eq!(disagreements[0].spec_ref, None);
}

#[test]
fn noop_rework_with_no_findings_is_not_a_disagreement() {
    // A first-attempt no-op (no prior blocker findings) is a legitimate ship,
    // not a disagreement — the runner keeps emitting Shipped for this case.
    let findings: Vec<PriorFinding> = Vec::new();
    assert!(rework_noop_disagreements(&findings).is_empty());
}
