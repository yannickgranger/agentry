//! intent-indexer-runner — write-side memory indexer for #919 M2.
//!
//! Reads source_brief_id + target_repo from the bundle's brief payload, calls
//! agentry_role_runtime::intent_indexer::index_brief, emits Shipped on
//! success or Failed with error detail on failure.
//!
//! Environment variables:
//! - `AGENTRY_MEILI__URL` — Meilisearch base URL. **Required**, no default;
//!   `index_brief` fails fast when unset (host fallback was removed because
//!   a silent localhost default masked misconfigured deployments).
//! - `AGENTRY_MEILI__API_KEY` — Meilisearch API key (optional; falls back to
//!   `AGENTRY_MEILI__MASTER_KEY`; omit both for unauthenticated local dev)

use agentry_role_runtime::bundle::{pointer_str_or, read_bundle_value};
use agentry_role_runtime::intent_indexer::index_brief;
use agentry_role_runtime::trace::{emit_done, emit_event, DoneGuard};
use orchestrator_types::EventVerdict;
use serde_json::json;

#[tokio::main]
async fn main() {
    if agentry_role_runtime::build_provenance::handle_version_flag() {
        std::process::exit(0);
    }
    let _guard = DoneGuard::new();

    let bundle = read_bundle_value().unwrap_or(serde_json::Value::Null);
    let brief_id = pointer_str_or(&bundle, "/brief/payload/source_brief_id", "");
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
