//! Clustered test aggregator — `file_store` cluster (the `FileSecretStore`
//! adapter: owner-only resolution + the typed failure mapping).
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/file_store/resolve.rs"]
mod resolve;
