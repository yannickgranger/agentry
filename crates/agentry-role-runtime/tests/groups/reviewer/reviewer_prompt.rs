//! Tests for `build_review_prompt`, migrated from the inline
//! `#[cfg(test)] mod tests` block of `src/bin/reviewer_claude_runner.rs`
//! when the helper was promoted to the lib (brief X.7c).

use agentry_role_runtime::prompt::{build_review_prompt, build_self_review_prompt};

#[test]
fn build_review_prompt_includes_diff_and_title() {
    let prompt = build_review_prompt("develop", "Fix bug", "BODY", "DIFF_TEXT");
    assert!(prompt.contains("TITLE: Fix bug"));
    assert!(prompt.contains("DIFF_TEXT"));
    assert!(prompt.contains("Output EXACTLY a JSON array"));
    assert!(!prompt.contains("--- Mechanical findings"));
}

/// Asserts that reviewer and self-review both derive from the shared
/// verb-fidelity equilibrium frame, and that the retired strict-literal
/// "applied-but-incomplete" clause is gone from the reviewer prompt.
/// Behavior anchor for `review.md ## ReviewFinding #### Verb-fidelity rubric`
/// (INV-review-verb-fidelity-honest-miss-only).
#[test]
fn judge_prompts_share_verb_fidelity_rubric() {
    let review = build_review_prompt("develop", "Some task", "BODY", "DIFF");
    let self_review = build_self_review_prompt("BODY", "DIFF");

    // Both prompts must carry the shared frame's distinctive phrase.
    assert!(
        review.contains("honest miss"),
        "reviewer prompt missing shared verb-fidelity frame phrase 'honest miss'"
    );
    assert!(
        self_review.contains("honest miss"),
        "self-review prompt missing shared verb-fidelity frame phrase 'honest miss'"
    );

    // The retired strict-literal clause must be absent from the reviewer.
    assert!(
        !review.contains("Applied-but-incomplete counts as unapplied"),
        "reviewer prompt still contains retired strict-literal clause"
    );
}
