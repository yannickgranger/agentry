//! Parse-path coverage for `resolve_commit_sha`, exercised without a live
//! remote via the extracted `parse_ls_remote_sha` helper. The
//! `ensure_target_extracted` cache/extraction cases this file once also held
//! moved to `materialization_test.rs` when intake switched to `materialize()`.

use orchestrator_runtime::intake_validation::parse_ls_remote_sha;

// A valid 40-char lowercase-hex SHA. A branch name like "develop" would not
// parse to a `CommitSha`, which is the audit-F1 fence the type enforces.
const SHA_A: &str = "0123456789abcdef0123456789abcdef01234567";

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
