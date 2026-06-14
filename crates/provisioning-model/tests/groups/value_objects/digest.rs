//! Behaviour of the self-validating `Digest` value object.
//! See specs/concepts/provisioning.md ## Digest.

use provisioning_model::Digest;

/// A well-formed sha256 digest: 64 lowercase hex characters.
const VALID_HEX: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn valid() -> String {
    format!("sha256:{VALID_HEX}")
}

#[test]
fn parse_accepts_well_formed_sha256() {
    let d = Digest::parse(&valid()).expect("well-formed sha256 must parse");
    assert_eq!(d.algorithm(), "sha256");
    assert_eq!(d.hex(), VALID_HEX);
}

#[test]
fn parse_rejects_wrong_algorithm_md5() {
    // md5 hex is 32 chars; the algorithm gate rejects it regardless of length.
    let s = "md5:0123456789abcdef0123456789abcdef";
    assert!(Digest::parse(s).is_none());
}

#[test]
fn parse_rejects_wrong_algorithm_sha512() {
    // A 128-char sha512 hex with the sha512 algorithm: only sha256 is accepted.
    let hex512 = "0123456789abcdef".repeat(8);
    let s = format!("sha512:{hex512}");
    assert!(Digest::parse(&s).is_none());
}

#[test]
fn parse_rejects_hex_too_short() {
    // 63 hex chars — one short of 64.
    let s = format!("sha256:{}", &VALID_HEX[..63]);
    assert!(Digest::parse(&s).is_none());
}

#[test]
fn parse_rejects_hex_too_long() {
    // 65 hex chars — one over 64.
    let s = format!("sha256:{VALID_HEX}f");
    assert!(Digest::parse(&s).is_none());
}

#[test]
fn parse_rejects_uppercase_hex() {
    let s = format!("sha256:{}", VALID_HEX.to_uppercase());
    assert!(Digest::parse(&s).is_none());
}

#[test]
fn parse_rejects_non_hex_chars() {
    // 64 chars but with a 'g' (out of the a-f hex range).
    let mut bad = String::from("g");
    bad.push_str(&VALID_HEX[1..]);
    assert_eq!(bad.len(), 64, "test fixture must still be 64 chars");
    let s = format!("sha256:{bad}");
    assert!(Digest::parse(&s).is_none());
}

#[test]
fn parse_rejects_missing_colon() {
    let s = format!("sha256{VALID_HEX}");
    assert!(Digest::parse(&s).is_none());
}

#[test]
fn parse_rejects_empty() {
    assert!(Digest::parse("").is_none());
}

#[test]
fn display_renders_algorithm_colon_hex() {
    let d = Digest::parse(&valid()).expect("parse");
    assert_eq!(format!("{d}"), valid());
}

#[test]
fn serialises_to_bare_string() {
    let d = Digest::parse(&valid()).expect("parse");
    let json = serde_json::to_string(&d).expect("serialize");
    // Bare JSON string, e.g. "sha256:0123...": the algorithm:hex form quoted.
    assert_eq!(json, format!("\"{}\"", valid()));
}

#[test]
fn deserialises_from_bare_string() {
    let json = format!("\"{}\"", valid());
    let d: Digest = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(d.algorithm(), "sha256");
    assert_eq!(d.hex(), VALID_HEX);
}

#[test]
fn serde_round_trips() {
    let d = Digest::parse(&valid()).expect("parse");
    let json = serde_json::to_string(&d).expect("serialize");
    let back: Digest = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, d);
}

#[test]
fn deserialise_rejects_malformed_string() {
    let json = "\"md5:deadbeef\"";
    assert!(serde_json::from_str::<Digest>(json).is_err());
}
