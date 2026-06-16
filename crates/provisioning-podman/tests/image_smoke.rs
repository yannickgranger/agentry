//! Clustered test aggregator — `image_smoke` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/image_smoke/live.rs"]
mod image_smoke_live;
