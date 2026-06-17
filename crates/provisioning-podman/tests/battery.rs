//! Clustered test aggregator — `battery` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/battery/composition.rs"]
mod battery_composition;
#[path = "groups/battery/prelaunch.rs"]
mod battery_prelaunch;
