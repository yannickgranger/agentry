//! Clustered test aggregator — `bake` cluster (the `Baker` port + `BakeOutcome`).
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/bake/outcome.rs"]
mod outcome;
