//! Clustered test aggregator — `value_objects` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/value_objects/digest.rs"]
mod digest;
#[path = "groups/value_objects/image_manifest.rs"]
mod image_manifest;
#[path = "groups/value_objects/image_ref.rs"]
mod image_ref;
#[path = "groups/value_objects/meili_manifest.rs"]
mod meili_manifest;
#[path = "groups/value_objects/mount_spec.rs"]
mod mount_spec;
#[path = "groups/value_objects/network_spec.rs"]
mod network_spec;
#[path = "groups/value_objects/redis_instance.rs"]
mod redis_instance;
#[path = "groups/value_objects/redis_policy.rs"]
mod redis_policy;
#[path = "groups/value_objects/redis_role.rs"]
mod redis_role;
#[path = "groups/value_objects/sccache_spec.rs"]
mod sccache_spec;
#[path = "groups/value_objects/sidecar_spec.rs"]
mod sidecar_spec;
#[path = "groups/value_objects/substrate_class.rs"]
mod substrate_class;
#[path = "groups/value_objects/substrate_spec.rs"]
mod substrate_spec;
#[path = "groups/value_objects/workload.rs"]
mod workload;
