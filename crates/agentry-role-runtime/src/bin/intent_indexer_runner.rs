//! intent-indexer-runner — write-side memory indexer for #919 M2.
//!
//! Reads brief_id + target_repo from the bundle, calls
//! agentry_role_runtime::intent_indexer::index_brief, emits Shipped on
//! success or Failed with error detail on failure.

use agentry_role_runtime::intent_indexer::index_brief;
use agentry_role_runtime::{emit_done, emit_event, pointer_str_or, read_bundle_value, DoneGuard};
use orchestrator_types::EventVerdict;
use serde_json::json;

#[tokio::main]
async fn main() {
    if agentry_role_runtime::build_provenance::handle_version_flag() {
        std::process::exit(0);
    }
    let _guard = DoneGuard::new();

    let bundle = read_bundle_value().unwrap_or(serde_json::Value::Null);
    let brief_id = pointer_str_or(&bundle, "/brief/id", "");
    let target_repo = pointer_str_or(&bundle, "/brief/payload/target_repo", "");

    match index_brief(&brief_id, &target_repo).await {
        Ok(()) => {
            emit_event(json!({
                "msg": "intent_indexer indexed brief",
                "brief_id": brief_id,
                "target_repo": target_repo,
            }));
            emit_done(EventVerdict::Shipped, None);
        }
        Err(err) => {
            emit_event(json!({
                "error": "index_brief failed",
                "detail": err.to_string(),
            }));
            emit_done(EventVerdict::Failed, None);
        }
    }
}
