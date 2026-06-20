//! Clustered test aggregator — `member_live` cluster (the declarative ra-query
//! member's real-path live verification). Per
//! docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/member_live/real_path.rs"]
mod real_path;
