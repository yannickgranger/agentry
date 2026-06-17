//! Clustered test aggregator — `brief` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/brief/brief.rs"]
mod brief;
#[path = "groups/brief/brief_keys.rs"]
mod brief_keys;
#[path = "groups/brief/build_provenance.rs"]
mod build_provenance;
#[path = "groups/brief/commit_sha.rs"]
mod commit_sha;
#[path = "groups/brief/contract.rs"]
mod contract;
#[path = "groups/brief/daemon_liveness.rs"]
mod daemon_liveness;
#[path = "groups/brief/kind.rs"]
mod kind;
#[path = "groups/brief/lib.rs"]
mod lib;
#[path = "groups/brief/pending_redeploy.rs"]
mod pending_redeploy;
#[path = "groups/brief/pending_topology_apply.rs"]
mod pending_topology_apply;
#[path = "groups/brief/project.rs"]
mod project;
#[path = "groups/brief/recon.rs"]
mod recon;
#[path = "groups/brief/target_repo.rs"]
mod target_repo;
#[path = "groups/brief/tool_pack.rs"]
mod tool_pack;
