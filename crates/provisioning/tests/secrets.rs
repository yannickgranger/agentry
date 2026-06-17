//! Clustered test aggregator — `secrets` cluster (the apply-time `SecretSource`
//! port vocabulary: `RedactedPassword` redaction + `SecretSource` object-safety).
//! Per docs/conventions/test_separation.md ## ClusteredRootLayout.
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/secrets/redacted_password.rs"]
mod redacted_password;
#[path = "groups/secrets/secret_source.rs"]
mod secret_source;
