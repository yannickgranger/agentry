//! Clustered test aggregator — `d1_lock` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/d1_lock/host_lock_probe.rs"]
mod host_lock_probe;
