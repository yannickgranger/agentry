//! Hermetic tests for the SHA-keyed snapshot path identity used by
//! `captain ground --target-repo`. `snapshot_root` is pure (no I/O) so
//! each case can verify the `<cache_root>/<slug>/<commit_sha>` layout
//! without any filesystem or network access — safe to run in parallel.

use orchestrator_runtime::materialization::snapshot_root;
use orchestrator_types::CommitSha;
use std::path::{Path, PathBuf};
use std::str::FromStr;

fn sha(s: &str) -> CommitSha {
    CommitSha::from_str(s).expect("test SHA must be valid")
}

#[test]
fn snapshot_root_produces_slug_sha_path() {
    let cache_root = Path::new("/cache");
    let commit_sha = sha("a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2");
    let got = snapshot_root(cache_root, "yg_glean", &commit_sha);
    assert_eq!(
        got,
        PathBuf::from("/cache/yg_glean/a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2")
    );
}

#[test]
fn snapshot_root_cfdb_subdir() {
    let cache_root = Path::new("/var/cache/agentry/materialization");
    let commit_sha = sha("deadbeefdeadbeefdeadbeefdeadbeefdeadbeef");
    let root = snapshot_root(cache_root, "yg_agentry", &commit_sha);
    assert_eq!(
        root.join("cfdb").join("yg_agentry.json"),
        PathBuf::from(
            "/var/cache/agentry/materialization/yg_agentry/deadbeefdeadbeefdeadbeefdeadbeefdeadbeef/cfdb/yg_agentry.json"
        )
    );
}

#[test]
fn snapshot_root_different_shas_give_different_roots() {
    let cache_root = Path::new("/cache");
    let sha1 = sha("1111111111111111111111111111111111111111");
    let sha2 = sha("2222222222222222222222222222222222222222");
    let root1 = snapshot_root(cache_root, "yg_glean", &sha1);
    let root2 = snapshot_root(cache_root, "yg_glean", &sha2);
    assert_ne!(root1, root2);
}
