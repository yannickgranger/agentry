//! intent-indexer-runner — write-side memory indexer for #919 M2.
//!
//! Scaffold: emits Shipped immediately as a placeholder. Slice B
//! replaces this with a real Meilisearch write call via
//! agentry_role_runtime::intent_indexer::index_brief.

use agentry_role_runtime::{emit_done, DoneGuard};
use orchestrator_types::EventVerdict;

#[tokio::main]
async fn main() {
    if agentry_role_runtime::build_provenance::handle_version_flag() {
        std::process::exit(0);
    }
    let _guard = DoneGuard::new();
    emit_done(EventVerdict::Shipped, None);
}
