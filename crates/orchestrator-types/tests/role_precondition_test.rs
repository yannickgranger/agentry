//! Issue #1000 — `RolePrecondition::is_satisfied` truth table.
//!
//! Pure-predicate tests: no Redis, no Brief construction, no daemon.
//! The daemon-side integration (ready-set partition + synthetic
//! verdict emission) is exercised by the daemon's own peer test in
//! `crates/orchestrator-runtime/tests/precondition_partition_test.rs`.

use orchestrator_types::RolePrecondition;
use serde_json::json;

fn req(ptr: &str) -> RolePrecondition {
    RolePrecondition::RequiresBundlePath {
        ptr: ptr.to_string(),
    }
}

#[test]
fn satisfied_when_pointer_resolves_to_non_empty_array() {
    let p = json!({ "acceptance_criteria": ["a", "b"] });
    assert!(req("/acceptance_criteria").is_satisfied(&p));
}

#[test]
fn unsatisfied_when_pointer_resolves_to_empty_array() {
    let p = json!({ "acceptance_criteria": [] });
    assert!(!req("/acceptance_criteria").is_satisfied(&p));
}

#[test]
fn unsatisfied_when_pointer_resolves_to_null() {
    let p = json!({ "acceptance_criteria": null });
    assert!(!req("/acceptance_criteria").is_satisfied(&p));
}

#[test]
fn unsatisfied_when_pointer_resolves_to_empty_string() {
    let p = json!({ "acceptance_criteria": "" });
    assert!(!req("/acceptance_criteria").is_satisfied(&p));
}

#[test]
fn satisfied_when_pointer_resolves_to_non_empty_string() {
    let p = json!({ "acceptance_criteria": "must pass" });
    assert!(req("/acceptance_criteria").is_satisfied(&p));
}

#[test]
fn unsatisfied_when_pointer_does_not_resolve() {
    let p = json!({ "other_field": "value" });
    assert!(!req("/acceptance_criteria").is_satisfied(&p));
}

#[test]
fn satisfied_for_nested_pointer() {
    let p = json!({ "nested": { "list": [1, 2] } });
    assert!(req("/nested/list").is_satisfied(&p));
}

#[test]
fn unsatisfied_for_nested_missing_pointer() {
    let p = json!({ "nested": {} });
    assert!(!req("/nested/list").is_satisfied(&p));
}

#[test]
fn satisfied_for_object_value() {
    // A non-empty object at the pointer counts as satisfied — the only
    // emptiness checks are array, string, and null.
    let p = json!({ "config": { "key": "value" } });
    assert!(req("/config").is_satisfied(&p));
}

#[test]
fn satisfied_for_number_value() {
    // Any non-null scalar counts as satisfied.
    let p = json!({ "count": 0 });
    assert!(req("/count").is_satisfied(&p));
}

#[test]
fn round_trips_via_serde_json() {
    let p = req("/acceptance_criteria");
    let s = serde_json::to_string(&p).expect("serialize ok");
    assert!(
        s.contains("\"kind\":\"requires_bundle_path\""),
        "expected snake_case kind discriminator, got: {s}"
    );
    let back: RolePrecondition = serde_json::from_str(&s).expect("round-trip ok");
    assert_eq!(back, p);
}

#[test]
fn rejects_unknown_kind_via_deny_unknown_fields() {
    let r: Result<RolePrecondition, _> =
        serde_json::from_str(r#"{"kind":"requires_bundle_path","ptr":"/x","extra":1}"#);
    assert!(r.is_err(), "deny_unknown_fields should reject extra fields");
}
