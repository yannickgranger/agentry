//! Clustered test aggregator — `provision` cluster (the `provisioning up` adapter).
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/provision/converge.rs"]
mod converge;
#[path = "groups/provision/meili_live.rs"]
mod meili_live;
#[path = "groups/provision/network_live.rs"]
mod network_live;
#[path = "groups/provision/redis_args.rs"]
mod redis_args;
#[cfg(unix)]
#[path = "groups/provision/redis_conf.rs"]
mod redis_conf;
#[path = "groups/provision/redis_live.rs"]
mod redis_live;
