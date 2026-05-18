//! Tests for [`LessonStatus`] — the closed set of Lesson promotion states
//! (#601 Slice A). Covers the Default impl, serde round-trips for each
//! variant, and the `#[serde(default)]` backcompat shim on `Lesson.status`
//! that lets pre-Slice-A markdown lessons (without a `status` field)
//! deserialize as `Provisional`.

use orchestrator_types::lessons::Lesson;
use orchestrator_types::LessonStatus;

#[test]
fn default_status_is_provisional() {
    assert_eq!(LessonStatus::default(), LessonStatus::Provisional);
}

#[test]
fn serde_roundtrip_provisional() {
    let s = LessonStatus::Provisional;
    let j = serde_json::to_string(&s).expect("serialize");
    let back: LessonStatus = serde_json::from_str(&j).expect("deserialize");
    assert_eq!(back, s);
}

#[test]
fn serde_roundtrip_accepted() {
    let s = LessonStatus::Accepted;
    let j = serde_json::to_string(&s).expect("serialize");
    let back: LessonStatus = serde_json::from_str(&j).expect("deserialize");
    assert_eq!(back, s);
}

#[test]
fn serde_roundtrip_rejected_with_rationale() {
    let s = LessonStatus::Rejected {
        rationale: "evidence too thin".into(),
    };
    let j = serde_json::to_string(&s).expect("serialize");
    let back: LessonStatus = serde_json::from_str(&j).expect("deserialize");
    assert_eq!(back, s);
}

#[test]
fn lesson_with_missing_status_deserializes_as_provisional() {
    // A pre-Slice-A markdown lesson has no `status` field. The
    // `#[serde(default)]` on `Lesson.status` must fold this case to
    // `Provisional` so existing lesson corpora keep parsing.
    let json = r#"{
        "id": "lsn_legacy",
        "kind": "repeated_failure",
        "summary": "legacy lesson missing the status field",
        "evidence": ["brf_work_001"],
        "discovered_at": "2026-04-01T00:00:00Z"
    }"#;
    let lesson: Lesson = serde_json::from_str(json).expect("deserialize legacy lesson");
    assert_eq!(lesson.status, LessonStatus::Provisional);
}
