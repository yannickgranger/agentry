//! Clustered test aggregator — `provision` cluster (the `provisioning up` adapter).
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/provision/meili_live.rs"]
mod meili_live;
#[path = "groups/provision/network_live.rs"]
mod network_live;
