//! Clustered test aggregator — `verify_vocabulary` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/verify_vocabulary/check_outcome.rs"]
mod check_outcome;
#[path = "groups/verify_vocabulary/provision_check.rs"]
mod provision_check;
#[path = "groups/verify_vocabulary/provision_verdict.rs"]
mod provision_verdict;
