//! Clustered test aggregator — `lifecycle` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/lifecycle/event.rs"]
mod event;
#[path = "groups/lifecycle/lesson_status.rs"]
mod lesson_status;
#[path = "groups/lifecycle/profile.rs"]
mod profile;
#[path = "groups/lifecycle/review.rs"]
mod review;
#[path = "groups/lifecycle/verdict.rs"]
mod verdict;
