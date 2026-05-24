//! Memory substrate initialization for Meilisearch-backed lessons / intents.
//!
//! Scaffold for Slice A of #919. Slice B fills in init_meilisearch_indexes
//! with real meilisearch-sdk client calls. See
//! specs/concepts/lessons.md ## LessonStore::Meilisearch for the two-index
//! schema (intents:<slug> + lessons:<slug>) and the slug convention.

/// Meilisearch-backed LessonStore. Unit struct today; Slice B adds the
/// LessonStore impl with a meilisearch_sdk::Client field.
pub struct MeilisearchLessonStore;

/// Initialize the two-index-per-target_repo Meilisearch schema for the
/// given target_repo slug (intents:<slug> + lessons:<slug>). Slice A is a
/// scaffold; Slice B fills the body with real meilisearch-sdk calls.
pub async fn init_meilisearch_indexes(_target_repo: &str) -> anyhow::Result<()> {
    unimplemented!("Slice B of #919 fills this in")
}
