//! Clustered test aggregator — `report` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/report/exit_code.rs"]
mod report_exit_code;
