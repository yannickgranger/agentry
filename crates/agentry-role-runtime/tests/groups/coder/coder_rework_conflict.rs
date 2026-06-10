//! Behavior tests for the rework conflict park (#1737 R2a).
//!
//! Spec: specs/concepts/recon_gate.md #### The rework papertrail,
//!       specs/concepts/recon_gate.md ## ReworkEntry.
//!
//! A `ReworkDecision` with one or more `Conflict` entries parks the brief via
//! `rework_conflict_park_decision` returning `Some(disagreements)`. An
//! all-root-cause decision proceeds (returns `None`). A mixed decision (some
//! root-cause, some conflict) parks — a round that cannot resolve every
//! finding within boundaries has no honest ship path.

use agentry_role_runtime::bundle::PriorFinding;
use agentry_role_runtime::precommit_gate::{
    rework_conflict_disagreements, rework_conflict_park_decision,
};
use orchestrator_types::{ReworkDecision, ReworkEntry};

fn root_cause_entry(ordinal: usize) -> ReworkEntry {
    ReworkEntry::RootCause {
        finding_ordinal: ordinal,
        cause: "prior approach was wrong because X".into(),
        file: "src/lib.rs".into(),
        line_start: 1,
        line_end: 5,
        divergence: "this round changes the algorithm to Y".into(),
    }
}

fn conflict_entry(ordinal: usize) -> ReworkEntry {
    ReworkEntry::Conflict {
        finding_ordinal: ordinal,
        reason: "cannot add field without breaking the wire format".into(),
        cited_boundary: "verb set does not include schema changes".into(),
        cited_spec_clause: "specs/concepts/recon_gate.md ## ReworkEntry".into(),
    }
}

fn finding(ordinal: usize, msg: &str) -> PriorFinding {
    PriorFinding {
        message: msg.into(),
        prohibitions: vec!["do not touch wire format".into()],
        requirements: vec!["address the span error".into()],
        ordinal,
    }
}

// ---------------------------------------------------------------------------
// All-conflict: parks
// ---------------------------------------------------------------------------

#[test]
fn all_conflict_decision_parks() {
    let decision = ReworkDecision {
        entries: vec![
            conflict_entry(0),
            conflict_entry(1),
        ],
    };
    let findings = vec![
        finding(0, "span out of range"),
        finding(1, "wire format broken"),
    ];
    let outcome = rework_conflict_park_decision(&decision, &findings);
    assert!(
        outcome.is_some(),
        "all-conflict ReworkDecision must park (return Some)"
    );
    let disagreements = outcome.expect("asserted Some above");
    assert_eq!(
        disagreements.len(),
        2,
        "one DisagreementSummary per conflict entry"
    );
}

// ---------------------------------------------------------------------------
// All-root-cause: proceeds
// ---------------------------------------------------------------------------

#[test]
fn all_root_cause_decision_proceeds() {
    let decision = ReworkDecision {
        entries: vec![
            root_cause_entry(0),
            root_cause_entry(1),
        ],
    };
    let findings = vec![
        finding(0, "missing citation"),
        finding(1, "span wrong"),
    ];
    let outcome = rework_conflict_park_decision(&decision, &findings);
    assert!(
        outcome.is_none(),
        "all-root-cause ReworkDecision must proceed to write pass (return None)"
    );
}

// ---------------------------------------------------------------------------
// Mixed: parks
// ---------------------------------------------------------------------------

#[test]
fn mixed_decision_parks() {
    let decision = ReworkDecision {
        entries: vec![
            root_cause_entry(0),
            conflict_entry(1),
        ],
    };
    let findings = vec![
        finding(0, "citation span wrong"),
        finding(1, "needs schema change out of scope"),
    ];
    let outcome = rework_conflict_park_decision(&decision, &findings);
    assert!(
        outcome.is_some(),
        "mixed ReworkDecision (some root-cause, some conflict) must park"
    );
    let disagreements = outcome.expect("asserted Some above");
    // Only the conflict entry produces a disagreement summary.
    assert_eq!(
        disagreements.len(),
        1,
        "only conflict entries produce DisagreementSummary entries"
    );
}

// ---------------------------------------------------------------------------
// DisagreementSummary content
// ---------------------------------------------------------------------------

#[test]
fn conflict_disagreement_carries_finding_boundary_and_spec_clause() {
    let entry = conflict_entry(0);
    let decision = ReworkDecision { entries: vec![entry] };
    let findings = vec![finding(0, "span out of range blocker")];

    let summaries = rework_conflict_disagreements(&decision, &findings);
    assert_eq!(summaries.len(), 1);
    let s = &summaries[0];

    // verb carries the prior finding's message
    assert_eq!(
        s.verb, "span out of range blocker",
        "verb must carry the prior finding's message"
    );
    // applied_form carries the conflict reason
    assert!(
        s.applied_form.contains("cannot add field without breaking the wire format"),
        "applied_form must carry the conflict reason; got: {}",
        s.applied_form
    );
    // rationale carries the cited boundary
    assert!(
        s.rationale.contains("verb set does not include schema changes"),
        "rationale must carry the cited boundary; got: {}",
        s.rationale
    );
    // rationale carries the cited spec clause
    assert!(
        s.rationale
            .contains("specs/concepts/recon_gate.md ## ReworkEntry"),
        "rationale must carry the cited spec clause; got: {}",
        s.rationale
    );
    // spec_ref is None (not yet wired)
    assert_eq!(s.spec_ref, None);
}

#[test]
fn root_cause_entries_do_not_produce_disagreement_summaries() {
    let decision = ReworkDecision {
        entries: vec![root_cause_entry(0), root_cause_entry(1)],
    };
    let findings = vec![finding(0, "f0"), finding(1, "f1")];
    let summaries = rework_conflict_disagreements(&decision, &findings);
    assert!(
        summaries.is_empty(),
        "root-cause entries must not produce any DisagreementSummary"
    );
}

// ---------------------------------------------------------------------------
// Empty decision: no conflicts
// ---------------------------------------------------------------------------

#[test]
fn empty_decision_proceeds() {
    let decision = ReworkDecision { entries: vec![] };
    let findings: Vec<PriorFinding> = vec![];
    let outcome = rework_conflict_park_decision(&decision, &findings);
    assert!(
        outcome.is_none(),
        "an empty ReworkDecision has no conflict entries and must proceed"
    );
}
