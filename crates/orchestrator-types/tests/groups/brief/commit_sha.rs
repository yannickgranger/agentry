use orchestrator_types::{CommitSha, CommitShaParseError};
use std::str::FromStr;

const VALID: &str = "0123456789abcdef0123456789abcdef01234567";

#[test]
fn valid_lowercase_hex_parses_and_round_trips() {
    let sha = CommitSha::from_str(VALID).expect("parse");
    assert_eq!(sha.as_str(), VALID);
    // Display round-trip.
    assert_eq!(format!("{sha}"), VALID);
    // serde round-trip.
    let json = serde_json::to_string(&sha).expect("serialize");
    assert_eq!(json, format!("\"{VALID}\""));
    let back: CommitSha = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, sha);
}

// Audit F1 fence: a branch name must NOT construct a CommitSha.
#[test]
fn branch_name_develop_is_rejected() {
    let err = CommitSha::from_str("develop").expect_err("must reject");
    assert_eq!(err, CommitShaParseError::WrongLength { actual: 7 });
}

#[test]
fn uppercase_hex_is_rejected() {
    let upper = VALID.to_uppercase();
    let err = CommitSha::from_str(&upper).expect_err("must reject");
    assert!(matches!(
        err,
        CommitShaParseError::NonLowercaseHexByte { .. }
    ));
}

#[test]
fn short_hash_is_rejected_with_wrong_length() {
    let short = &VALID[..39];
    let err = CommitSha::from_str(short).expect_err("must reject");
    assert_eq!(err, CommitShaParseError::WrongLength { actual: 39 });
}

#[test]
fn long_hash_is_rejected_with_wrong_length() {
    let long = format!("{VALID}a");
    assert_eq!(long.len(), 41);
    let err = CommitSha::from_str(&long).expect_err("must reject");
    assert_eq!(err, CommitShaParseError::WrongLength { actual: 41 });
}

#[test]
fn empty_string_is_rejected_with_wrong_length() {
    let err = CommitSha::from_str("").expect_err("must reject");
    assert_eq!(err, CommitShaParseError::WrongLength { actual: 0 });
}

#[test]
fn non_hex_byte_is_rejected_with_position() {
    // 40 chars, last byte is `g` which is not a hex digit.
    let bad = "0123456789abcdef0123456789abcdef0123456g";
    assert_eq!(bad.len(), 40);
    let err = CommitSha::from_str(bad).expect_err("must reject");
    assert_eq!(
        err,
        CommitShaParseError::NonLowercaseHexByte {
            position: 39,
            byte: 'g',
        }
    );
}

#[test]
fn deserialize_of_invalid_sha_fails() {
    let result: Result<CommitSha, _> = serde_json::from_str("\"develop\"");
    assert!(result.is_err());
}
