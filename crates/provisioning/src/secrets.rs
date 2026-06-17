//! Apply-time secret resolution for the Provision layer (RFC §6.1) — the
//! `SecretSource` port plus the `RedactedPassword` carrier and the `SecretError`
//! vocabulary the engine owns. The adapters (`FileSource` today,
//! `KeepassxcSecretSource` next) live in the `provisioning-secrets` crate; the
//! engine owns only the contract.
//!
//! The committed `SubstrateSpec` declares `requires_auth` — a flag, never the
//! value; the value is resolved here at apply time from a host backend, never
//! from the manifest and never from the daemon's `Config` (the
//! dependency-direction fence forbids the `orchestrator-infra` edge). See
//! `specs/concepts/provisioning.md ## SecretSource`.

use std::fmt;

use zeroize::Zeroize;

/// The in-memory carrier of a resolved secret: a newtype over the secret string
/// that zeroizes its buffer on drop and carries a hand-written redacting `Debug`
/// (not a derive) so the value cannot reach a log or panic message via `{:?}`.
/// [`expose`](RedactedPassword::expose) returns the token for the one legitimate
/// consumer (the create-side writing it into the redis auth surface); the type
/// has no other access path, does not derive `Clone`, and no struct holding it
/// may derive `Debug`. See `specs/concepts/provisioning.md ## RedactedPassword`.
pub struct RedactedPassword(String);

impl RedactedPassword {
    /// Wrap an already-resolved secret token. The `SecretSource` adapters apply
    /// the canonical trim before constructing.
    #[must_use]
    pub fn new(secret: String) -> Self {
        Self(secret)
    }

    /// Borrow the underlying secret token — the single legitimate read path.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for RedactedPassword {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RedactedPassword(***)")
    }
}

impl Drop for RedactedPassword {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

/// Why an apply-time secret resolution failed — a rich error, never an opaque
/// string or a bare `io::Error`. `NotFound` is no secret at the configured
/// location; `PermissionsTooOpen` is a backing file whose mode is anything other
/// than 0600, carrying the path + observed mode for an actionable `chmod 600`
/// remediation (mirroring the signing-key refusal); `Empty` is a value blank
/// after trimming; `Io` is an underlying read failure; `Backend` is a backend
/// command failing — the resolver tool (`keepassxc-cli`) could not be launched,
/// exited non-zero, or returned unparseable output. See
/// `specs/concepts/provisioning.md ## SecretError`.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum SecretError {
    /// No secret at the configured location; `location` describes what was sought.
    #[error("secret not found: {location}")]
    NotFound {
        /// What was looked for and where.
        location: String,
    },
    /// The backing file's mode is anything other than 0600 — a bare bearer
    /// credential must be owner-only. Carries the path, the observed mode, and a
    /// `chmod 600` remediation.
    #[error("secret file {path} has mode {mode:o}, expected 600; remediation: chmod 600 {path}")]
    PermissionsTooOpen {
        /// The offending file.
        path: String,
        /// The observed permission bits (`& 0o777`).
        mode: u32,
    },
    /// The resolved value was blank after trimming.
    #[error("resolved secret is empty")]
    Empty,
    /// An underlying read failed; `detail` carries the cause.
    #[error("secret read failed: {detail}")]
    Io {
        /// What went wrong.
        detail: String,
    },
    /// A backend command failed — the resolver tool could not be launched, exited
    /// non-zero, or returned unparseable output; `detail` carries the cause.
    #[error("secret backend failed: {detail}")]
    Backend {
        /// What went wrong.
        detail: String,
    },
}

/// The apply-time secret-resolution port (RFC §6.1) — the engine's boundary for
/// the one auth secret consumed inside substrate creation (the state-redis
/// password the `requires_auth` instance demands).
/// [`resolve`](SecretSource::resolve) yields a [`RedactedPassword`] for the secret
/// the source is configured for, or a [`SecretError`] naming why it failed. Sync
/// (a one-shot at apply time) and object-safe (the composition root holds it as
/// `&dyn SecretSource`). The adapters are owned by `provisioning-secrets`; the
/// engine owns the port plus the `RedactedPassword` / `SecretError` contract.
/// Distinct from `SecretResolver` (per-brief dispatch-time injection,
/// Configuration-owned). See `specs/concepts/provisioning.md ## SecretSource`.
pub trait SecretSource {
    /// Resolve the configured auth secret, returning a redacted carrier or a typed
    /// failure.
    fn resolve(&self) -> Result<RedactedPassword, SecretError>;
}
