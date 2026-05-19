//! Behavior anchor verifier — pure helpers shared by the runner binary.
//!
//! See `specs/concepts/brief_contract.md::Behavior anchor verification` for
//! the two-SHA proof protocol. This module owns ONLY the brief-bundle
//! parsing helper used by `behavior_anchor_verifier_runner` and its tests.
//! The git/cargo orchestration lives in the bin file.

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
