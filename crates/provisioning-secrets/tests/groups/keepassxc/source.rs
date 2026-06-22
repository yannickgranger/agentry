//! `KeepassxcSecretSource`: refuses a key-file or kdbx looser than 0600, maps a
//! missing file to `NotFound`, and maps a non-zero / unlaunchable `keepassxc-cli`
//! to `Backend`. The pre-exec guards run before any shell-out, so they are
//! deterministic regardless of whether keepassxc-cli is installed; the Backend
//! case is deterministic too (a bogus kdbx fails whether the binary is absent —
//! launch error — or present — non-zero exit). The happy-path round-trip against a
//! real kdbx is a manual / live demo (keepassxc-cli is not in the verifier
//! container). Unix-only (it exercises file modes). See
//! specs/concepts/provisioning.md ## KeepassxcSecretSource.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use provisioning::{SecretError, SecretSource};
use provisioning_secrets::KeepassxcSecretSource;

/// A unique temp path for one test case (no external tempfile dep). The caller
/// writes + chmods it and removes it at the end.
fn temp_path(case: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "provisioning-keepassxc-{}-{case}",
        std::process::id()
    ))
}

/// Write `contents` to `path` at `mode`.
fn write_at_mode(path: &Path, contents: &str, mode: u32) {
    std::fs::write(path, contents).expect("write temp file");
    let mut perms = std::fs::metadata(path)
        .expect("stat temp file")
        .permissions();
    perms.set_mode(mode);
    std::fs::set_permissions(path, perms).expect("chmod temp file");
}

#[test]
fn refuses_group_readable_key_file() {
    let key = temp_path("loose-key");
    let kdbx = temp_path("ok-kdbx-a");
    write_at_mode(&key, "key-material", 0o644);
    write_at_mode(&kdbx, "not-really-a-kdbx", 0o600);
    let err = KeepassxcSecretSource::new(&kdbx, &key, "redis")
        .resolve()
        .expect_err("loose key-file refused");
    assert!(
        matches!(err, SecretError::PermissionsTooOpen { mode, .. } if mode == 0o644),
        "expected PermissionsTooOpen(0644), got {err:?}"
    );
    std::fs::remove_file(&key).ok();
    std::fs::remove_file(&kdbx).ok();
}

#[test]
fn refuses_group_readable_kdbx() {
    let key = temp_path("ok-key");
    let kdbx = temp_path("loose-kdbx");
    write_at_mode(&key, "key-material", 0o600);
    write_at_mode(&kdbx, "not-really-a-kdbx", 0o644);
    let err = KeepassxcSecretSource::new(&kdbx, &key, "redis")
        .resolve()
        .expect_err("loose kdbx refused");
    assert!(
        matches!(err, SecretError::PermissionsTooOpen { mode, .. } if mode == 0o644),
        "expected PermissionsTooOpen(0644), got {err:?}"
    );
    std::fs::remove_file(&key).ok();
    std::fs::remove_file(&kdbx).ok();
}

#[test]
fn missing_key_file_is_not_found() {
    let key = temp_path("absent-key");
    let kdbx = temp_path("ok-kdbx-b");
    std::fs::remove_file(&key).ok();
    write_at_mode(&kdbx, "not-really-a-kdbx", 0o600);
    let err = KeepassxcSecretSource::new(&kdbx, &key, "redis")
        .resolve()
        .expect_err("absent key-file refused");
    assert!(matches!(err, SecretError::NotFound { .. }), "got {err:?}");
    std::fs::remove_file(&kdbx).ok();
}

#[test]
fn bogus_kdbx_yields_backend_error() {
    let key = temp_path("ok-key-c");
    let kdbx = temp_path("bogus-kdbx");
    write_at_mode(&key, "key-material", 0o600);
    write_at_mode(&kdbx, "not-really-a-kdbx", 0o600);
    // Both guards pass; the shell-out then fails — keepassxc-cli either is absent
    // (launch error) or rejects the non-kdbx (non-zero exit). Either is Backend.
    let err = KeepassxcSecretSource::new(&kdbx, &key, "redis")
        .resolve()
        .expect_err("bogus kdbx refused");
    assert!(matches!(err, SecretError::Backend { .. }), "got {err:?}");
    std::fs::remove_file(&key).ok();
    std::fs::remove_file(&kdbx).ok();
}
