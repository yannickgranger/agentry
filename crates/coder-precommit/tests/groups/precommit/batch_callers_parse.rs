//! Regression pins for the canonical batch-callers parse
//! (`specs/concepts/ra_query.md ## RaQueryClient`, #1943): input-order
//! mapping, result-count validation, bare-object single-position shape,
//! and the per-entry unrecognised-shape signal consumers map to their own
//! degrade semantics.

use coder_precommit::ra_query::{RaQueryClient, RaQueryOutcome};
use serde_json::json;

#[test]
fn multi_position_array_maps_counts_in_input_order() {
    let v = json!([
        {"origin": "a.rs:1:1", "callers": [{"f": 1}, {"f": 2}]},
        {"origin": "b.rs:2:2", "callers": []},
        {"origin": "c.rs:3:3", "callers": [{"f": 1}]},
    ]);
    match RaQueryClient::parse_batch_callers(&v, 3) {
        RaQueryOutcome::Ok(counts) => {
            assert_eq!(counts, vec![Some(2), Some(0), Some(1)]);
        }
        _ => panic!("expected Ok for well-formed batch array"),
    }
}

#[test]
fn result_count_mismatch_is_malformed_never_a_silent_zip() {
    let v = json!([
        {"callers": []},
        {"callers": []},
    ]);
    match RaQueryClient::parse_batch_callers(&v, 3) {
        RaQueryOutcome::MalformedJson { detail } => {
            assert!(
                detail.contains("2") && detail.contains("3"),
                "mismatch detail names both counts: {detail}"
            );
        }
        _ => panic!("count mismatch must be MalformedJson"),
    }
}

#[test]
fn multi_position_non_array_response_is_malformed() {
    let v = json!({"callers": []});
    assert!(matches!(
        RaQueryClient::parse_batch_callers(&v, 2),
        RaQueryOutcome::MalformedJson { .. }
    ));
}

#[test]
fn single_position_parses_bare_object_not_one_element_array() {
    let v = json!({"origin": "a.rs:1:1", "callers": [{"f": 1}]});
    match RaQueryClient::parse_batch_callers(&v, 1) {
        RaQueryOutcome::Ok(counts) => assert_eq!(counts, vec![Some(1)]),
        _ => panic!("single-position bare object must parse"),
    }
}

#[test]
fn entry_without_recognisable_callers_shape_is_none() {
    let v = json!([
        {"callers": [{"f": 1}]},
        {"unexpected": true},
    ]);
    match RaQueryClient::parse_batch_callers(&v, 2) {
        RaQueryOutcome::Ok(counts) => assert_eq!(counts, vec![Some(1), None]),
        _ => panic!("expected Ok with per-entry None for unrecognised shape"),
    }
}

#[test]
fn bare_array_entry_counts_by_length() {
    let v = json!([
        [{"f": 1}, {"f": 2}],
        {"callers": []},
    ]);
    match RaQueryClient::parse_batch_callers(&v, 2) {
        RaQueryOutcome::Ok(counts) => assert_eq!(counts, vec![Some(2), Some(0)]),
        _ => panic!("bare-array entry shape must count by length"),
    }
}

#[test]
fn empty_positions_short_circuit_without_spawning() {
    // No ra-query binary is consulted for an empty position set — this must
    // succeed even on hosts without the binary.
    match RaQueryClient::callers_batch_counts(&[], "/nonexistent") {
        RaQueryOutcome::Ok(counts) => assert!(counts.is_empty()),
        _ => panic!("empty positions must short-circuit to Ok(vec![])"),
    }
}
