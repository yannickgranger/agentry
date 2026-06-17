//! Clustered test aggregator — `file_source` cluster (the `FileSource` adapter:
//! 0600 refusal, canonical trim, NotFound / Empty). Per
//! docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[cfg(unix)]
#[path = "groups/file_source/source.rs"]
mod source;
