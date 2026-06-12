//! Clustered test aggregator — `dashboard` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.
#[path = "groups/dashboard/brief_detail_infra_blocker.rs"]
mod brief_detail_infra_blocker;
#[path = "groups/dashboard/index_renders_awaiting_decision.rs"]
mod index_renders_awaiting_decision;
#[path = "groups/dashboard/integration_handler_concurrency.rs"]
mod integration_handler_concurrency;
#[path = "groups/dashboard/integration_pipe_sharing.rs"]
mod integration_pipe_sharing;
#[path = "groups/dashboard/integration_transcript_api.rs"]
mod integration_transcript_api;
#[path = "groups/dashboard/main_helpers.rs"]
mod main_helpers;
#[path = "groups/dashboard/metrics.rs"]
mod metrics;
#[path = "groups/dashboard/pr_landed_externally.rs"]
mod pr_landed_externally;
#[path = "groups/dashboard/recent_history_bookkeeping.rs"]
mod recent_history_bookkeeping;
#[path = "groups/dashboard/recon_row.rs"]
mod recon_row;
#[path = "groups/dashboard/routes_validate.rs"]
mod routes_validate;
#[path = "groups/dashboard/shipped_rate_chart.rs"]
mod shipped_rate_chart;
#[path = "groups/dashboard/store.rs"]
mod store;
