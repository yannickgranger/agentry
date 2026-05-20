#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use orchestrator_runtime::intake_validation::{
    ensure_target_extracted, parse_ls_remote_sha, EnsureExtractedOutcome, EnsureExtractedRequest,
};
use orchestrator_types::CommitSha;
use std::str::FromStr;
use tempfile::tempdir;

// Valid 40-char lowercase-hex SHAs for the cache-marker tests. A branch name
// like "develop" would not parse to a `CommitSha`, which is the audit-F1 fence
// the type now enforces.
const SHA_A: &str = "0123456789abcdef0123456789abcdef01234567";
const SHA_B: &str = "abcdef0123456789abcdef0123456789abcdef01";

fn sha(s: &str) -> CommitSha {
    CommitSha::from_str(s).expect("valid 40-char hex sha")
}

#[test]
fn cache_hit_when_marker_matches_sha() {
    let work_root = tempdir().unwrap();
    let slug = "yg_test"; // matches sanitize_target_repo_slug("yg/test")
    let db_dir = work_root.path().join("cfdb").join(slug);
    std::fs::create_dir_all(&db_dir).unwrap();
    std::fs::write(
        db_dir.join(format!("{slug}.head_sha")),
        format!("{SHA_A}\n"),
    )
    .unwrap();
    // also touch an empty keyspace so cache_hit doesn't trip on missing data
    std::fs::write(db_dir.join(format!("{slug}.json")), "{}").unwrap();

    let req = EnsureExtractedRequest {
        target_repo: "yg/test".into(),
        head_sha: sha(SHA_A),
        base_branch: "develop".into(),
        clone_url: "https://example.invalid/yg/test.git".into(),
        cache_root: work_root.path().to_path_buf(),
    };

    match ensure_target_extracted(&req) {
        EnsureExtractedOutcome::CacheHit => {}
        other => panic!("expected CacheHit, got {other:?}"),
    }
}

#[test]
fn miss_when_marker_sha_differs() {
    let work_root = tempdir().unwrap();
    let slug = "yg_test";
    let db_dir = work_root.path().join("cfdb").join(slug);
    std::fs::create_dir_all(&db_dir).unwrap();
    std::fs::write(
        db_dir.join(format!("{slug}.head_sha")),
        format!("{SHA_A}\n"),
    )
    .unwrap();

    // No live network in tests; we can't actually run git clone. The expected
    // outcome here is Failed (clone or cfdb spawn fails). The test just
    // confirms that cache miss does NOT short-circuit to CacheHit.
    let req = EnsureExtractedRequest {
        target_repo: "yg/test".into(),
        head_sha: sha(SHA_B),
        base_branch: "develop".into(),
        clone_url: "https://localhost:1/will-not-resolve.git".into(),
        cache_root: work_root.path().to_path_buf(),
    };

    match ensure_target_extracted(&req) {
        EnsureExtractedOutcome::CacheHit => panic!("must NOT cache-hit on sha mismatch"),
        EnsureExtractedOutcome::Extracted { .. } | EnsureExtractedOutcome::Failed { .. } => {}
    }
}

#[test]
fn cache_miss_returns_failed_when_clone_url_unreachable() {
    let work_root = tempdir().unwrap();
    let req = EnsureExtractedRequest {
        target_repo: "yg/never_existed".into(),
        head_sha: sha(SHA_A),
        base_branch: "develop".into(),
        clone_url: "https://localhost:1/never-existed.git".into(),
        cache_root: work_root.path().to_path_buf(),
    };
    match ensure_target_extracted(&req) {
        EnsureExtractedOutcome::Failed { reason } => {
            assert!(!reason.is_empty(), "Failed reason must be non-empty");
        }
        other => panic!("expected Failed for unreachable clone, got {other:?}"),
    }
}

// Type-level fence: `head_sha` is a `CommitSha`, not a `String`. Constructing
// the request below compiles only because the field is fed a parsed
// `CommitSha`; assigning a bare branch string would fail to compile, which is
// the audit-F1 guarantee (#736). This is the required peer assertion.
#[test]
fn request_head_sha_field_is_commit_sha() {
    let req = EnsureExtractedRequest {
        target_repo: "yg/test".into(),
        head_sha: CommitSha::from_str(SHA_A).unwrap(),
        base_branch: "develop".into(),
        clone_url: "https://example.invalid/yg/test.git".into(),
        cache_root: std::env::temp_dir(),
    };
    assert_eq!(req.head_sha.as_str(), SHA_A);
}

// Parse path of `resolve_commit_sha`, exercised without a live remote via the
// extracted `parse_ls_remote_sha` helper.
#[test]
fn parse_ls_remote_sha_takes_leading_token_of_first_line() {
    let stdout = format!("{SHA_A}\trefs/heads/develop\n");
    let parsed = parse_ls_remote_sha(&stdout).expect("valid ls-remote line parses");
    assert_eq!(parsed.as_str(), SHA_A);
}

#[test]
fn parse_ls_remote_sha_rejects_empty_output() {
    assert!(
        parse_ls_remote_sha("").is_err(),
        "empty ls-remote output must be an error, not a panic"
    );
}

#[test]
fn parse_ls_remote_sha_rejects_non_sha_token() {
    assert!(
        parse_ls_remote_sha("not-a-sha\trefs/heads/develop\n").is_err(),
        "a non-hex / wrong-length leading token must fail to parse"
    );
}
