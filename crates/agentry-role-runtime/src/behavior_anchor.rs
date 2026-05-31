//! Behavior anchor verifier — pure helpers shared by the runner binary.
//!
//! See `specs/concepts/brief_contract.md::Behavior anchor verification` for
//! the two-SHA proof protocol. This module owns the brief-bundle parsing
//! helper used by `behavior_anchor_verifier_runner` plus the pure
//! definition-detection predicate it dispatches against each SHA. The git
//! orchestration (rev-parse / merge-base / show) lives in the bin file.

use orchestrator_types::contract::AssertionAnchor;
use serde_json::Value;

/// Collect every `Behavior`-variant anchor from `bundle.brief.contract.assertions`
/// in input order. Returns an empty `Vec` when the contract is absent, has no
/// assertions, or contains only `Cfdb` / `SpecConcept` anchors.
pub fn collect_behavior_anchors(bundle: &Value) -> Vec<AssertionAnchor> {
    let Some(assertions) = bundle
        .pointer("/brief/contract/assertions")
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for a in assertions {
        let Some(anchor_v) = a.get("anchor") else {
            continue;
        };
        let Ok(anchor) = serde_json::from_value::<AssertionAnchor>(anchor_v.clone()) else {
            continue;
        };
        if matches!(anchor, AssertionAnchor::Behavior { .. }) {
            out.push(anchor);
        }
    }
    out
}

/// Does `body` define a fn named `test_name`? The bin's two-SHA definition
/// proof feeds a file body read via `git show <sha>:<test_path>` and asks
/// whether the named test is defined within. Pure — no I/O, no regex
/// dependency.
///
/// Match shape: walks the file line by line. For each line, the leading
/// whitespace is trimmed; an optional `pub ` prefix is stripped; then an
/// optional `async ` prefix; then `fn `. The remainder must start with
/// `test_name`, and the character immediately after must NOT continue a
/// Rust identifier (alphanumeric or `_`). A trailing `(`, `<`, ` `, or
/// EOL all count as word boundaries. The check intentionally rejects
/// references (call sites) and string-embedded fragments — only true
/// function-definition lines match.
///
/// Per `specs/concepts/brief_contract.md::Behavior anchor verification`
/// this predicate is the inner step of the verifier's two-SHA proof:
/// `parent` must return `false` (test not yet present → non-vacuous) and
/// `head` must return `true` (test produced by the brief → proof met).
/// Execution-pass is delegated to CI, not this predicate.
pub fn file_body_defines_test(body: &str, test_name: &str) -> bool {
    for line in body.lines() {
        let trimmed = line.trim_start();
        let rest = trimmed.strip_prefix("pub ").unwrap_or(trimmed);
        let rest = rest.strip_prefix("async ").unwrap_or(rest);
        let Some(after_fn) = rest.strip_prefix("fn ") else {
            continue;
        };
        if let Some(tail) = after_fn.strip_prefix(test_name) {
            let next = tail.chars().next();
            let is_word_boundary = match next {
                None => true,
                Some(c) => !c.is_alphanumeric() && c != '_',
            };
            if is_word_boundary {
                return true;
            }
        }
    }
    false
}
