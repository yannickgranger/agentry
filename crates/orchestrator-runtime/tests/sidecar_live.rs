//! Clustered test aggregator — `sidecar_live` cluster (the declarative ra-query
//! sidecar's real-path live verification). Per
//! docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/sidecar_live/real_path.rs"]
mod real_path;
