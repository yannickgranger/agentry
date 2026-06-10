//! Clustered test aggregator — `mission` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/mission/gatherer.rs"]
mod gatherer;

#[path = "groups/mission/frame_dispatch.rs"]
mod frame_dispatch;
