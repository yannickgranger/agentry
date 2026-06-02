//! Clustered test aggregator — `support` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/support/scripted_executor.rs"]
pub(crate) mod scripted_executor;
