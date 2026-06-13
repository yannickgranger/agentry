//! Clustered test aggregator — `lifecycle_fsm` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/lifecycle_fsm/fsm_barrier.rs"]
mod fsm_barrier;

#[path = "groups/lifecycle_fsm/fsm_entry_all_topologies.rs"]
mod fsm_entry_all_topologies;

#[path = "groups/lifecycle_fsm/fsm_merge_status_bless.rs"]
mod fsm_merge_status_bless;

#[path = "groups/lifecycle_fsm/fsm_merge_status_child_guard.rs"]
mod fsm_merge_status_child_guard;

#[path = "groups/lifecycle_fsm/fsm_merge_status_skip.rs"]
mod fsm_merge_status_skip;

#[path = "groups/lifecycle_fsm/shipped_pr_merge_sweep.rs"]
mod shipped_pr_merge_sweep;

#[path = "groups/lifecycle_fsm/lifecycle_driver_retry.rs"]
mod lifecycle_driver_retry;

#[path = "groups/lifecycle_fsm/lifecycle_failed_cleanup.rs"]
mod lifecycle_failed_cleanup;

#[path = "groups/lifecycle_fsm/lifecycle_no_op_short_circuit.rs"]
mod lifecycle_no_op_short_circuit;

#[path = "groups/lifecycle_fsm/lifecycle_observability.rs"]
mod lifecycle_observability;

#[path = "groups/lifecycle_fsm/lifecycle_parallel_run.rs"]
mod lifecycle_parallel_run;

#[path = "groups/lifecycle_fsm/lifecycle_premature_shipped_blocked.rs"]
mod lifecycle_premature_shipped_blocked;

#[path = "groups/lifecycle_fsm/terminal_reap.rs"]
mod terminal_reap;

#[path = "groups/lifecycle_fsm/walker_single_guard.rs"]
mod walker_single_guard;
