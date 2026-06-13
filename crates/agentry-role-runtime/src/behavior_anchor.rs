//! Behavior anchor helpers — pure bundle-parsing for the cheap-model verifier.
//!
//! See `specs/concepts/brief_contract.md::Behavior anchor verification`. A
//! `Behavior` anchor carries only a prose description of the behavior the brief
//! must test; the `behavior-anchor-verifier` role (the shared `ac-verifier-runner`
//! in `--mode behavior`) feeds these prose strings to a cheap model as the
//! criteria to judge against the brief's diff. There is no test path or name to
//! match — only the behavior. This module owns the pure extraction of those
//! prose strings from the brief bundle, plus the mechanical test-evidence
//! predicate (`specs/concepts/ac_verifier.md #### Behavior-anchor mode, rule 1`).

use orchestrator_types::contract::{AssertionAnchor, AssertionId};
use orchestrator_types::{FindingOrigin, ReviewFinding, Severity};
use serde_json::{json, Value};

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

/// Collect behavior assertions as `(AssertionId, behavior_prose)` pairs from
/// `bundle.brief.contract.assertions`, in input order. Unlike
/// [`collect_behavior_prose`], this preserves the assertion id so callers can
/// emit per-anchor trace events that name the anchor.
pub fn collect_behavior_assertions(bundle: &Value) -> Vec<(AssertionId, String)> {
    let Some(assertions) = bundle
        .pointer("/brief/contract/assertions")
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for a in assertions {
        let Some(id_val) = a.get("id") else { continue };
        let Ok(id) = serde_json::from_value::<AssertionId>(id_val.clone()) else {
            continue;
        };
        let Some(anchor_v) = a.get("anchor") else {
            continue;
        };
        let Ok(anchor) = serde_json::from_value::<AssertionAnchor>(anchor_v.clone()) else {
            continue;
        };
        if let AssertionAnchor::Behavior { behavior } = anchor {
            out.push((id, behavior));
        }
    }
    out
}

/// Returns `true` if the behavior prose names a test as its evidence.
///
/// Detects the word "test" or "tests" as a standalone word (not part of
/// "contest", "attestation", etc.). A behavior description of the form
/// "a test asserts / a test invokes / an integration test covers" is
/// satisfiable only by a diff that touches a test surface; the runner
/// uses this predicate to apply the mechanical fence before any LLM call
/// (`specs/concepts/ac_verifier.md #### Behavior-anchor mode, rule 1`).
pub fn behavior_names_test(prose: &str) -> bool {
    let lower = prose.to_lowercase();
    lower
        .split(|c: char| !c.is_alphabetic())
        .any(|w| w == "test" || w == "tests")
}

/// Returns `true` if the unified diff touches at least one test-surface file.
///
/// Test surfaces: files whose path includes a `tests/` directory component,
/// or whose filename follows common test-naming conventions (`test_*.py`,
/// `*_test.rs`, `conftest.py`, etc.). The runner uses this predicate together
/// with [`behavior_names_test`] to mechanically fail a behavior anchor whose
/// prose describes test evidence when the diff has no test-surface changes
/// (`specs/concepts/ac_verifier.md #### Behavior-anchor mode, rule 1`).
pub fn diff_touches_test_surface(diff: &str) -> bool {
    for line in diff.lines() {
        // Unified diff header: "diff --git a/<path> b/<path>"
        if let Some(rest) = line.strip_prefix("diff --git a/") {
            let path = rest.split(" b/").next().unwrap_or(rest);
            if is_test_surface_path(path) {
                return true;
            }
        }
    }
    false
}

fn is_test_surface_path(path: &str) -> bool {
    if path.contains("/tests/") || path.starts_with("tests/") {
        return true;
    }
    let file_name = path.rsplit('/').next().unwrap_or(path);
    file_name.starts_with("test_")
        || file_name.ends_with("_test.rs")
        || file_name.ends_with("_test.go")
        || file_name.ends_with("_test.py")
        || file_name.ends_with("_spec.rb")
        || file_name.ends_with("_spec.js")
        || file_name.ends_with("_spec.ts")
        || file_name == "conftest.py"
}

/// Check whether a raw provider finding JSON object corresponds to the given
/// behavior prose using the `"AC not met: <prose>"` prefix format.
///
/// # Provider output contract
///
/// Provider binaries must format per-anchor failure messages as:
/// `"AC not met: <prose>"` where `<prose>` is the verbatim behavior prose string.
/// This prefix is the attribution mechanism for per-anchor verdict tracing. When
/// a provider finding does not carry this prefix, [`classify_anchor_verdict`]
/// treats the anchor as `"uncertain"` rather than spuriously `"passed"`.
pub fn behavior_finding_matches(finding: &Value, prose: &str) -> bool {
    let msg = finding.get("message").and_then(Value::as_str).unwrap_or("");
    msg.starts_with(&format!("AC not met: {prose}"))
}

/// Classify the per-anchor verdict for a provider-judged behavior anchor.
///
/// Returns `"failed"` if a matching finding was found, `"uncertain"` when the
/// overall outcome is `"rework"` but no finding carries the attribution prefix
/// for this anchor (keeping trace consistent with the rework outcome — a
/// `"passed"` verdict here would silently contradict it), or `"passed"` when
/// the overall outcome is not `"rework"`.
///
/// This is the formal boundary for the provider output contract: `"passed"` is
/// only emitted when the provider verdict is not `"rework"`. See
/// [`behavior_finding_matches`] for the prefix format that drives attribution.
pub fn classify_anchor_verdict(outcome: &str, has_match: bool) -> &'static str {
    if has_match {
        "failed"
    } else if outcome == "rework" {
        "uncertain"
    } else {
        "passed"
    }
}

/// Split behavior assertions into mechanically-failed findings and criteria
/// that require provider judgment. For each assertion whose prose names a test
/// AND the diff has no test surface, emits a per-anchor trace event and
/// produces a `Mechanical` blocker finding — without consulting the provider.
///
/// Returns `(mechanical_findings, provider_criteria)`. `provider_criteria` is
/// empty when every anchor is mechanically failed, proving no provider path is
/// reached (`specs/concepts/ac_verifier.md #### Behavior-anchor mode, rule 1`).
pub fn partition_behavior_anchors(
    assertions: &[(AssertionId, String)],
    has_test_surface: bool,
) -> (Vec<ReviewFinding>, Vec<(String, String)>) {
    let mut mechanical_findings = Vec::new();
    let mut provider_criteria = Vec::new();

    for (id, prose) in assertions {
        if behavior_names_test(prose) && !has_test_surface {
            crate::trace::emit_event(json!({
                "behavior_anchor_verdict": "failed",
                "anchor_id": id.to_string(),
                "motive": "test-evidence required: diff touches no test surface",
                "source": "mechanical",
            }));
            mechanical_findings.push(ReviewFinding {
                file: None,
                line: None,
                severity: Severity::Blocker,
                origin: FindingOrigin::Mechanical {
                    tool: "behavior-test-predicate".to_string(),
                    rule: None,
                },
                category: "behavior-anchor-violation".to_string(),
                message: format!(
                    "behavior anchor {} requires test evidence but diff touches no test surface: {}",
                    id, prose
                ),
                suggested_fix: None,
                prohibitions: Vec::new(),
                requirements: Vec::new(),
            });
        } else {
            provider_criteria.push((id.to_string(), prose.clone()));
        }
    }

    (mechanical_findings, provider_criteria)
}
