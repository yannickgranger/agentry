//! Clustered test aggregator — `bake` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/bake/all.rs"]
mod bake_all;
#[path = "groups/bake/containerfile.rs"]
mod bake_containerfile;
#[path = "groups/bake/live.rs"]
mod bake_live;
