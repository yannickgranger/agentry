//! Clustered test aggregator — `specs_topology` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/specs_topology/arch_check_ci_watcher_seed_drift_smoke.rs"]
mod arch_check_ci_watcher_seed_drift_smoke;

#[path = "groups/specs_topology/captain_tick_scheduler.rs"]
mod captain_tick_scheduler;

#[path = "groups/specs_topology/arch_check_redis_fence_smoke.rs"]
mod arch_check_redis_fence_smoke;

#[path = "groups/specs_topology/meta_captain_dispatcher.rs"]
mod meta_captain_dispatcher;

#[path = "groups/specs_topology/specs_captain_cli_smoke.rs"]
mod specs_captain_cli_smoke;

#[path = "groups/specs_topology/specs_orchestration_smoke.rs"]
mod specs_orchestration_smoke;

#[path = "groups/specs_topology/topology_round_trip.rs"]
mod topology_round_trip;
