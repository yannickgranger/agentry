//! Clustered test aggregator — `converge` cluster (the Provisioner port vocabulary).
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/converge/provisioner.rs"]
mod provisioner;
