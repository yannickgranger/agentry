//! Clustered test aggregator — `r3_trio` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/r3_trio/battery.rs"]
mod r3_trio_battery;
