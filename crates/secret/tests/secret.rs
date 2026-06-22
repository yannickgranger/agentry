//! Clustered test aggregator — `secret` cluster (the Secret hexagon's port
//! vocabulary: `RedactedPassword` redaction + `SecretSource` object-safety).
//! Thin #[path] aggregator: module declarations only, no #[test] functions here.

#[path = "groups/secret/port.rs"]
mod port;
#[path = "groups/secret/redaction.rs"]
mod redaction;
