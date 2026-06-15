//! Clustered test aggregator — `n1_dns` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/n1_dns/live.rs"]
mod n1_dns_live;
