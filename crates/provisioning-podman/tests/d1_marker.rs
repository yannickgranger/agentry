//! Clustered test aggregator — `d1_marker` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/d1_marker/marker_endpoint.rs"]
mod marker_endpoint;
#[path = "groups/d1_marker/redis_marker.rs"]
mod redis_marker;
