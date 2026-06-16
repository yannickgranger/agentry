//! Clustered test aggregator — `u1_runner` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/u1_runner/composition.rs"]
mod composition;
#[path = "groups/u1_runner/host_probe.rs"]
mod host_probe;
