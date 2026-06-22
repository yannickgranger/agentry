//! `FileSecretStore`: resolves from an owner-only file, and maps a loose file, a
//! missing file, and a blank file to the matching typed failures.

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use secret::{SecretResolveError, SecretStore};
use secret_file::FileSecretStore;
use tempfile::tempdir;

fn write_file(dir: &Path, name: &str, body: &str, mode: u32) -> PathBuf {
    let path = dir.join(name);
    let mut file = fs::File::create(&path).expect("create secret file");
    file.write_all(body.as_bytes()).expect("write secret body");
    fs::set_permissions(&path, fs::Permissions::from_mode(mode)).expect("set mode");
    path
}

#[test]
fn resolves_a_0600_file_to_the_trimmed_token() {
    let dir = tempdir().expect("tempdir");
    let path = write_file(dir.path(), "secret", "  hunter2\n", 0o600);
    let resolved = FileSecretStore::new(path).resolve().expect("resolves");
    assert_eq!(resolved.expose(), "hunter2");
}

#[test]
fn refuses_a_file_looser_than_0600() {
    let dir = tempdir().expect("tempdir");
    let path = write_file(dir.path(), "secret", "tok", 0o644);
    match FileSecretStore::new(path)
        .resolve()
        .expect_err("refuses loose file")
    {
        SecretResolveError::PermissionsTooOpen { mode, .. } => assert_eq!(mode, 0o644),
        other => panic!("expected PermissionsTooOpen, got {other:?}"),
    }
}

#[test]
fn missing_file_is_not_found() {
    let dir = tempdir().expect("tempdir");
    let err = FileSecretStore::new(dir.path().join("absent"))
        .resolve()
        .expect_err("missing file");
    assert!(
        matches!(err, SecretResolveError::NotFound { .. }),
        "got {err:?}"
    );
}

#[test]
fn blank_file_is_empty() {
    let dir = tempdir().expect("tempdir");
    let path = write_file(dir.path(), "secret", "   \n", 0o600);
    let err = FileSecretStore::new(path)
        .resolve()
        .expect_err("blank file");
    assert!(matches!(err, SecretResolveError::Empty), "got {err:?}");
}
