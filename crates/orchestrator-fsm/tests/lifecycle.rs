//! Clustered test aggregator — `lifecycle` cluster (FSM engine).
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/lifecycle/converging_rework.rs"]
mod converging_rework;
#[path = "groups/lifecycle/durable_accept.rs"]
mod durable_accept;
#[path = "groups/lifecycle/fsm_handle_properties.rs"]
mod fsm_handle_properties;
#[path = "groups/lifecycle/fsm_order_independence.rs"]
mod fsm_order_independence;
#[path = "groups/lifecycle/gate_policy.rs"]
mod gate_policy;
#[path = "groups/lifecycle/lifecycle.rs"]
mod lifecycle;
#[path = "groups/lifecycle/rework_hard_cap.rs"]
mod rework_hard_cap;
