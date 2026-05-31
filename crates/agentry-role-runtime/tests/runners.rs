//! Clustered test aggregator — `runners` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/runners/ac_verifier_runner_smoke.rs"]
mod ac_verifier_runner_smoke;
#[path = "groups/runners/archaeologist_runner.rs"]
mod archaeologist_runner;
#[path = "groups/runners/auditor_runner.rs"]
mod auditor_runner;
#[path = "groups/runners/behavior_anchor_verifier_runner.rs"]
mod behavior_anchor_verifier_runner;
#[path = "groups/runners/intent_indexer_runner_smoke.rs"]
mod intent_indexer_runner_smoke;
#[path = "groups/runners/null_agent_smoke.rs"]
mod null_agent_smoke;
#[path = "groups/runners/planner_runner.rs"]
mod planner_runner;
#[path = "groups/runners/preflight_criterion_runner.rs"]
mod preflight_criterion_runner;
#[path = "groups/runners/pr_rebaser_runner.rs"]
mod pr_rebaser_runner;
#[path = "groups/runners/shipper_runner.rs"]
mod shipper_runner;
#[path = "groups/runners/verifier_dol_runner.rs"]
mod verifier_dol_runner;
