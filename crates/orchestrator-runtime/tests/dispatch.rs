//! Clustered test aggregator — `dispatch` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/dispatch/compile_oracle_footprint.rs"]
mod compile_oracle_footprint;

#[path = "groups/dispatch/delivery.rs"]
mod delivery;

#[path = "groups/dispatch/dispatch_concurrency_cap.rs"]
mod dispatch_concurrency_cap;

#[path = "groups/dispatch/dispatch_latency_smoke.rs"]
mod dispatch_latency_smoke;

#[path = "groups/dispatch/dispatch_preflight.rs"]
mod dispatch_preflight;

#[path = "groups/dispatch/dispatch_anchor_gate.rs"]
mod dispatch_anchor_gate;

#[path = "groups/dispatch/dispatch_verb_freshness.rs"]
mod dispatch_verb_freshness;

#[path = "groups/dispatch/dispatcher_sha_match.rs"]
mod dispatcher_sha_match;

#[path = "groups/dispatch/plan_passes_shape.rs"]
mod plan_passes_shape;

#[path = "groups/dispatch/recon_block_events.rs"]
mod recon_block_events;

#[path = "groups/dispatch/surface_recon_block.rs"]
mod surface_recon_block;

#[path = "groups/dispatch/recon_gate.rs"]
mod recon_gate;

#[path = "groups/dispatch/recon_two_pass.rs"]
mod recon_two_pass;

#[path = "groups/dispatch/rework_route.rs"]
mod rework_route;

#[path = "groups/dispatch/sidecar_infra_blocker.rs"]
mod sidecar_infra_blocker;

#[path = "groups/dispatch/submit_shape_check.rs"]
mod submit_shape_check;

#[path = "groups/dispatch/topology_resolution.rs"]
mod topology_resolution;
