//! Tests for `ObjectiveRejectionRecord` and `objective_rejections_key`.
//! Per `specs/concepts/mission.md ## ObjectiveRejectionRecord` and
//! `INV-mission-rejection-feedback`.

use orchestrator_types::mission::{objective_rejections_key, ObjectiveRejectionRecord};
use orchestrator_types::{now, BriefId};

fn make_record(reason_kind: &str) -> ObjectiveRejectionRecord {
    ObjectiveRejectionRecord {
        brief_id: BriefId(format!("brf_test_{reason_kind}")),
        reason_kind: reason_kind.to_string(),
        rejected_at: now(),
    }
}

#[test]
fn serde_roundtrip() {
    let record = make_record("AnchorUnresolved");
    let json = serde_json::to_string(&record).expect("serialize");
    let back: ObjectiveRejectionRecord = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(record.brief_id, back.brief_id, "brief_id roundtrips");
    assert_eq!(
        record.reason_kind, back.reason_kind,
        "reason_kind roundtrips"
    );
    assert_eq!(
        record.rejected_at.timestamp_millis(),
        back.rejected_at.timestamp_millis(),
        "rejected_at roundtrips (millis precision)"
    );
}

#[test]
fn serde_carries_reason_kind() {
    let record = make_record("OwnerNotAllowed");
    let json = serde_json::to_string(&record).expect("serialize");
    assert!(
        json.contains("OwnerNotAllowed"),
        "serialized JSON must carry the reason_kind string"
    );
}

#[test]
fn key_shape_includes_slug_and_issue_number() {
    let key = objective_rejections_key("yg_agentry", 1892);
    assert_eq!(
        key, "agentry:mission:yg_agentry:objective:1892:rejections",
        "key must follow agentry:mission:{{slug}}:objective:{{issue_number}}:rejections",
    );
}

#[test]
fn key_is_distinct_across_issue_numbers() {
    let k1 = objective_rejections_key("yg_agentry", 100);
    let k2 = objective_rejections_key("yg_agentry", 200);
    assert_ne!(
        k1, k2,
        "different issue numbers must produce different keys"
    );
}

#[test]
fn key_is_distinct_across_repos() {
    let k1 = objective_rejections_key("yg_agentry", 100);
    let k2 = objective_rejections_key("yg_glean", 100);
    assert_ne!(k1, k2, "different repos must produce different keys");
}
