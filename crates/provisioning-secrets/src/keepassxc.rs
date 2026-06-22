//! The keepassxc-backed `SecretSource` adapter (RFC §6.1) — the single fenced
//! `keepassxc-cli` call site (`arch-ban-keepassxc-cli-outside-secrets.cypher`).
//! It unlocks the kdbx by a key-file alone (`--no-password --key-file`), reads one
//! entry's `Password` attribute off stdout, and zeroizes that buffer after
//! extraction. See `specs/concepts/provisioning.md ## KeepassxcSecretSource`.

use std::path::PathBuf;
use std::process::Command;

use provisioning::{RedactedPassword, SecretError, SecretSource};
use zeroize::Zeroize;

use crate::enforce_owner_only;

/// The `SecretSource` adapter that resolves a secret from a keepassxc database
/// unlocked by a key-file alone. It refuses a key-file or kdbx looser than 0600,
/// shells `keepassxc-cli` to read the entry's `Password` off stdout, and zeroizes
/// the stdout buffer after extraction. See
/// `specs/concepts/provisioning.md ## KeepassxcSecretSource`.
pub struct KeepassxcSecretSource {
    kdbx: PathBuf,
    key_file: PathBuf,
    entry: String,
}

impl KeepassxcSecretSource {
    /// A source that reads `entry`'s password from `kdbx`, unlocked by `key_file`.
    #[must_use]
    pub fn new(
        kdbx: impl Into<PathBuf>,
        key_file: impl Into<PathBuf>,
        entry: impl Into<String>,
    ) -> Self {
        Self {
            kdbx: kdbx.into(),
            key_file: key_file.into(),
            entry: entry.into(),
        }
    }

    /// Borrow a path as UTF-8 for the argv, mapping a non-UTF-8 path to `Backend`.
    fn path_arg<'a>(path: &'a std::path::Path, what: &str) -> Result<&'a str, SecretError> {
        path.to_str().ok_or_else(|| SecretError::Backend {
            detail: format!("{what} path is not valid UTF-8"),
        })
    }
}

impl SecretSource for KeepassxcSecretSource {
    fn resolve(&self) -> Result<RedactedPassword, SecretError> {
        // Both the key-file and the kdbx are bearer credentials (the key-file
        // unlocks the kdbx alone), so refuse either looser than 0600 before any
        // shell-out. The key-file is checked first.
        enforce_owner_only(&self.key_file)?;
        enforce_owner_only(&self.kdbx)?;

        let key_file = Self::path_arg(&self.key_file, "key-file")?;
        let kdbx = Self::path_arg(&self.kdbx, "kdbx")?;

        let output = Command::new("keepassxc-cli")
            .args([
                "show",
                "--quiet",
                "--no-password",
                "--key-file",
                key_file,
                "--attributes",
                "Password",
                kdbx,
                &self.entry,
            ])
            .output()
            .map_err(|e| SecretError::Backend {
                detail: format!("keepassxc-cli could not be launched: {e}"),
            })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(SecretError::Backend {
                detail: format!("keepassxc-cli exited {}: {}", output.status, stderr.trim()),
            });
        }

        let mut stdout = output.stdout;
        let extracted = std::str::from_utf8(&stdout)
            .map(|s| s.trim().to_string())
            .map_err(|_| SecretError::Backend {
                detail: "keepassxc-cli output was not valid UTF-8".to_string(),
            });
        stdout.zeroize();

        let token = extracted?;
        if token.is_empty() {
            return Err(SecretError::Empty);
        }
        Ok(RedactedPassword::new(token))
    }
}
