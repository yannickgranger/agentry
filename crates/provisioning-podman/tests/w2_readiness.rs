//! Clustered test aggregator — `w2_readiness` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/w2_readiness/live.rs"]
mod w2_readiness_live;
