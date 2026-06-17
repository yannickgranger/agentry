//! `FileSource`: refuses any mode other than 0600, trims the token, and maps a
//! missing or empty file to a typed `SecretError`. Unix-only (it exercises file
//! modes). See specs/concepts/provisioning.md ## FileSource.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use provisioning::{SecretError, SecretSource};
use provisioning_secrets::FileSource;

/// A unique temp path for one test case (no external tempfile dep). The caller
/// writes + chmods it and removes it at the end.
fn temp_path(case: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "provisioning-secrets-{}-{case}",
        std::process::id()
    ))
}

/// Write `contents` to `path` at `mode`.
fn write_at_mode(path: &Path, contents: &str, mode: u32) {
    std::fs::write(path, contents).expect("write temp secret");
    let mut perms = std::fs::metadata(path)
        .expect("stat temp secret")
        .permissions();
    perms.set_mode(mode);
    std::fs::set_permissions(path, perms).expect("chmod temp secret");
}

#[test]
fn resolves_a_0600_file_trimmed() {
    let path = temp_path("ok-0600");
    write_at_mode(&path, "  s3cr3t-token\n", 0o600);
    let pw = FileSource::new(&path).resolve().expect("0600 resolves");
    assert_eq!(pw.expose(), "s3cr3t-token");
    std::fs::remove_file(&path).ok();
}

#[test]
fn refuses_a_group_readable_file() {
    let path = temp_path("loose-0644");
    write_at_mode(&path, "s3cr3t\n", 0o644);
    let err = FileSource::new(&path).resolve().expect_err("0644 refused");
    assert!(
        matches!(err, SecretError::PermissionsTooOpen { mode, .. } if mode == 0o644),
        "expected PermissionsTooOpen(0644), got {err:?}"
    );
    std::fs::remove_file(&path).ok();
}

#[test]
fn missing_file_is_not_found() {
    let path = temp_path("absent");
    std::fs::remove_file(&path).ok();
    let err = FileSource::new(&path)
        .resolve()
        .expect_err("absent refused");
    assert!(matches!(err, SecretError::NotFound { .. }), "got {err:?}");
}

#[test]
fn empty_file_is_empty_error() {
    let path = temp_path("empty-0600");
    write_at_mode(&path, "   \n", 0o600);
    let err = FileSource::new(&path).resolve().expect_err("empty refused");
    assert!(matches!(err, SecretError::Empty), "got {err:?}");
    std::fs::remove_file(&path).ok();
}
