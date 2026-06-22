//! Clustered test aggregator — `port` cluster (the `Orchestrator` seam).
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/port/contract.rs"]
mod contract;
