//! Peer tests for `agentry_role_runtime::lesson_council::deliberate` (Slice B
//! of #601). The 3-lens heuristic council enforces unanimity: any single
//! Reject from {root_cause_analyst, anti_bias_auditor, fence_effectiveness_reviewer}
//! yields `LessonStatus::Rejected { rationale }`; 3-of-3 Accept yields
//! `LessonStatus::Accepted`. The lens functions and `LensVote` are `pub(crate)`,
//! so these tests exercise lens behavior solely through `deliberate`'s output.

use agentry_role_runtime::lesson_council::deliberate;
use orchestrator_types::lessons::{Lesson, LessonId, LessonKind};
use orchestrator_types::{now, BriefId, LessonStatus};

fn make_lesson(evidence_count: usize, proposed_fence: Option<&str>) -> Lesson {
    let evidence: Vec<BriefId> = (0..evidence_count)
        .map(|i| BriefId(format!("brf_test_{i:03}")))
        .collect();
    Lesson {
        id: LessonId("lsn_test_0001".into()),
        kind: LessonKind::RepeatedFailure,
        summary: "fixture lesson for council tests".into(),
        status: LessonStatus::Provisional,
        evidence,
        proposed_fence: proposed_fence.map(str::to_string),
        discovered_at: now(),
        superseded_by: None,
    }
}

#[test]
fn deliberate_rejects_empty_evidence() {
    let lesson = make_lesson(0, None);
    match deliberate(&lesson) {
        LessonStatus::Rejected { rationale } => {
            assert!(
                rationale.contains("empty evidence"),
                "expected root_cause_analyst rationale, got: {rationale}"
            );
        }
        other => panic!("expected Rejected, got {other:?}"),
    }
}

#[test]
fn deliberate_rejects_baseline_fence() {
    let lesson = make_lesson(3, Some("add baseline file for split-brain"));
    match deliberate(&lesson) {
        LessonStatus::Rejected { rationale } => {
            assert!(
                rationale.contains("forbidden anti-pattern") || rationale.contains("baseline"),
                "expected anti_bias rationale, got: {rationale}"
            );
        }
        other => panic!("expected Rejected, got {other:?}"),
    }
}

#[test]
fn deliberate_rejects_allowlist_fence() {
    let lesson = make_lesson(3, Some("add allowlist for clones"));
    assert!(
        matches!(deliberate(&lesson), LessonStatus::Rejected { .. }),
        "expected Rejected for allowlist fence"
    );
}

#[test]
fn deliberate_rejects_ratchet_fence() {
    let lesson = make_lesson(3, Some("introduce a ratchet baseline"));
    assert!(
        matches!(deliberate(&lesson), LessonStatus::Rejected { .. }),
        "expected Rejected for ratchet/baseline fence"
    );
}

#[test]
fn deliberate_rejects_prose_only_fence() {
    let lesson = make_lesson(3, Some("developers should be more careful"));
    match deliberate(&lesson) {
        LessonStatus::Rejected { rationale } => {
            assert!(
                rationale.contains("structural keyword") || rationale.contains("lacks structural"),
                "expected fence_effectiveness rationale, got: {rationale}"
            );
        }
        other => panic!("expected Rejected, got {other:?}"),
    }
}

#[test]
fn deliberate_accepts_no_fence() {
    let lesson = make_lesson(3, None);
    assert_eq!(deliberate(&lesson), LessonStatus::Accepted);
}

#[test]
fn deliberate_accepts_cypher_fence() {
    let lesson = make_lesson(3, Some("add cypher rule arch-ban-foo"));
    assert_eq!(deliberate(&lesson), LessonStatus::Accepted);
}

#[test]
fn deliberate_accepts_spec_section_fence() {
    let lesson = make_lesson(3, Some("add spec section ## NewConcept"));
    assert_eq!(deliberate(&lesson), LessonStatus::Accepted);
}

#[test]
fn deliberate_returns_first_dissenting_rationale() {
    // Two dissenters: root_cause_analyst (empty evidence) and anti_bias_auditor
    // (baseline). Deterministic order puts root_cause first, so its rationale
    // wins — the returned message should mention 'empty evidence', NOT 'baseline'.
    let lesson = make_lesson(0, Some("baseline"));
    match deliberate(&lesson) {
        LessonStatus::Rejected { rationale } => {
            assert!(
                rationale.contains("empty evidence"),
                "expected first-dissenter (root_cause) rationale, got: {rationale}"
            );
            assert!(
                !rationale.contains("baseline"),
                "anti_bias rationale leaked past first-dissenter rule: {rationale}"
            );
        }
        other => panic!("expected Rejected, got {other:?}"),
    }
}
