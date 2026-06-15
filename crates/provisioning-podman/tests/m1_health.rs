//! Clustered test aggregator — `m1_health` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/m1_health/live.rs"]
mod m1_health_live;
