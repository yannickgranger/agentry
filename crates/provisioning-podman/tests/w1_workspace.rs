//! Clustered test aggregator — `w1_workspace` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/w1_workspace/live.rs"]
mod w1_workspace_live;
