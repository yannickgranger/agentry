//! Peer tests for `agentry_role_runtime::fence_proposer::propose_fence`
//! (Slice A of #602). The internal helpers (`AntiBiasPattern`,
//! `anti_bias_matches`, `draft_candidate`) are `pub(crate)`, so the tests
//! exercise behavior solely through `propose_fence`'s `Option<String>`
//! output against various `Lesson` fixtures.

use agentry_role_runtime::fence_proposer::propose_fence;
use orchestrator_types::lessons::{Lesson, LessonId, LessonKind};
use orchestrator_types::{now, BriefId, LessonStatus};

fn make_lesson(kind: LessonKind, summary: &str) -> Lesson {
    Lesson {
        id: LessonId("lsn_test_0001".into()),
        kind,
        summary: summary.to_string(),
        status: LessonStatus::Accepted,
        evidence: vec![BriefId("brf_test_001".into())],
        proposed_fence: None,
        discovered_at: now(),
        superseded_by: None,
    }
}

#[test]
fn propose_fence_returns_none_for_timeout_lesson() {
    let lesson = make_lesson(
        LessonKind::RepeatedFailure,
        "redis thrash on timeout boundary",
    );
    assert_eq!(
        propose_fence(&lesson),
        None,
        "timeout-bump candidate must be caught by TimeoutIncrease anti-bias pattern"
    );
}

#[test]
fn propose_fence_returns_cypher_for_non_timeout_repeated_failure() {
    let lesson = make_lesson(LessonKind::RepeatedFailure, "split-brain on user_id");
    let out = propose_fence(&lesson).expect("non-timeout repeated failure should yield a fence");
    assert!(
        out.contains("cypher rule"),
        "expected 'cypher rule' in fence, got: {out}"
    );
}

#[test]
fn propose_fence_returns_spec_for_doctrine_gap() {
    let lesson = make_lesson(
        LessonKind::DoctrineGap,
        "no spec covers the AntiBiasPattern bounded context",
    );
    let out = propose_fence(&lesson).expect("DoctrineGap should yield a fence");
    assert!(
        out.contains("specs/concepts"),
        "expected 'specs/concepts' in fence, got: {out}"
    );
}

#[test]
fn propose_fence_returns_validator_for_fence_gap() {
    let lesson = make_lesson(LessonKind::FenceGap, "no lint catches the leaked secret");
    let out = propose_fence(&lesson).expect("FenceGap should yield a fence");
    assert!(
        out.contains("lint") || out.contains("validator"),
        "expected 'lint' or 'validator' in fence, got: {out}"
    );
}

#[test]
fn propose_fence_returns_merge_for_split_brain() {
    let lesson = make_lesson(
        LessonKind::SplitBrain,
        "EventVerdict redefined in two specs",
    );
    let out = propose_fence(&lesson).expect("SplitBrain should yield a fence");
    assert!(
        out.contains("merge") || out.contains("delegate"),
        "expected 'merge' or 'delegate' in fence, got: {out}"
    );
}

#[test]
fn propose_fence_returns_spec_update_for_drift() {
    let lesson = make_lesson(
        LessonKind::DriftFromSpec,
        "code diverges from dreaming.md prose on cluster window",
    );
    let out = propose_fence(&lesson).expect("DriftFromSpec should yield a fence");
    assert!(
        out.contains("update"),
        "expected 'update' in fence, got: {out}"
    );
}

#[test]
fn propose_fence_returns_refactor_for_boy_scout() {
    let lesson = make_lesson(
        LessonKind::BoyScoutDebt,
        "audit flagged duplication across post_mortem_clusterer.rs",
    );
    let out = propose_fence(&lesson).expect("BoyScoutDebt should yield a fence");
    assert!(
        out.contains("refactor") || out.contains("extract"),
        "expected 'refactor' or 'extract' in fence, got: {out}"
    );
}

/// Regression: a Lesson summary with a multi-byte char straddling the
/// 80-byte truncation boundary used to panic via raw byte slicing.
/// Constructs a 79-ASCII-byte prefix + '—' (3-byte em-dash, occupies
/// bytes 79..82), driving `truncate_chars` to pick a char-safe
/// boundary ≤ 80 instead of slicing mid-scalar.
#[test]
fn propose_fence_handles_multibyte_char_straddling_byte_80() {
    let prefix: String = "a".repeat(79);
    let summary = format!("{prefix}—rest of the summary continues here");
    assert_eq!(
        summary.as_bytes()[79],
        0xE2,
        "em-dash should begin at byte 79 in the test fixture"
    );
    let lesson = make_lesson(LessonKind::BoyScoutDebt, &summary);
    let out = propose_fence(&lesson)
        .expect("BoyScoutDebt with multi-byte summary should yield a fence without panic");
    assert!(
        out.contains("refactor") || out.contains("extract"),
        "expected 'refactor' or 'extract' in fence, got: {out}"
    );
}
