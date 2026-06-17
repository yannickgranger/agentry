//! Clustered test aggregator — `keepassxc` cluster (the `KeepassxcSecretSource`
//! adapter: 0600 refusal on key-file + kdbx, NotFound, and the Backend path).
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[cfg(unix)]
#[path = "groups/keepassxc/source.rs"]
mod keepassxc_source;
