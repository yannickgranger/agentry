//! Clustered test aggregator — `r2_redis_config` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/r2_redis_config/live.rs"]
mod r2_redis_config_live;
