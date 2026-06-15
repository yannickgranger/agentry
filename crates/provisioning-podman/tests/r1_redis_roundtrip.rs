//! Clustered test aggregator — `r1_redis_roundtrip` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/r1_redis_roundtrip/live.rs"]
mod live;
