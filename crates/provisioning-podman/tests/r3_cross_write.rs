//! Clustered test aggregator — `r3_cross_write` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/r3_cross_write/live.rs"]
mod r3_cross_write_live;
