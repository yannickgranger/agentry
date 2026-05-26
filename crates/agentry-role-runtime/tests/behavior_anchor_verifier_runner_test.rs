//! Unit tests for the behavior-anchor-verifier pure helpers (EPIC #701 E2).
//!
//! The runner binary itself spawns `git show` against `/workspace` and the
//! two-SHA orchestration is integration-level (needs a fixture repo at two
//! SHAs — out of scope for this slice; E3's BugFix topology exercises that
//! path). These tests cover the pure helpers that live in the lib crate:
//! bundle parsing (`collect_behavior_anchors`) and the per-SHA
//! definition-detection predicate (`file_body_defines_test`).
//!
//! Per PR #295 (separate file per arch ban), tests live outside `src/` so the
//! inline-cfg-test ban (`.cfdb/queries/arch-ban-inline-cfg-test-in-src.cypher`)
//! has nothing to flag.

use agentry_role_runtime::behavior_anchor::{collect_behavior_anchors, file_body_defines_test};
use orchestrator_types::contract::AssertionAnchor;
use serde_json::json;
use std::path::PathBuf;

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

// `file_body_defines_test` — the per-SHA definition-detection predicate
// used by the two-SHA proof. Each block covers a shape the matcher must
// accept (true) or reject (false).

#[test]
fn defines_detects_plain_fn() {
    let body = "fn other() {}\n#[test]\nfn target() {}\n";
    assert!(file_body_defines_test(body, "target"));
}

#[test]
fn defines_detects_pub_fn() {
    let body = "pub fn target() {}\n";
    assert!(file_body_defines_test(body, "target"));
}

#[test]
fn defines_detects_async_fn() {
    let body = "#[tokio::test]\nasync fn target() {}\n";
    assert!(file_body_defines_test(body, "target"));
}

#[test]
fn defines_detects_pub_async_fn() {
    let body = "pub async fn target() {}\n";
    assert!(file_body_defines_test(body, "target"));
}

#[test]
fn defines_detects_fn_with_generics() {
    let body = "fn target<T: Send>(x: T) {}\n";
    assert!(file_body_defines_test(body, "target"));
}

#[test]
fn defines_detects_fn_with_leading_whitespace() {
    // Nested inside an inline `mod` block — the matcher trims the
    // leading whitespace before checking the `fn` prefix.
    let body = "mod inner {\n    fn target() {}\n}\n";
    assert!(file_body_defines_test(body, "target"));
}

#[test]
fn defines_rejects_when_absent() {
    let body = "fn other() {}\nfn another() {}\n";
    assert!(!file_body_defines_test(body, "target"));
}

#[test]
fn defines_rejects_prefix_match() {
    // `fn foobar` must not match a search for `foo` — the word-boundary
    // check exists for exactly this case.
    let body = "fn foobar() {}\n";
    assert!(!file_body_defines_test(body, "foo"));
}

#[test]
fn defines_rejects_when_only_referenced() {
    // A call site is not a definition. `target();` mentions the name
    // without the `fn` prefix and must not match.
    let body = "fn other() { target(); }\n";
    assert!(!file_body_defines_test(body, "target"));
}

#[test]
fn defines_rejects_empty_body() {
    assert!(!file_body_defines_test("", "target"));
}
