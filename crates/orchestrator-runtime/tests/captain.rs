//! Clustered test aggregator — `captain` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/captain/captain_accept_resumes_role_chain.rs"]
mod captain_accept_resumes_role_chain;

#[path = "groups/captain/captain_audit_queue.rs"]
mod captain_audit_queue;

#[path = "groups/captain/captain_cli.rs"]
mod captain_cli;

#[path = "groups/captain/captain_cross_repo_guard.rs"]
mod captain_cross_repo_guard;

#[path = "groups/captain/captain_freshness_classify_ref.rs"]
mod captain_freshness_classify_ref;

#[path = "groups/captain/captain_freshness.rs"]
mod captain_freshness;

#[path = "groups/captain/captain_ground_cache.rs"]
mod captain_ground_cache;

#[path = "groups/captain/captain_ground_lessons_read.rs"]
mod captain_ground_lessons_read;

#[path = "groups/captain/captain_ground_prior_lessons.rs"]
mod captain_ground_prior_lessons;

#[path = "groups/captain/captain_ground.rs"]
mod captain_ground;

#[path = "groups/captain/captain_redeploy_runners.rs"]
mod captain_redeploy_runners;

#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
#[path = "groups/captain/captain_redeploy.rs"]
mod captain_redeploy;

#[path = "groups/support/scripted_executor.rs"]
mod scripted_executor;
