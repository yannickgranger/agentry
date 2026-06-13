//! Clustered test aggregator — `mission` cluster.
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only.

#[path = "groups/mission/mission_intent.rs"]
mod mission_intent;

#[path = "groups/mission/objective_rejection_record.rs"]
mod objective_rejection_record;

#[path = "groups/mission/orient.rs"]
mod orient;

#[path = "groups/mission/select.rs"]
mod select;
