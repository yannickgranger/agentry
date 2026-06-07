//! Behavior anchor helpers — pure bundle-parsing for the cheap-model verifier.
//!
//! See `specs/concepts/brief_contract.md::Behavior anchor verification`. A
//! `Behavior` anchor carries only a prose description of the behavior the brief
//! must test; the `behavior-anchor-verifier` role (the shared `ac-verifier-runner`
//! in `--mode behavior`) feeds these prose strings to a cheap model as the
//! criteria to judge against the brief's diff. There is no test path or name to
//! match — only the behavior. This module owns the pure extraction of those
//! prose strings from the brief bundle.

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

/// The prose behavior description carried by a `Behavior` anchor, or `None`
/// for any other anchor variant. The cheap-model behavior-anchor-verifier
/// feeds these prose strings to the provider as the criteria to judge against
/// the brief's diff — there is deliberately no test path or name to match,
/// only the behavior (`specs/concepts/brief_contract.md::Behavior anchor
/// verification`).
pub fn behavior_prose(anchor: &AssertionAnchor) -> Option<&str> {
    match anchor {
        AssertionAnchor::Behavior { behavior } => Some(behavior.as_str()),
        _ => None,
    }
}

/// Collect the prose behavior descriptions from every `Behavior` anchor in
/// `bundle.brief.contract.assertions`, in input order. The behavior-verifier
/// runner uses these as the criteria list it asks the cheap model to confirm
/// against the diff.
pub fn collect_behavior_prose(bundle: &Value) -> Vec<String> {
    collect_behavior_anchors(bundle)
        .iter()
        .filter_map(behavior_prose)
        .map(str::to_owned)
        .collect()
}
