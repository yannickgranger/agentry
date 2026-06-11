//! Regression tests for the `dream_listener` serialization paths retired by
//! #1856. `emit_brief_failed_trigger` is a private function; these tests
//! exercise the building block it relies on:
//!
//! - `serde_json::to_value(Trigger::BriefFailed)` — the call that was
//!   previously `.expect()`-guarded. The test documents that the call
//!   succeeds (unit variant + `serde(rename_all = "snake_case")` →
//!   always serializable) and asserts the expected JSON value so any
//!   serde-attribute regression is caught early.
//!
//! Pure unit tests — no Redis, no `#[ignore]`.

use orchestrator_types::Trigger;

#[test]
fn trigger_brief_failed_to_value_is_ok() {
    let result = serde_json::to_value(Trigger::BriefFailed);
    assert!(
        result.is_ok(),
        "Trigger::BriefFailed must serialize without error (was previously \
         .expect()-guarded in emit_brief_failed_trigger); got {result:?}"
    );
}

#[test]
fn trigger_brief_failed_value_is_snake_case_string() {
    let value = serde_json::to_value(Trigger::BriefFailed)
        .expect("Trigger::BriefFailed serializes");
    assert_eq!(
        value,
        serde_json::Value::String("brief_failed".into()),
        "Trigger::BriefFailed with serde rename_all=snake_case must produce \
         the string \"brief_failed\"; a rename-attribute change would silently \
         break the dreaming trigger envelope consumed by meta_captain_dispatcher"
    );
}
