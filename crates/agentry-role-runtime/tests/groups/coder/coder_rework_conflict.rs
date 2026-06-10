//! Behavior tests for the rework conflict park (#1737 R2a) and the
//! divergence-identity backstop (#1737 R2b).
//!
//! Spec: specs/concepts/recon_gate.md #### The rework papertrail,
//!       specs/concepts/recon_gate.md ## ReworkEntry.
//!
//! A `ReworkDecision` with one or more `Conflict` entries parks the brief via
//! `rework_conflict_park_decision` returning `Some(disagreements)`. An
//! all-root-cause decision proceeds (returns `None`). A mixed decision (some
//! root-cause, some conflict) parks — a round that cannot resolve every
//! finding within boundaries has no honest ship path.
//!
//! The divergence-identity backstop parks when `current` and `prior`
//! `ReworkDecision`s declare the same `divergence` string for the same
//! `finding_ordinal` — a mechanical identity signal (artifact diff on the
//! wire) that the same finding survived a full rework round with an unchanged
//! declared approach.

use agentry_role_runtime::bundle::PriorFinding;
use agentry_role_runtime::precommit_gate::{
    rework_conflict_disagreements, rework_conflict_park_decision,
    rework_divergence_identity_disagreements, rework_divergence_identity_park_decision,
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
        entries: vec![conflict_entry(0), conflict_entry(1)],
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
        entries: vec![root_cause_entry(0), root_cause_entry(1)],
    };
    let findings = vec![finding(0, "missing citation"), finding(1, "span wrong")];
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
        entries: vec![root_cause_entry(0), conflict_entry(1)],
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
    let decision = ReworkDecision {
        entries: vec![entry],
    };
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
        s.applied_form
            .contains("cannot add field without breaking the wire format"),
        "applied_form must carry the conflict reason; got: {}",
        s.applied_form
    );
    // rationale carries the cited boundary
    assert!(
        s.rationale
            .contains("verb set does not include schema changes"),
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

// ---------------------------------------------------------------------------
// Divergence-identity backstop (#1737 R2b)
// ---------------------------------------------------------------------------

fn root_cause_entry_with_divergence(ordinal: usize, divergence: &str) -> ReworkEntry {
    ReworkEntry::RootCause {
        finding_ordinal: ordinal,
        cause: "root cause X".into(),
        file: "src/lib.rs".into(),
        line_start: 1,
        line_end: 5,
        divergence: divergence.into(),
    }
}

#[test]
fn identical_divergence_parks() {
    let prior = ReworkDecision {
        entries: vec![root_cause_entry_with_divergence(0, "approach A")],
    };
    let current = ReworkDecision {
        entries: vec![root_cause_entry_with_divergence(0, "approach A")],
    };
    let findings = vec![finding(0, "blocker finding")];
    let outcome = rework_divergence_identity_park_decision(&current, &prior, &findings);
    assert!(
        outcome.is_some(),
        "identical divergence must park (return Some)"
    );
}

#[test]
fn different_divergence_proceeds() {
    let prior = ReworkDecision {
        entries: vec![root_cause_entry_with_divergence(0, "approach A")],
    };
    let current = ReworkDecision {
        entries: vec![root_cause_entry_with_divergence(0, "approach B")],
    };
    let findings = vec![finding(0, "blocker finding")];
    let outcome = rework_divergence_identity_park_decision(&current, &prior, &findings);
    assert!(
        outcome.is_none(),
        "different divergence must proceed (return None)"
    );
}

#[test]
fn first_rework_round_empty_prior_proceeds() {
    // No prior entries means nothing to compare against — backstop is inert.
    let prior = ReworkDecision { entries: vec![] };
    let current = ReworkDecision {
        entries: vec![root_cause_entry_with_divergence(0, "approach A")],
    };
    let findings = vec![finding(0, "blocker finding")];
    let outcome = rework_divergence_identity_park_decision(&current, &prior, &findings);
    assert!(
        outcome.is_none(),
        "no prior entries → no identity comparison → must proceed (backstop inert)"
    );
}

#[test]
fn divergence_identity_carries_both_entries_in_payload() {
    let prior = ReworkDecision {
        entries: vec![root_cause_entry_with_divergence(0, "same approach")],
    };
    let current = ReworkDecision {
        entries: vec![root_cause_entry_with_divergence(0, "same approach")],
    };
    let findings = vec![finding(0, "the original blocker")];
    let summaries = rework_divergence_identity_disagreements(&current, &prior, &findings);
    assert_eq!(summaries.len(), 1);
    let s = &summaries[0];
    assert_eq!(
        s.verb, "the original blocker",
        "verb carries the prior finding's message"
    );
    assert!(
        s.applied_form.contains("same approach"),
        "applied_form carries the identical divergence string; got: {}",
        s.applied_form,
    );
    assert!(
        s.rationale.contains("prior round entry"),
        "rationale carries prior round entry; got: {}",
        s.rationale,
    );
    assert!(
        s.rationale.contains("current round entry"),
        "rationale carries current round entry; got: {}",
        s.rationale,
    );
}

#[test]
fn prior_conflict_entry_not_compared_with_current_root_cause() {
    // Prior has Conflict for the ordinal — current RootCause cannot match it
    // for divergence comparison → no park.
    let prior = ReworkDecision {
        entries: vec![conflict_entry(0)],
    };
    let current = ReworkDecision {
        entries: vec![root_cause_entry_with_divergence(0, "approach A")],
    };
    let findings = vec![finding(0, "blocker")];
    let outcome = rework_divergence_identity_park_decision(&current, &prior, &findings);
    assert!(
        outcome.is_none(),
        "prior Conflict entry cannot match current RootCause divergence — must proceed"
    );
}

#[test]
fn partial_identity_parks_on_any_match() {
    // One finding has identical divergence, one has a genuinely different
    // divergence. The backstop parks on any identity hit.
    let prior = ReworkDecision {
        entries: vec![
            root_cause_entry_with_divergence(0, "approach A"),
            root_cause_entry_with_divergence(1, "approach B"),
        ],
    };
    let current = ReworkDecision {
        entries: vec![
            root_cause_entry_with_divergence(0, "approach A"), // identical → identity
            root_cause_entry_with_divergence(1, "approach C"), // changed → not identity
        ],
    };
    let findings = vec![finding(0, "f0"), finding(1, "f1")];
    let outcome = rework_divergence_identity_park_decision(&current, &prior, &findings);
    assert!(outcome.is_some(), "any identity hit must park");
    let disagreements = outcome.expect("asserted Some above");
    assert_eq!(
        disagreements.len(),
        1,
        "only ordinal 0 is identity; ordinal 1 changed"
    );
    assert_eq!(disagreements[0].verb, "f0");
}

#[test]
fn genuinely_divergent_round_proceeds() {
    // All entries have different divergence strings — genuinely different
    // approaches — the backstop does not park.
    let prior = ReworkDecision {
        entries: vec![
            root_cause_entry_with_divergence(0, "approach A"),
            root_cause_entry_with_divergence(1, "approach B"),
        ],
    };
    let current = ReworkDecision {
        entries: vec![
            root_cause_entry_with_divergence(0, "approach X"),
            root_cause_entry_with_divergence(1, "approach Y"),
        ],
    };
    let findings = vec![finding(0, "f0"), finding(1, "f1")];
    let outcome = rework_divergence_identity_park_decision(&current, &prior, &findings);
    assert!(
        outcome.is_none(),
        "all divergence strings changed → genuinely divergent round → must proceed"
    );
}
