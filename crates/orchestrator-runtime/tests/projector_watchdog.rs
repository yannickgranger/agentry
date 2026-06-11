//! Clustered test aggregator — `projector_watchdog` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/projector_watchdog/repo_inflight_index.rs"]
mod repo_inflight_index;

#[path = "groups/projector_watchdog/projector_cursor_advancement.rs"]
mod projector_cursor_advancement;

#[path = "groups/projector_watchdog/projector_streams_prune.rs"]
mod projector_streams_prune;

#[path = "groups/projector_watchdog/projector_terminal_guard.rs"]
mod projector_terminal_guard;

#[path = "groups/projector_watchdog/projector.rs"]
mod projector;

#[path = "groups/projector_watchdog/trace_writer_contract.rs"]
mod trace_writer_contract;

#[path = "groups/projector_watchdog/watchdog_projection_live.rs"]
mod watchdog_projection_live;

#[path = "groups/projector_watchdog/watchdog.rs"]
mod watchdog;
