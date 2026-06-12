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

#[test]
fn runner_build_provenance_serialization_is_infallible() {
    // Regression for #1865 slice 3: handle_version_flag retired a
    // .expect() on serde_json::to_string(&provenance) in favour of a
    // documented infallible-by-construction fallback. Verify that
    // RunnerBuildProvenance serialises without error for edge-case field
    // values — empty strings, special JSON characters — so the claimed
    // invariant is structurally verified rather than just documented.
    let cases: &[(&str, &str, &str)] = &[
        ("unknown", "unknown", "0.0.0"),
        ("", "", ""),
        ("abc123def", "2026-06-11T00:00:00Z", "1.2.3"),
        // Fields with JSON-special chars: serde_json must escape them.
        (r#"sha"with"quotes"#, r#"built"at"#, "1.0.0"),
    ];
    for (sha, built_at, version) in cases {
        let p = RunnerBuildProvenance {
            sha: sha.to_string(),
            built_at: built_at.to_string(),
            version: version.to_string(),
        };
        assert!(
            serde_json::to_string(&p).is_ok(),
            "serialization must succeed for sha={sha:?}, built_at={built_at:?}, version={version:?}"
        );
    }
}

#[test]
fn runner_build_provenance_round_trips_through_json() {
    // Serialise + deserialise roundtrip: confirms the JSON produced by
    // handle_version_flag (which Slice C reads via <runner> --version) is
    // structurally correct and survives a parse without data loss.
    let original = RunnerBuildProvenance {
        sha: "deadbeef".to_string(),
        built_at: "2026-06-11T00:00:00Z".to_string(),
        version: "0.42.0".to_string(),
    };
    let Ok(json) = serde_json::to_string(&original) else {
        panic!("serialization must succeed for all-String struct");
    };
    let Ok(decoded) = serde_json::from_str::<RunnerBuildProvenance>(&json) else {
        panic!("deserialization round-trip must succeed for well-formed JSON");
    };
    assert_eq!(decoded, original);
}
