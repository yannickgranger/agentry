//! Regression tests for the trigger-serialization panic paths retired by
//! #1865 slice 1. Each `.expect()` on `serde_json::to_value(Trigger::X)`
//! was replaced with a structured warn + skip; these tests document that
//! the calls succeed (unit variant + `serde(rename_all = "snake_case")` →
//! always serializable) and assert the expected JSON value so any
//! serde-attribute regression is caught early.
//!
//! Covers fleet_idle_tracker, captain_tick_scheduler, and
//! routine_tick_scheduler. Pure unit tests — no Redis, no `#[ignore]`.

use orchestrator_infra::MissionEngagement;
use orchestrator_runtime::captain_tick_scheduler::build_captain_tick_payload;
use orchestrator_types::Trigger;

// ── Trigger::FleetIdle (fleet_idle_tracker emit path) ────────────────────────

#[test]
fn trigger_fleet_idle_to_value_is_ok() {
    let result = serde_json::to_value(Trigger::FleetIdle);
    assert!(
        result.is_ok(),
        "Trigger::FleetIdle must serialize without error (was previously \
         .expect()-guarded in emit_fleet_idle); got {result:?}"
    );
}

#[test]
fn trigger_fleet_idle_value_is_snake_case_string() {
    let value = serde_json::to_value(Trigger::FleetIdle).expect("Trigger::FleetIdle serializes");
    assert_eq!(
        value,
        serde_json::Value::String("fleet_idle".into()),
        "Trigger::FleetIdle with serde rename_all=snake_case must produce \
         the string \"fleet_idle\"; a rename-attribute change would silently \
         break the dreaming trigger envelope consumed by fleet_idle_tracker"
    );
}

// ── Trigger::CaptainTick (captain_tick_scheduler emit path) ──────────────────

#[test]
fn build_captain_tick_payload_is_ok() {
    let engagement = MissionEngagement {
        captain_instance: "captain-1".into(),
        target_repo: "yg/agentry".into(),
    };
    let result = build_captain_tick_payload("2026-06-11T00:00:00Z", &engagement);
    assert!(
        result.is_ok(),
        "build_captain_tick_payload must return Ok (was previously \
         .expect()-guarded on Trigger::CaptainTick serialize); got {result:?}"
    );
}

#[test]
fn build_captain_tick_payload_trigger_field_is_snake_case_string() {
    let engagement = MissionEngagement {
        captain_instance: "captain-1".into(),
        target_repo: "yg/agentry".into(),
    };
    let payload = build_captain_tick_payload("2026-06-11T00:00:00Z", &engagement)
        .expect("build_captain_tick_payload returns Ok");
    assert_eq!(
        payload.get("trigger").and_then(|v| v.as_str()),
        Some("captain_tick"),
        "captain_tick payload must carry trigger=\"captain_tick\"; a rename \
         of the variant would silently break the dreaming trigger envelope \
         consumed by meta_captain_dispatcher"
    );
}

// ── Trigger::RoutineTick (routine_tick_scheduler emit path) ──────────────────

#[test]
fn trigger_routine_tick_to_value_is_ok() {
    let result = serde_json::to_value(Trigger::RoutineTick);
    assert!(
        result.is_ok(),
        "Trigger::RoutineTick must serialize without error (was previously \
         .expect()-guarded in run_routine_tick_scheduler); got {result:?}"
    );
}

#[test]
fn trigger_routine_tick_value_is_snake_case_string() {
    let value =
        serde_json::to_value(Trigger::RoutineTick).expect("Trigger::RoutineTick serializes");
    assert_eq!(
        value,
        serde_json::Value::String("routine_tick".into()),
        "Trigger::RoutineTick with serde rename_all=snake_case must produce \
         the string \"routine_tick\"; a rename-attribute change would silently \
         break the dreaming trigger envelope consumed by routine_tick_scheduler"
    );
}
