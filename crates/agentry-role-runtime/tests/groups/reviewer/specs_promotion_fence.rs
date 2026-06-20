//! Public-surface tests for `agentry_role_runtime::specs_promotion_fence`.
//!
//! The git-running entry (`run_specs_promotion_fence`) is covered transitively
//! by the `run_fence` integration; here we pin the two pure helpers that decide
//! WHAT counts as an added concept heading — the parsing logic a novel-heading
//! Blocker hinges on.

use agentry_role_runtime::specs_promotion_fence::{added_concept_headings, is_heading};

#[test]
fn is_heading_accepts_concept_and_subconcept_levels() {
    assert!(is_heading("# Bounded Context"));
    assert!(is_heading("## Concept"));
    assert!(is_heading("### SubConcept"));
    assert!(is_heading("#### Member"));
    // Indented heading (e.g. inside a list) still counts.
    assert!(is_heading("   ## Indented"));
}

#[test]
fn is_heading_rejects_prose_and_inline_hash() {
    assert!(!is_heading("plain prose line"));
    // `#` without a following space is not a heading (issue refs, fragments).
    assert!(!is_heading("#nospace"));
    assert!(!is_heading("see issue #1234 for context"));
    assert!(!is_heading(""));
}

#[test]
fn added_concept_headings_extracts_added_heading_with_file() {
    let diff = "\
diff --git a/specs/concepts/foo.md b/specs/concepts/foo.md
--- a/specs/concepts/foo.md
+++ b/specs/concepts/foo.md
@@ -1,3 +1,6 @@
 # Foo
\x20
 Existing prose.
+
+## NewConcept
+
+New concept prose describing it.
";
    let got = added_concept_headings(diff);
    assert_eq!(
        got,
        vec![(
            "specs/concepts/foo.md".to_string(),
            "## NewConcept".to_string()
        )],
        "only the added heading is captured, attributed to its file"
    );
}

#[test]
fn added_concept_headings_ignores_prose_only_additions() {
    // A trait gaining a method updates prose UNDER an existing heading — legal,
    // never flagged.
    let diff = "\
diff --git a/specs/concepts/bar.md b/specs/concepts/bar.md
--- a/specs/concepts/bar.md
+++ b/specs/concepts/bar.md
@@ -1,4 +1,4 @@
 ## ExistingTrait
\x20
-Old prose.
+New prose describing the added method.
";
    assert!(
        added_concept_headings(diff).is_empty(),
        "prose-only additions under an existing heading are not headings"
    );
}

#[test]
fn added_concept_headings_ignores_removed_headings_and_envelopes() {
    // A removed heading (`-`) is not an addition; the `+++ b/` envelope line is
    // never body content even though it starts with `+`.
    let diff = "\
diff --git a/specs/concepts/baz.md b/specs/concepts/baz.md
--- a/specs/concepts/baz.md
+++ b/specs/concepts/baz.md
@@ -1,2 +1,1 @@
-## RemovedConcept
 remaining prose.
";
    assert!(
        added_concept_headings(diff).is_empty(),
        "removed headings and the +++ envelope are not added concept headings"
    );
}
