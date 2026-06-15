//! Clustered test aggregator — `r1_trio` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/r1_trio/battery.rs"]
mod battery;
