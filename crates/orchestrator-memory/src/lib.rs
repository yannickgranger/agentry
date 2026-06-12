//! Meilisearch-backed memory substrate: index initialization and query path.
//!
//! Owns `meilisearch-sdk` on behalf of the orchestrator tier. The sole
//! consumer today is the captain bin (`captain memory init` / `captain memory
//! query`); see `specs/concepts/lessons.md ## LessonStore` and
//! `specs/concepts/captain_cli.md ## MemoryAction`.

#![forbid(unsafe_code)]

pub mod memory_init;
pub mod memory_query;

pub use meilisearch_sdk::client::Client;
