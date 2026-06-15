//! Clustered test aggregator — `r2_trio` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/r2_trio/battery.rs"]
mod r2_trio_battery;
