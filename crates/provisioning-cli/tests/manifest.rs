//! Clustered test aggregator — `manifest` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/manifest/committed.rs"]
mod manifest_committed;
