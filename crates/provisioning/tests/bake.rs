//! Clustered test aggregator — `bake` cluster (the engine's commit-digests rule).
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/bake/commit_digests.rs"]
mod commit_digests;
