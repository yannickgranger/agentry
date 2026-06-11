use orchestrator_types::brief::{brief_body_scan_pattern, brief_state_scan_pattern};
use orchestrator_types::BriefId;

const ID: &str = "brf_0191f9c6-e3a0-7f4b-b7d2-1234567890ab";

fn id() -> BriefId {
    BriefId(ID.to_string())
}

#[test]
fn key_state_matches_documented_shape() {
    assert_eq!(id().key_state(), format!("agentry:brief:{ID}:state"));
}

#[test]
fn key_state_log_matches_documented_shape() {
    assert_eq!(
        id().key_state_log(),
        format!("agentry:brief:{ID}:state_log")
    );
}

#[test]
fn key_state_projector_cursor_matches_documented_shape() {
    assert_eq!(
        id().key_state_projector_cursor(),
        format!("agentry:brief:{ID}:state_projector_cursor")
    );
}

#[test]
fn key_trace_matches_documented_shape() {
    assert_eq!(id().key_trace(), format!("agentry:brief:{ID}:trace"));
}

#[test]
fn key_verdict_emitted_matches_documented_shape() {
    assert_eq!(
        id().key_verdict_emitted(),
        format!("agentry:brief:{ID}:verdict_emitted")
    );
}

#[test]
fn key_body_matches_documented_shape() {
    assert_eq!(id().key_body(), format!("agentry:brief:{ID}:body"));
}

#[test]
fn key_children_pending_matches_documented_shape() {
    assert_eq!(
        id().key_children_pending(),
        format!("agentry:brief:{ID}:children_pending")
    );
}

#[test]
fn key_children_verdicts_matches_documented_shape() {
    assert_eq!(
        id().key_children_verdicts(),
        format!("agentry:brief:{ID}:children_verdicts")
    );
}

#[test]
fn key_verifier_pending_matches_documented_shape() {
    assert_eq!(
        id().key_verifier_pending(),
        format!("agentry:brief:{ID}:verifier_pending")
    );
}

#[test]
fn key_verifier_verdict_matches_documented_shape() {
    assert_eq!(
        id().key_verifier_verdict(),
        format!("agentry:brief:{ID}:verifier_verdict")
    );
}

#[test]
fn key_audit_matches_documented_shape() {
    assert_eq!(id().key_audit(), format!("agentry:brief:{ID}:audit"));
}

#[test]
fn key_siblings_pattern_matches_documented_shape() {
    assert_eq!(id().key_siblings_pattern(), format!("agentry:brief:{ID}:*"));
}

#[test]
fn brief_state_scan_pattern_matches_documented_shape() {
    assert_eq!(brief_state_scan_pattern(), "agentry:brief:*:state");
}

#[test]
fn brief_body_scan_pattern_matches_documented_shape() {
    assert_eq!(brief_body_scan_pattern(), "agentry:brief:*:body");
}

#[test]
fn is_bookkeeping_true_for_brf_idx_prefix() {
    let id = BriefId("brf_idx_brf_0191f9c6-e3a0-7f4b-b7d2-abcdef012345_1748000000".to_string());
    assert!(
        id.is_bookkeeping(),
        "brf_idx_* ids must be classified as bookkeeping"
    );
}

#[test]
fn is_bookkeeping_false_for_work_brief() {
    assert!(
        !id().is_bookkeeping(),
        "standard brf_* ids must not be classified as bookkeeping"
    );
}

#[test]
fn is_bookkeeping_false_for_empty_id() {
    assert!(!BriefId(String::new()).is_bookkeeping());
}

#[test]
fn is_bookkeeping_false_for_bare_brf_idx_prefix_work_brief() {
    // A work brief whose title contains "idx" but lacks the exact prefix.
    let id = BriefId("brf_work_idx_tracker_1234".to_string());
    assert!(
        !id.is_bookkeeping(),
        "only brf_idx_* prefix is bookkeeping; embedded 'idx' must not match"
    );
}

#[test]
fn from_body_key_round_trips() {
    let id = BriefId("brf_test123".to_string());
    let key = id.key_body();
    assert_eq!(BriefId::from_body_key(&key), Some(id));
}

#[test]
fn from_body_key_rejects_wrong_suffix() {
    assert_eq!(BriefId::from_body_key("agentry:brief:brf_x:state"), None);
}

#[test]
fn from_body_key_rejects_wrong_prefix() {
    assert_eq!(BriefId::from_body_key("agentry:other:brf_x:body"), None);
}

#[test]
fn from_body_key_rejects_empty_id() {
    assert_eq!(BriefId::from_body_key("agentry:brief::body"), None);
}
