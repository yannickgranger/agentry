//! Clustered test aggregator — `redeploy_preflight` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/redeploy_preflight/inflight.rs"]
mod inflight;
