//! The Secret hexagon (`RFC-unifying-iac` §4): resolve + redact a member's
//! secret, never carrying a bare value past the boundary.
//!
//! A standalone, independent hexagon. It owns the [`SecretStore`] port plus the
//! [`RedactedSecret`] carrier and the [`SecretResolveError`] vocabulary; the
//! adapters (a keepassxc-backed store, a file store) live behind the port and
//! are wired only at a composition root. The invariant: a resolved secret
//! crosses this boundary exclusively inside a [`RedactedSecret`], never as a bare
//! value. See `specs/concepts/secret.md`.
//!
//! Distinct from `SecretResolver` (per-brief dispatch-time injection,
//! Configuration-owned — `specs/drafts/secret_resolver.md`): this hexagon is the
//! apply-time resolution of a member's substrate secret.

use std::fmt;

use zeroize::Zeroize;

/// A resolved secret held so it cannot escape by accident.
///
/// A newtype over the secret string that zeroizes its buffer on drop and carries
/// a hand-written redacting [`Debug`](fmt::Debug) (never a derive), so the value
/// cannot reach a log or panic message through `{:?}`. [`expose`] is the single
/// read path, for the one legitimate consumer that writes the value into the
/// substrate. The type does not derive `Clone`, and no type holding it may derive
/// `Debug`. See `specs/concepts/secret.md ## RedactedSecret`.
///
/// [`expose`]: RedactedSecret::expose
pub struct RedactedSecret(String);

impl RedactedSecret {
    /// Wrap an already-resolved secret token. Adapters apply the canonical trim
    /// before constructing.
    #[must_use]
    pub fn new(secret: String) -> Self {
        Self(secret)
    }

    /// Borrow the underlying token — the single legitimate read path.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for RedactedSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RedactedSecret(***)")
    }
}

impl Drop for RedactedSecret {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

/// Why an apply-time secret resolution failed — a rich, matchable failure, never
/// an opaque string or a bare `io::Error`. See
/// `specs/concepts/secret.md ## SecretResolveError`.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum SecretResolveError {
    /// No secret at the configured location.
    #[error("secret not found: {location}")]
    NotFound {
        /// What was sought, and where.
        location: String,
    },
    /// A backing file looser than owner-only (a mode other than `0600`) — a bare
    /// bearer credential must be owner-only; carries the path and observed mode.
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
    /// An underlying read failed.
    #[error("secret read failed: {detail}")]
    Io {
        /// What went wrong.
        detail: String,
    },
    /// A backend resolver command failed — it could not launch, exited non-zero,
    /// or returned unparseable output.
    #[error("secret backend failed: {detail}")]
    Backend {
        /// What went wrong.
        detail: String,
    },
}

/// The apply-time secret-resolution port (`RFC-unifying-iac` §4).
///
/// Resolve the member secret the store is configured for into a
/// [`RedactedSecret`], or a [`SecretResolveError`] naming why it failed. Sync (a
/// one-shot at apply time) and object-safe (held as `&dyn SecretStore`); adapters
/// live behind it. See `specs/concepts/secret.md ## SecretStore`.
pub trait SecretStore {
    /// Resolve the configured secret into a redacted carrier or a typed failure.
    fn resolve(&self) -> Result<RedactedSecret, SecretResolveError>;
}
