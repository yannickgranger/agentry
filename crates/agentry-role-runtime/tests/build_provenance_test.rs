//! Peer tests for `RunnerBuildProvenance` and `handle_version_flag`
//! (Slice B of EPIC #635).

use agentry_role_runtime::build_provenance::{handle_version_flag, RunnerBuildProvenance};

#[test]
fn runner_build_provenance_current_returns_three_non_empty_fields() {
    let p = RunnerBuildProvenance::current();
    assert!(!p.sha.is_empty(), "sha must be non-empty");
    assert!(!p.built_at.is_empty(), "built_at must be non-empty");
    assert!(!p.version.is_empty(), "version must be non-empty");
}

#[test]
fn runner_build_provenance_sha_is_hex_or_unknown() {
    let p = RunnerBuildProvenance::current();
    let ok = p.sha == "unknown" || p.sha.chars().all(|c| c.is_ascii_hexdigit());
    assert!(
        ok,
        "sha must be either literal \"unknown\" or all-hex; got {:?}",
        p.sha
    );
}

#[test]
fn version_flag_helper_returns_false_without_arg() {
    // The cargo test harness's argv does not contain "--version" at
    // position 1, so the helper should short-circuit to `false` and the
    // runner's normal execution path would proceed.
    assert!(!handle_version_flag());
}
