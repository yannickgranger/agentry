//! A file-backed adapter for the Secret hexagon's [`SecretStore`] port: resolve a
//! member secret from a single owner-only file on the host. See
//! `specs/concepts/secret.md ## FileSecretStore`.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use secret::{RedactedSecret, SecretResolveError, SecretStore};

/// Resolves a secret from one owner-only file: the trimmed file contents are the
/// token. Refuses any file looser than mode `0600` — a bare bearer credential
/// must be owner-only. See `specs/concepts/secret.md ## FileSecretStore`.
pub struct FileSecretStore {
    path: PathBuf,
}

impl FileSecretStore {
    /// Configure the store for the secret file at `path`.
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

impl SecretStore for FileSecretStore {
    fn resolve(&self) -> Result<RedactedSecret, SecretResolveError> {
        let location = self.path.display().to_string();
        let metadata = match fs::metadata(&self.path) {
            Ok(metadata) => metadata,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Err(SecretResolveError::NotFound { location });
            }
            Err(err) => {
                return Err(SecretResolveError::Io {
                    detail: err.to_string(),
                });
            }
        };

        let mode = metadata.permissions().mode() & 0o777;
        if mode != 0o600 {
            return Err(SecretResolveError::PermissionsTooOpen {
                path: location,
                mode,
            });
        }

        let raw = fs::read_to_string(&self.path).map_err(|err| SecretResolveError::Io {
            detail: err.to_string(),
        })?;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(SecretResolveError::Empty);
        }
        Ok(RedactedSecret::new(trimmed.to_string()))
    }
}
