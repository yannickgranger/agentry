//! Unit tests for the behavior-anchor pure helpers.
//!
//! A `Behavior` anchor carries only a prose description of the behavior the
//! brief must test; the `behavior-anchor-verifier` (the shared
//! `ac-verifier-runner` in `--mode behavior`) feeds these prose strings to a
//! cheap model as the criteria to judge against the diff — there is no test
//! path or name to match. These tests cover the pure bundle-parsing helpers
//! that live in the lib crate: `collect_behavior_anchors`, `behavior_prose`,
//! and `collect_behavior_prose`.
//!
//! Per PR #295 (separate file per arch ban), tests live outside `src/` so the
//! inline-cfg-test ban (`.cfdb/queries/arch-ban-inline-cfg-test-in-src.cypher`)
//! has nothing to flag.

use agentry_role_runtime::behavior_anchor::{
    behavior_prose, collect_behavior_anchors, collect_behavior_prose,
};
use orchestrator_types::contract::AssertionAnchor;
use serde_json::json;

#[test]
fn no_contract_yields_empty() {
    let bundle = json!({"brief": {"payload": {}}});
    assert!(collect_behavior_anchors(&bundle).is_empty());
    assert!(collect_behavior_prose(&bundle).is_empty());
}

#[test]
fn empty_assertions_yields_empty() {
    let bundle = json!({
        "brief": {
            "contract": {
                "brief_id": "brf_test",
                "assertions": [],
                "precursor_artifacts": [],
            }
        }
    });
    assert!(collect_behavior_prose(&bundle).is_empty());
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
    assert!(collect_behavior_prose(&bundle).is_empty());
}

#[test]
fn single_behavior_anchor_prose_extracted() {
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
                            "behavior": "a unit test asserts foo() returns Err on a failed query"
                        }
                    }
                ],
                "precursor_artifacts": [],
            }
        }
    });
    let anchors = collect_behavior_anchors(&bundle);
    assert_eq!(anchors.len(), 1);
    assert_eq!(
        behavior_prose(&anchors[0]),
        Some("a unit test asserts foo() returns Err on a failed query")
    );
    assert_eq!(
        collect_behavior_prose(&bundle),
        vec!["a unit test asserts foo() returns Err on a failed query".to_string()]
    );
}

#[test]
fn multiple_behavior_anchors_preserve_order() {
    let bundle = json!({
        "brief": {
            "contract": {
                "brief_id": "brf_test",
                "assertions": [
                    {"id": "A1", "prose": "first", "anchor": {"kind": "behavior", "behavior": "first behavior"}},
                    {"id": "A2", "prose": "second", "anchor": {"kind": "behavior", "behavior": "second behavior"}}
                ],
                "precursor_artifacts": [],
            }
        }
    });
    assert_eq!(
        collect_behavior_prose(&bundle),
        vec!["first behavior".to_string(), "second behavior".to_string()]
    );
}

#[test]
fn behavior_prose_is_none_for_non_behavior_anchors() {
    let cfdb = AssertionAnchor::Cfdb {
        qname: "x::y".into(),
    };
    assert_eq!(behavior_prose(&cfdb), None);
}
