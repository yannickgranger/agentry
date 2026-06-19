//! Clustered test aggregator — `substrate_role` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/substrate_role/redis_io.rs"]
mod redis_io;

#[path = "groups/substrate_role/redis_state_bounds.rs"]
mod redis_state_bounds;

#[path = "groups/substrate_role/role_dir_loader.rs"]
mod role_dir_loader;

#[path = "groups/substrate_role/role_dir_template.rs"]
mod role_dir_template;

#[path = "groups/substrate_role/role_image_libc_compat.rs"]
mod role_image_libc_compat;

#[path = "groups/substrate_role/prebaked_image_baked.rs"]
mod prebaked_image_baked;

#[path = "groups/substrate_role/role_pack_resolve.rs"]
mod role_pack_resolve;

#[path = "groups/substrate_role/seed.rs"]
mod seed;

#[path = "groups/substrate_role/substrate_misconf_retry.rs"]
mod substrate_misconf_retry;

#[path = "groups/substrate_role/substrate_probe_attribution.rs"]
mod substrate_probe_attribution;

#[path = "groups/substrate_role/substrate_probe_seam_observability.rs"]
mod substrate_probe_seam_observability;

#[path = "groups/substrate_role/tool_pack_seed.rs"]
mod tool_pack_seed;

#[path = "groups/substrate_role/workspace_bare_clone_poison.rs"]
mod workspace_bare_clone_poison;

#[path = "groups/substrate_role/workspace_root_poison.rs"]
mod workspace_root_poison;

#[path = "groups/substrate_role/workspace.rs"]
mod workspace;
