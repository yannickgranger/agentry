//! Intent indexer for the agentry memory substrate (#919 M2 of #474).
//!
//! Scaffold for Slice A1: pub struct + scaffold fn. Slice B fills in the
//! Meilisearch write path; Slice C wires the new role JSON + topology +
//! daemon chain_trigger emission on terminal Shipped/Failed verdict.
//! See specs/concepts/lessons.md ## IntentIndexer for the doctrine + #474
//! for the schema (intents:<slug> index, brief_id primaryKey, etc.).

/// Intent indexer for the write-side of the memory substrate. Unit
/// struct today; Slice B adds the meilisearch_sdk::Client + the
/// index_brief impl that writes per-brief intent documents.
pub struct IntentIndexer;

/// Write one intent document for the given brief id to the
/// intents:<target_repo_slug> Meilisearch index. Scaffold; Slice B
/// fills the body with the real client call.
pub async fn index_brief(_brief_id: &str, _target_repo: &str) -> anyhow::Result<()> {
    unimplemented!("Slice B of #920 fills this in")
}
