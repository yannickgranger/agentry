//! Clustered test aggregator — `workload` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/workload/run_args.rs"]
mod run_args;
