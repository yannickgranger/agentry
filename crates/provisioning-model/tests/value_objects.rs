//! Clustered test aggregator — `value_objects` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/value_objects/digest.rs"]
mod digest;
#[path = "groups/value_objects/image_ref.rs"]
mod image_ref;
#[path = "groups/value_objects/mount_spec.rs"]
mod mount_spec;
#[path = "groups/value_objects/substrate_class.rs"]
mod substrate_class;
