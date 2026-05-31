//! Clustered test aggregator — `role` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/role/permit.rs"]
mod permit;
#[path = "groups/role/permit_scope.rs"]
mod permit_scope;
#[path = "groups/role/pipeline.rs"]
mod pipeline;
#[allow(clippy::expect_used, clippy::unwrap_used)]
#[path = "groups/role/redeploy_required.rs"]
mod redeploy_required;
#[path = "groups/role/role.rs"]
mod role;
#[path = "groups/role/role_pack_merge.rs"]
mod role_pack_merge;
#[path = "groups/role/role_precondition.rs"]
mod role_precondition;
#[path = "groups/role/role_spec.rs"]
mod role_spec;
#[path = "groups/role/team.rs"]
mod team;
