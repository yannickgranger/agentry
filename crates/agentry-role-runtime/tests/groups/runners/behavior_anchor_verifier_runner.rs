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
    behavior_finding_matches, behavior_names_test, behavior_prose, classify_anchor_verdict,
    collect_behavior_anchors, collect_behavior_assertions, collect_behavior_prose,
    diff_touches_test_surface, partition_behavior_anchors,
};
use orchestrator_types::contract::AssertionAnchor;
use orchestrator_types::{FindingOrigin, Severity};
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

// ── collect_behavior_assertions ────────────────────────────────────────────

#[test]
fn collect_behavior_assertions_returns_id_and_prose_pairs() {
    let bundle = json!({
        "brief": {
            "contract": {
                "brief_id": "brf_test",
                "assertions": [
                    {
                        "id": "A1",
                        "prose": "first assertion",
                        "anchor": {"kind": "behavior", "behavior": "a test invokes foo()"}
                    },
                    {
                        "id": "A2",
                        "prose": "second assertion",
                        "anchor": {"kind": "cfdb", "qname": "some::qname"}
                    },
                    {
                        "id": "A3",
                        "prose": "third assertion",
                        "anchor": {"kind": "behavior", "behavior": "an integration test covers bar()"}
                    }
                ],
                "precursor_artifacts": [],
            }
        }
    });
    let pairs = collect_behavior_assertions(&bundle);
    assert_eq!(pairs.len(), 2, "should return only Behavior anchors");
    assert_eq!(pairs[0].0.to_string(), "A1");
    assert_eq!(pairs[0].1, "a test invokes foo()");
    assert_eq!(pairs[1].0.to_string(), "A3");
    assert_eq!(pairs[1].1, "an integration test covers bar()");
}

#[test]
fn collect_behavior_assertions_no_contract_yields_empty() {
    let bundle = json!({"brief": {"payload": {}}});
    assert!(collect_behavior_assertions(&bundle).is_empty());
}

// ── behavior_names_test ────────────────────────────────────────────────────

#[test]
fn behavior_names_test_detects_test_word() {
    assert!(behavior_names_test(
        "a test invokes foo() and asserts the result"
    ));
    assert!(behavior_names_test(
        "an integration test covers the reload path"
    ));
    assert!(behavior_names_test(
        "a unit test pins the behavior of bar()"
    ));
    assert!(behavior_names_test("tests verify the output format"));
}

#[test]
fn behavior_names_test_rejects_non_test_prose() {
    assert!(!behavior_names_test("the diff changes the output format"));
    assert!(!behavior_names_test("the behavior satisfies the contract"));
    assert!(!behavior_names_test("no attestation required"));
    // "contest" contains "test" but not as a standalone word
    assert!(!behavior_names_test("the latest version is deployed"));
}

// ── diff_touches_test_surface ──────────────────────────────────────────────

#[test]
fn diff_touches_test_surface_detects_tests_directory() {
    let diff = concat!(
        "diff --git a/crates/foo/tests/groups/bar.rs b/crates/foo/tests/groups/bar.rs\n",
        "index abc123..def456 100644\n",
    );
    assert!(diff_touches_test_surface(diff));
}

#[test]
fn diff_touches_test_surface_detects_test_named_file() {
    let diff_test_rs = "diff --git a/src/foo_test.rs b/src/foo_test.rs\n";
    assert!(diff_touches_test_surface(diff_test_rs));

    let diff_test_py = "diff --git a/src/test_helpers.py b/src/test_helpers.py\n";
    assert!(diff_touches_test_surface(diff_test_py));
}

#[test]
fn diff_touches_test_surface_false_for_non_test_files() {
    // Incident diff: only src/main.rs + a spec doc — no test files.
    let no_test_diff = concat!(
        "diff --git a/src/main.rs b/src/main.rs\n",
        "index abc123..def456 100644\n",
        "--- a/src/main.rs\n",
        "+++ b/src/main.rs\n",
        "@@ -1,3 +1,4 @@\n",
        " fn main() {}\n",
        "+// changed\n",
        "diff --git a/specs/concepts/foo.md b/specs/concepts/foo.md\n",
        "index abc123..def456 100644\n",
        "--- a/specs/concepts/foo.md\n",
        "+++ b/specs/concepts/foo.md\n",
        "@@ -1 +1 @@\n",
        " # Foo\n",
    );
    assert!(!diff_touches_test_surface(no_test_diff));
}

// ── regression: no-test diff + test-naming anchors = mechanical failure ────

/// Regression for issue #1945: a behavior anchor whose prose names a test as
/// its evidence must fail mechanically (without a provider call) when the diff
/// touches no test surface. This test replays the incident scenario:
/// - diff touches only `src/main.rs` + a spec doc (no test files)
/// - behavior anchor prose describes tests ("a test invokes…", "a test pins…")
///
/// The predicate combination `behavior_names_test(prose) &&
/// !diff_touches_test_surface(diff)` encodes the mechanical fence
/// (specs/concepts/ac_verifier.md #### Behavior-anchor mode, rule 1).
/// All test-naming anchors must trigger it; non-test anchors must not.
#[test]
fn no_test_diff_against_test_naming_anchors_triggers_mechanical_fence() {
    // Incident diff: only non-test files (src/main.rs + spec doc).
    let no_test_diff = concat!(
        "diff --git a/src/main.rs b/src/main.rs\n",
        "index abc123..def456 100644\n",
        "--- a/src/main.rs\n",
        "+++ b/src/main.rs\n",
        "@@ -1,3 +1,4 @@\n",
        " fn main() {}\n",
        "+// changed\n",
        "diff --git a/specs/concepts/foo.md b/specs/concepts/foo.md\n",
        "index abc123..def456 100644\n",
        "--- a/specs/concepts/foo.md\n",
        "+++ b/specs/concepts/foo.md\n",
        "@@ -1 +1 @@\n",
        " # Foo\n",
    );

    // Behavior anchor prose from the incident: names tests as evidence.
    let test_naming_anchors = [
        "a test invokes the resolver and asserts the result",
        "a test pins the behavior of bar() on error",
        "an integration test covers the reload path",
    ];

    // Predicate step 1: the diff has no test surface.
    assert!(
        !diff_touches_test_surface(no_test_diff),
        "incident diff must not touch a test surface"
    );

    // Predicate step 2: each anchor names a test.
    // Predicate combination: both → mechanical failure (no provider call).
    for prose in &test_naming_anchors {
        assert!(
            behavior_names_test(prose),
            "expected prose to name a test: {prose}"
        );
        assert!(
            behavior_names_test(prose) && !diff_touches_test_surface(no_test_diff),
            "expected mechanical fence to trigger for anchor: {prose}"
        );
    }

    // A non-test-naming anchor is NOT affected by the mechanical fence.
    let non_test_prose = "the diff changes the output format of the response";
    assert!(
        !behavior_names_test(non_test_prose),
        "non-test anchor must not trigger the mechanical fence"
    );
    assert!(
        !behavior_names_test(non_test_prose) || diff_touches_test_surface(no_test_diff),
        "non-test anchor must pass through to provider even with a no-test diff"
    );

    // When the diff DOES touch a test surface, the fence does not trigger
    // even for test-naming anchors (the coder added the required test).
    let test_diff = concat!(
        "diff --git a/tests/foo_test.rs b/tests/foo_test.rs\n",
        "index abc123..def456 100644\n",
    );
    for prose in &test_naming_anchors {
        assert!(
            !behavior_names_test(prose) || diff_touches_test_surface(test_diff),
            "mechanical fence must not trigger when diff has a test surface: {prose}"
        );
    }
}

// ── partition_behavior_anchors ─────────────────────────────────────────────

/// Exercises `partition_behavior_anchors` end-to-end: test-naming anchors plus
/// a no-test diff must produce all anchors in `mechanical_findings` with
/// Severity::Blocker and FindingOrigin::Mechanical, and an empty
/// `provider_criteria` — proving the provider path is never reached.
#[test]
fn partition_behavior_anchors_test_naming_no_test_diff_all_mechanical() {
    // AssertionId is the newtype wrapping a String.
    use orchestrator_types::contract::AssertionId;

    let no_test_diff = concat!(
        "diff --git a/src/main.rs b/src/main.rs\n",
        "index abc123..def456 100644\n",
        "--- a/src/main.rs\n",
        "+++ b/src/main.rs\n",
        "@@ -1,3 +1,4 @@\n",
        " fn main() {}\n",
        "+// changed\n",
        "diff --git a/specs/concepts/foo.md b/specs/concepts/foo.md\n",
        "index abc123..def456 100644\n",
        "--- a/specs/concepts/foo.md\n",
        "+++ b/specs/concepts/foo.md\n",
        "@@ -1 +1 @@\n",
        " # Foo\n",
    );

    let assertions: Vec<(AssertionId, String)> = vec![
        (
            serde_json::from_value(json!("A1")).expect("valid AssertionId"),
            "a test invokes the resolver and asserts the result".to_string(),
        ),
        (
            serde_json::from_value(json!("A2")).expect("valid AssertionId"),
            "a test pins the behavior of bar() on error".to_string(),
        ),
        (
            serde_json::from_value(json!("A3")).expect("valid AssertionId"),
            "an integration test covers the reload path".to_string(),
        ),
    ];

    let has_test_surface = diff_touches_test_surface(no_test_diff);
    assert!(
        !has_test_surface,
        "incident diff must not touch a test surface"
    );

    let (mechanical_findings, provider_criteria) =
        partition_behavior_anchors(&assertions, has_test_surface);

    assert_eq!(
        mechanical_findings.len(),
        assertions.len(),
        "all test-naming anchors must appear in mechanical_findings"
    );
    assert!(
        provider_criteria.is_empty(),
        "provider_criteria must be empty — no provider path reached"
    );

    for finding in &mechanical_findings {
        assert!(
            matches!(finding.severity, Severity::Blocker),
            "each mechanical finding must be Blocker severity"
        );
        assert!(
            matches!(finding.origin, FindingOrigin::Mechanical { .. }),
            "each mechanical finding must have Mechanical origin"
        );
    }
}

// ── classify_anchor_verdict + behavior_finding_matches ─────────────────────

/// Regression for the spurious-"passed" anti-pattern in process_provider_behavior_outcome:
/// when the provider returns outcome="rework" but a finding message does NOT follow
/// the "AC not met: <prose>" prefix format, classify_anchor_verdict must return
/// "uncertain" — never "passed" — because "passed" contradicts the rework outcome
/// (specs/concepts/ac_verifier.md #### Behavior-anchor mode, rule 2).
#[test]
fn provider_outcome_rework_without_prefix_not_spuriously_passed() {
    let prose = "a test invokes foo() and asserts the result";

    // A finding whose message does NOT follow the "AC not met: <prose>" prefix.
    let non_prefix_finding = serde_json::json!({
        "severity": "blocker",
        "category": "ac-not-met",
        "message": "the behavior is not implemented",
    });

    // behavior_finding_matches returns false for non-prefix messages.
    assert!(
        !behavior_finding_matches(&non_prefix_finding, prose),
        "non-prefix finding must not match the prose"
    );

    // With outcome="rework" and no match: verdict must be "uncertain", not "passed".
    assert_eq!(
        classify_anchor_verdict("rework", false),
        "uncertain",
        "rework outcome with no matching finding must yield 'uncertain', not 'passed'"
    );

    // With a correctly-prefixed finding: behavior_finding_matches returns true.
    let prefix_finding = serde_json::json!({
        "severity": "blocker",
        "category": "ac-not-met",
        "message": format!("AC not met: {prose} — evidence: none"),
    });
    assert!(
        behavior_finding_matches(&prefix_finding, prose),
        "prefix-formatted finding must match the prose"
    );

    // has_match=true always yields "failed".
    assert_eq!(classify_anchor_verdict("rework", true), "failed");
    assert_eq!(classify_anchor_verdict("shipped", true), "failed");

    // outcome != "rework" with no match: "passed" is consistent.
    assert_eq!(classify_anchor_verdict("shipped", false), "passed");
}
