//! Clustered test aggregator — `bake` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/bake/render.rs"]
mod bake_render;
