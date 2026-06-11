//! Clustered test aggregator — `ci_watcher` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/ci_watcher/ci_failure_classifier.rs"]
mod ci_failure_classifier;
#[path = "groups/ci_watcher/ci_gitea_schema_regression.rs"]
mod ci_gitea_schema_regression;
#[path = "groups/ci_watcher/ci_red_message.rs"]
mod ci_red_message;
#[path = "groups/ci_watcher/ci_watcher_runner.rs"]
mod ci_watcher_runner;
#[path = "groups/ci_watcher/ci_watcher_seam_observability.rs"]
mod ci_watcher_seam_observability;
