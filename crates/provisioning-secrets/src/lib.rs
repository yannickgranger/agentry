//! Apply-time `SecretSource` adapters for the Provisioning context (RFC §6.1) —
//! the concrete backends the composition root picks per deployment. The engine
//! (`provisioning`) owns the `SecretSource` port plus the `RedactedPassword` /
//! `SecretError` contract; this crate owns the adapters (`FileSource` here,
//! `KeepassxcSecretSource` in `keepassxc.rs`). It is isolated as its own
//! micro-crate so a backend's process literal — the `keepassxc-cli` call site,
//! fenced to `keepassxc.rs` — earns a single fenced exemption rather than bolting
//! onto `provisioning-podman`. See `specs/concepts/provisioning.md ## FileSource`.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use provisioning::{RedactedPassword, SecretError, SecretSource};

mod keepassxc;
pub use keepassxc::KeepassxcSecretSource;

/// The `SecretSource` adapter that reads the secret from a caller-supplied file
/// path — today's `--redis-password-file`. It refuses any mode other than 0600
/// (mirroring the signing-key refusal), applies the canonical trim, and returns a
/// `RedactedPassword`. See `specs/concepts/provisioning.md ## FileSource`.
pub struct FileSource {
    path: PathBuf,
}

impl FileSource {
    /// A `FileSource` that reads its secret from `path`.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }
}

impl SecretSource for FileSource {
    fn resolve(&self) -> Result<RedactedPassword, SecretError> {
        enforce_owner_only(&self.path)?;
        let raw = read_secret_file(&self.path)?;
        let token = raw.trim();
        if token.is_empty() {
            return Err(SecretError::Empty);
        }
        Ok(RedactedPassword::new(token.to_string()))
    }
}

/// Read the file, mapping a missing file to `NotFound` and any other read error to
/// `Io`.
fn read_secret_file(path: &Path) -> Result<String, SecretError> {
    match std::fs::read_to_string(path) {
        Ok(contents) => Ok(contents),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(SecretError::NotFound {
            location: path.display().to_string(),
        }),
        Err(e) => Err(SecretError::Io {
            detail: e.to_string(),
        }),
    }
}

/// Refuse a secret file whose mode is anything other than 0600 (owner rw only) —
/// the bare bearer credential's 0600 + not-in-git status is its entire lock,
/// mirroring `load_signing_key`'s refusal. A no-op on non-unix. Shared with the
/// keepassxc adapter (which stats both its key-file and its kdbx).
#[cfg(unix)]
pub(crate) fn enforce_owner_only(path: &Path) -> Result<(), SecretError> {
    use std::os::unix::fs::PermissionsExt;
    let meta = std::fs::metadata(path).map_err(|e| map_stat_error(path, &e))?;
    let mode = meta.permissions().mode() & 0o777;
    if mode != 0o600 {
        return Err(SecretError::PermissionsTooOpen {
            path: path.display().to_string(),
            mode,
        });
    }
    Ok(())
}

#[cfg(not(unix))]
pub(crate) fn enforce_owner_only(_path: &Path) -> Result<(), SecretError> {
    Ok(())
}

/// Map a stat failure to `NotFound` (missing) or `Io` (anything else).
#[cfg(unix)]
fn map_stat_error(path: &Path, e: &std::io::Error) -> SecretError {
    if e.kind() == std::io::ErrorKind::NotFound {
        SecretError::NotFound {
            location: path.display().to_string(),
        }
    } else {
        SecretError::Io {
            detail: e.to_string(),
        }
    }
}
