//! Clustered test aggregator — `render` cluster (the RFC §6 render seam).
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/render/render.rs"]
mod render;
