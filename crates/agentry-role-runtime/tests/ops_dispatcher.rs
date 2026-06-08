//! Clustered test aggregator — `ops_dispatcher` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/ops_dispatcher/backlog_selection.rs"]
mod backlog_selection;
