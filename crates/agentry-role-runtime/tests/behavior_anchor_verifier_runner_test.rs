//! Unit tests for the behavior-anchor-verifier pure helpers (EPIC #701 E2).
//!
//! The runner binary itself spawns `git` and `cargo` against /tmp/proof-tree —
//! integration-level concerns that need a fixture repo at two SHAs (out of
//! scope for this slice; E3's BugFix topology exercises that path). These
//! tests cover the bundle-parsing helper that lives in the lib crate.
//!
//! Per PR #295 (separate file per arch ban), tests live outside `src/` so the
//! inline-cfg-test ban (`.cfdb/queries/arch-ban-inline-cfg-test-in-src.cypher`)
//! has nothing to flag.

use agentry_role_runtime::behavior_anchor::{collect_behavior_anchors, derive_cargo_test_target};
use orchestrator_types::contract::AssertionAnchor;
use serde_json::json;
use std::path::{Path, PathBuf};

#[test]
fn no_contract_yields_empty_anchors() {
    let bundle = json!({"brief": {"payload": {}}});
    assert!(collect_behavior_anchors(&bundle).is_empty());
}

#[test]
fn empty_assertions_yields_empty_anchors() {
    let bundle = json!({
        "brief": {
            "contract": {
                "brief_id": "brf_test",
                "assertions": [],
                "precursor_artifacts": [],
            }
        }
    });
    assert!(collect_behavior_anchors(&bundle).is_empty());
}

#[test]
fn cfdb_and_spec_concept_anchors_filtered_out() {
    let bundle = json!({
        "brief": {
            "contract": {
                "brief_id": "brf_test",
                "assertions": [
                    {
                        "id": "A1",
                        "prose": "qname exists",
                        "anchor": {"kind": "cfdb", "qname": "some::qname"}
                    },
                    {
                        "id": "A2",
                        "prose": "spec section exists",
                        "anchor": {
                            "kind": "spec_concept",
                            "path": "specs/concepts/foo.md",
                            "section": "Foo"
                        }
                    }
                ],
                "precursor_artifacts": [],
            }
        }
    });
    assert!(collect_behavior_anchors(&bundle).is_empty());
}

#[test]
fn single_behavior_anchor_parsed() {
    let bundle = json!({
        "brief": {
            "contract": {
                "brief_id": "brf_test",
                "assertions": [
                    {
                        "id": "A1",
                        "prose": "regression test passes",
                        "anchor": {
                            "kind": "behavior",
                            "tool": "cargo",
                            "test_path": "crates/x/tests/y.rs",
                            "test_name": "z"
                        }
                    }
                ],
                "precursor_artifacts": [],
            }
        }
    });
    let anchors = collect_behavior_anchors(&bundle);
    assert_eq!(anchors.len(), 1);
    match &anchors[0] {
        AssertionAnchor::Behavior {
            tool,
            test_path,
            test_name,
        } => {
            assert_eq!(tool, "cargo");
            assert_eq!(test_path, &PathBuf::from("crates/x/tests/y.rs"));
            assert_eq!(test_name, "z");
        }
        other => panic!("expected Behavior anchor, got {other:?}"),
    }
}

#[test]
fn multiple_behavior_anchors_preserve_order() {
    let bundle = json!({
        "brief": {
            "contract": {
                "brief_id": "brf_test",
                "assertions": [
                    {
                        "id": "A1",
                        "prose": "first",
                        "anchor": {
                            "kind": "behavior",
                            "tool": "cargo",
                            "test_path": "crates/a/tests/a.rs",
                            "test_name": "first_test"
                        }
                    },
                    {
                        "id": "A2",
                        "prose": "second",
                        "anchor": {
                            "kind": "behavior",
                            "tool": "cargo",
                            "test_path": "crates/b/tests/b.rs",
                            "test_name": "second_test"
                        }
                    }
                ],
                "precursor_artifacts": [],
            }
        }
    });
    let anchors = collect_behavior_anchors(&bundle);
    assert_eq!(anchors.len(), 2);
    match &anchors[0] {
        AssertionAnchor::Behavior {
            tool,
            test_path,
            test_name,
        } => {
            assert_eq!(tool, "cargo");
            assert_eq!(test_path, &PathBuf::from("crates/a/tests/a.rs"));
            assert_eq!(test_name, "first_test");
        }
        other => panic!("expected Behavior anchor, got {other:?}"),
    }
    match &anchors[1] {
        AssertionAnchor::Behavior {
            tool,
            test_path,
            test_name,
        } => {
            assert_eq!(tool, "cargo");
            assert_eq!(test_path, &PathBuf::from("crates/b/tests/b.rs"));
            assert_eq!(test_name, "second_test");
        }
        other => panic!("expected Behavior anchor, got {other:?}"),
    }
}

#[test]
fn derive_simple_stem() {
    assert_eq!(
        derive_cargo_test_target(Path::new("crates/x/tests/y.rs")),
        Ok("y".to_string())
    );
}

#[test]
fn derive_subdir_stem() {
    assert_eq!(
        derive_cargo_test_target(Path::new("crates/x/tests/sub/dir/foo.rs")),
        Ok("foo".to_string())
    );
}

#[test]
fn derive_multi_dot_stem() {
    assert_eq!(
        derive_cargo_test_target(Path::new("crates/x/tests/foo.bar.rs")),
        Ok("foo.bar".to_string())
    );
}

#[test]
fn derive_no_stem_errors() {
    let result = derive_cargo_test_target(Path::new(""));
    assert!(
        result.is_err(),
        "expected Err for empty path, got {result:?}"
    );
    let msg = result.expect_err("expected Err for empty path");
    assert!(
        msg.contains("test_path has no file stem or is non-UTF8"),
        "unexpected error message: {msg}"
    );
}
