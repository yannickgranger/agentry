//! Clustered test aggregator — `secret_source` cluster (the composition-root
//! backend selection: FileSource XOR keepassxc, conflict + partial errors).
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/secret_source/backend_selection.rs"]
mod backend_selection;
