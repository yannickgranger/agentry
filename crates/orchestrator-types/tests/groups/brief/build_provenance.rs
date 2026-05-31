//! Peer tests for `BuildProvenance` (Slice A of EPIC #635).

use orchestrator_types::{BuildProvenance, MARKER_KEY};

#[test]
fn build_provenance_current_returns_three_non_empty_fields() {
    let p = BuildProvenance::current();
    assert!(!p.sha.is_empty(), "sha must be non-empty");
    assert!(!p.built_at.is_empty(), "built_at must be non-empty");
    assert!(!p.version.is_empty(), "version must be non-empty");
}

#[test]
fn marker_key_is_canonical() {
    assert_eq!(MARKER_KEY, "agentry:daemon:build_provenance");
}

#[test]
fn build_provenance_sha_is_hex_or_unknown_in_local_build() {
    let p = BuildProvenance::current();
    let ok = p.sha == "unknown" || p.sha.chars().all(|c| c.is_ascii_hexdigit());
    assert!(
        ok,
        "sha must be either literal \"unknown\" or all-hex; got {:?}",
        p.sha
    );
}
