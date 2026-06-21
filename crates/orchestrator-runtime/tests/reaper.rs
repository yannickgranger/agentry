//! Clustered test aggregator — `reaper` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

// Shared `support`-cluster double (test_separation.md ### SharedTestDouble);
// `#[allow(dead_code)]` is OUTER here per ### TestInnerAttribute — `new()` is
// live in this cluster, dead in daemon_intake, and dead_code is per-binary.
#[allow(dead_code)]
#[path = "groups/support/probe_executor.rs"]
mod probe_executor;

#[path = "groups/reaper/fleet_idle_tracker.rs"]
mod fleet_idle_tracker;

#[path = "groups/reaper/reaper_no_state_orphan_real_redis.rs"]
mod reaper_no_state_orphan_real_redis;

#[path = "groups/reaper/reaper_phantom_orphan.rs"]
mod reaper_phantom_orphan;

#[path = "groups/reaper/reaper_starvation_real_redis.rs"]
mod reaper_starvation_real_redis;

#[path = "groups/reaper/reaper.rs"]
mod reaper;

#[path = "groups/reaper/reaper_writes_terminal_state_real_redis.rs"]
mod reaper_writes_terminal_state_real_redis;

#[path = "groups/reaper/reaper_throttle_discount.rs"]
mod reaper_throttle_discount;

#[path = "groups/reaper/reaper_throttle_window_real_redis.rs"]
mod reaper_throttle_window_real_redis;
