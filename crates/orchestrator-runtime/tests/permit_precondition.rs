//! Clustered test aggregator — `permit_precondition` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[allow(clippy::expect_used, clippy::unwrap_used)]
#[path = "groups/permit_precondition/per_target_resolver.rs"]
mod per_target_resolver;

#[path = "groups/permit_precondition/permit_derivation.rs"]
mod permit_derivation;

#[path = "groups/permit_precondition/permit.rs"]
mod permit;

#[path = "groups/permit_precondition/precondition_partition.rs"]
mod precondition_partition;

#[path = "groups/permit_precondition/precondition_preflight.rs"]
mod precondition_preflight;
