//! Intent indexer for the agentry memory substrate (#919 M2 of #474).
//!
//! Slice B1 fills in the real Meilisearch write path. The fn builds a
//! meilisearch_sdk client from AGENTRY_MEILI__URL (REQUIRED — no host
//! default; a missing URL fails the fn rather than silently defaulting to
//! localhost), computes slug = target_repo.replace('/', '-'), and writes
//! one intent document (brief_id primaryKey) to intents-<slug>. Idempotent
//! — re-indexing the same brief_id overwrites the document
//! (last-writer-wins on primaryKey).
//!
//! Environment variables:
//! - `AGENTRY_MEILI__URL` — Meilisearch base URL. **Required**, no default.
//!   The host fallback was removed because a silent localhost default
//!   masks misconfigured deployments and turns missing-substrate into
//!   cascading per-brief failures (`just dev-up` exports the local-dev
//!   value; operators in other environments set it explicitly).
//! - `AGENTRY_MEILI__API_KEY` — Meilisearch API key; if absent, falls back to
//!   `AGENTRY_MEILI__MASTER_KEY`; if both absent, connects without auth (local dev)

use anyhow::Context;
use serde::Serialize;

/// Intent indexer for the write-side of the memory substrate. Unit
/// struct (no per-instance state); the index_brief fn takes target_repo
/// + brief_id directly.
pub struct IntentIndexer;

/// Minimal intent document shape. Schema per specs/concepts/lessons.md
/// ## IntentIndexer (and #474). Slice B1 ships brief_id only; richer
/// fields (pr_title, pr_body, verb_summary, lesson_ids, topology, outcome)
/// land in a later slice once the runner reads the bundle.
#[derive(Serialize)]
struct IntentDocument {
    brief_id: String,
}

/// Write one intent document to intents-<target_repo_slug> Meilisearch index.
/// Returns Ok(()) on successful write; Err with context on client/network
/// failure. Idempotent on brief_id (primaryKey).
///
/// Auth: reads `AGENTRY_MEILI__API_KEY` (or `AGENTRY_MEILI__MASTER_KEY` as
/// fallback); passes `Some(key)` when either var is set, `None` when both
/// are absent — preserving unauthenticated local-dev ergonomics.
pub async fn index_brief(brief_id: &str, target_repo: &str) -> anyhow::Result<()> {
    let url = std::env::var("AGENTRY_MEILI__URL").context(
        "AGENTRY_MEILI__URL not set — memory substrate (#474) requires an explicit Meilisearch URL; \
         no host fallback. Set the variable in ~/.config/agentry/api-keys.env or rely on \
         `just dev-up` to export the local-dev default.",
    )?;
    let api_key = std::env::var("AGENTRY_MEILI__API_KEY")
        .or_else(|_| std::env::var("AGENTRY_MEILI__MASTER_KEY"))
        .ok();
    let client = meilisearch_sdk::client::Client::new(&url, api_key.as_deref())?;
    let slug = target_repo.replace('/', "-");
    let index_name = format!("intents-{slug}");
    let doc = IntentDocument {
        brief_id: brief_id.to_string(),
    };
    client
        .index(&index_name)
        .add_documents(&[doc], Some("brief_id"))
        .await?;
    Ok(())
}
