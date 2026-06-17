//! Composition-root selection of the apply-time `SecretSource` backend (RFC §6.1):
//! the operator picks `FileSource` (`--redis-password-file`) XOR
//! `KeepassxcSecretSource` (`--keepassxc-db` + `--keepassxc-key-file` +
//! `--keepassxc-entry`), or none when no declared instance requires auth. The engine
//! receives a resolved secret, never a backend choice — so this selection lives at
//! the composition root, kept out of `main` so the conflict rules are unit-testable
//! without a process. See `specs/concepts/provisioning.md ## SecretSource`.

use std::path::Path;

use provisioning::SecretSource;
use provisioning_secrets::{FileSource, KeepassxcSecretSource};

/// Pick the apply-time secret backend from the CLI flags: `FileSource` when
/// `--redis-password-file` is given; `KeepassxcSecretSource` when all three
/// `--keepassxc-*` flags are given; `None` when none is configured (an
/// `requires_auth` instance then fails to converge / `Degraded`s, as documented).
/// Specifying both backends — or the keepassxc flags partially — is a usage `Err`.
/// The adapter is constructed but not resolved here; resolution is the caller's.
pub fn resolve_secret_source(
    redis_password_file: Option<&Path>,
    keepassxc_db: Option<&Path>,
    keepassxc_key_file: Option<&Path>,
    keepassxc_entry: Option<&str>,
) -> Result<Option<Box<dyn SecretSource>>, String> {
    let keepassxc_any =
        keepassxc_db.is_some() || keepassxc_key_file.is_some() || keepassxc_entry.is_some();

    if redis_password_file.is_some() && keepassxc_any {
        return Err(
            "specify either --redis-password-file or the --keepassxc-* flags, not both".to_string(),
        );
    }
    if let Some(path) = redis_password_file {
        return Ok(Some(Box::new(FileSource::new(path))));
    }
    match (keepassxc_db, keepassxc_key_file, keepassxc_entry) {
        (Some(db), Some(key_file), Some(entry)) => Ok(Some(Box::new(KeepassxcSecretSource::new(
            db, key_file, entry,
        )))),
        (None, None, None) => Ok(None),
        _ => Err(
            "--keepassxc-db, --keepassxc-key-file, and --keepassxc-entry must be given together"
                .to_string(),
        ),
    }
}
