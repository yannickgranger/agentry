//! Clustered test aggregator — `member` + `reconcile` clusters.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/reconcile/diff.rs"]
mod diff;
#[path = "groups/member/model.rs"]
mod model;
