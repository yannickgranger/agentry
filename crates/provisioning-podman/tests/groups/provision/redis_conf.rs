//! `write_redis_conf`: the auth secret reaches redis via a 0600 host `redis.conf`
//! (`requirepass`), never on argv — the off-argv create mechanism (RFC §6.1).
//! Unix-only (it asserts the file mode). See
//! specs/concepts/provisioning.md ## PodmanProvisioner.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use provisioning_podman::write_redis_conf;

/// A unique temp path for one test case (no external tempfile dep).
fn temp_path(case: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "provisioning-redis-conf-{}-{case}",
        std::process::id()
    ))
}

#[test]
fn writes_requirepass_at_mode_0600() {
    let path = temp_path("conf");
    write_redis_conf(&path, "s3cr3t-token").expect("write conf");

    // The value is a redis double-quoted string (RFC §6.1 byte-identical contract).
    let contents = std::fs::read_to_string(&path).expect("read conf");
    assert_eq!(contents, "requirepass \"s3cr3t-token\"\n");

    let mode = std::fs::metadata(&path)
        .expect("stat conf")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600, "redis.conf must be owner-only, got {mode:o}");

    std::fs::remove_file(&path).ok();
}

#[test]
fn quotes_and_escapes_special_characters() {
    // A token with a space, a backslash, and a double quote must round-trip
    // byte-identically through redis's quoted-string parser — so `\` and `"` are
    // escaped and the whole value is wrapped in double quotes.
    let path = temp_path("conf-escaped");
    write_redis_conf(&path, r#"a b\c"d"#).expect("write conf");

    let contents = std::fs::read_to_string(&path).expect("read conf");
    assert_eq!(contents, "requirepass \"a b\\\\c\\\"d\"\n");

    std::fs::remove_file(&path).ok();
}
