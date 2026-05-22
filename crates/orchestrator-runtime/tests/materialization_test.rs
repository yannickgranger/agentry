#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

//! Peer test for `materialization` — covers the pure/path logic that does not
//! need a live clone: the per-(slug, sha) root computation, the
//! `Materialization` field round-trip, and the cache-hit short-circuit (a
//! matching `done` marker returns `Cached` without spawning git/cfdb).

use orchestrator_runtime::materialization::{
    materialize, snapshot_root, Materialization, MaterializeOutcome,
};
use orchestrator_types::CommitSha;
use std::path::Path;
use std::str::FromStr;
use tempfile::tempdir;

// A valid 40-char lowercase-hex SHA. A branch name like "develop" would not
// parse to a `CommitSha`, which is the audit-F1 fence the type enforces.
const SHA_A: &str = "0123456789abcdef0123456789abcdef01234567";

fn sha(s: &str) -> CommitSha {
    CommitSha::from_str(s).expect("valid 40-char hex sha")
}

// (a) The computed snapshot root is `cache_root/<slug>/<sha>`.
#[test]
fn snapshot_root_is_cache_root_slug_sha() {
    let cache_root = Path::new("/cache");
    let slug = "yg_agentry";
    let root = snapshot_root(cache_root, slug, &sha(SHA_A));
    assert_eq!(root, cache_root.join(slug).join(SHA_A));
}

// (b) A `Materialization` round-trips its fields.
#[test]
fn materialization_round_trips_fields() {
    let root = Path::new("/cache").join("yg_agentry").join(SHA_A);
    let m = Materialization {
        commit_sha: sha(SHA_A),
        root: root.clone(),
        slug: "yg_agentry".to_string(),
    };
    assert_eq!(m.commit_sha.as_str(), SHA_A);
    assert_eq!(m.root, root);
    assert_eq!(m.slug, "yg_agentry");
}

// (c) A pre-existing marker holding the matching SHA short-circuits to
// `Cached` without invoking git/cfdb. The clone_url is a deliberately
// non-routable address: reaching it would mean the cache-hit guard failed.
#[test]
fn matching_marker_returns_cached_without_network() {
    let cache_root = tempdir().unwrap();
    let slug = "yg_test"; // sanitize_target_repo_slug("yg/test")
    let commit_sha = sha(SHA_A);
    let root = cache_root.path().join(slug).join(SHA_A);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("done"), SHA_A).unwrap();

    match materialize(
        "yg/test",
        "develop",
        "https://localhost:1/will-not-resolve.git",
        &commit_sha,
        cache_root.path(),
    ) {
        MaterializeOutcome::Cached { materialization } => {
            assert_eq!(materialization.commit_sha.as_str(), SHA_A);
            assert_eq!(materialization.root, root);
        }
        other => panic!("expected Cached on matching marker, got {other:?}"),
    }
}
