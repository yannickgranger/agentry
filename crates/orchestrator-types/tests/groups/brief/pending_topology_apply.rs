use orchestrator_types::pending_topology_apply::pending_topology_apply_key;
use orchestrator_types::{
    now, PendingTopologyApply, ProjectSlug, PENDING_TOPOLOGY_APPLY_STALE_AFTER_SECONDS,
};

// ---------------------------------------------------------------------------
// Key accessor — per-project
// ---------------------------------------------------------------------------

#[test]
fn key_is_namespaced_by_project() {
    assert_eq!(
        pending_topology_apply_key(&ProjectSlug("qbot-core".to_string())),
        "agentry:pending_topology_apply:qbot-core",
        "well-known key shape (prefix + project slug) must not change without a migration"
    );
}

#[test]
fn distinct_projects_get_distinct_keys() {
    let a = pending_topology_apply_key(&ProjectSlug("alpha".to_string()));
    let b = pending_topology_apply_key(&ProjectSlug("beta".to_string()));
    assert_ne!(
        a, b,
        "each project must carry an independent hold (distinct keys)"
    );
}

// ---------------------------------------------------------------------------
// Serde round-trip
// ---------------------------------------------------------------------------

fn sample_marker() -> PendingTopologyApply {
    PendingTopologyApply {
        project: ProjectSlug("qbot-core".to_string()),
        requesting_session: "captain-cli".to_string(),
        requested_at: now(),
        quiesced_at: None,
    }
}

#[test]
fn serde_round_trip() {
    let marker = sample_marker();
    let json = serde_json::to_string(&marker).expect("serialize");
    let decoded: PendingTopologyApply = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(decoded, marker);
}

#[test]
fn old_record_without_quiesced_at_deserializes_as_none() {
    // Backward-compat: a marker written before the quiesced_at field was
    // added must deserialize with quiesced_at = None, not fail.
    let old_json =
        r#"{"project":"qbot-core","requesting_session":"s","requested_at":"2026-01-01T00:00:00Z"}"#;
    let decoded: PendingTopologyApply = serde_json::from_str(old_json)
        .expect("old record must deserialize even without quiesced_at");
    assert!(
        decoded.quiesced_at.is_none(),
        "quiesced_at must default to None for old records"
    );
}

#[test]
fn quiesced_at_none_is_omitted_from_json() {
    let marker = sample_marker(); // quiesced_at: None
    let json = serde_json::to_string(&marker).expect("serialize");
    assert!(
        !json.contains("quiesced_at"),
        "quiesced_at = None must be omitted from the serialized JSON (skip_serializing_if)"
    );
}

#[test]
fn project_round_trips_as_transparent_string() {
    let marker = sample_marker();
    let json = serde_json::to_string(&marker).expect("serialize");
    assert!(
        json.contains("\"project\":\"qbot-core\""),
        "ProjectSlug is transparent — it must serialize as a bare string, not a wrapper object"
    );
}

// ---------------------------------------------------------------------------
// Marker age / staleness (boot suspect-announce)
// ---------------------------------------------------------------------------

#[test]
fn age_seconds_is_elapsed_since_requested_at() {
    let mut marker = sample_marker();
    let base = now();
    marker.requested_at = base - chrono::Duration::seconds(120);
    assert_eq!(marker.age_seconds(base), 120);
}

#[test]
fn age_seconds_saturates_at_zero_for_future_requested_at() {
    // Clock skew: a marker stamped slightly in the future must not yield a
    // negative age (which would underflow the staleness comparison).
    let mut marker = sample_marker();
    let base = now();
    marker.requested_at = base + chrono::Duration::seconds(30);
    assert_eq!(marker.age_seconds(base), 0);
}

#[test]
fn fresh_marker_is_not_stale() {
    let mut marker = sample_marker();
    let base = now();
    marker.requested_at =
        base - chrono::Duration::seconds(PENDING_TOPOLOGY_APPLY_STALE_AFTER_SECONDS - 1);
    assert!(
        !marker.is_stale(base),
        "a marker just under the threshold must not be flagged stale"
    );
}

#[test]
fn marker_past_threshold_is_stale() {
    let mut marker = sample_marker();
    let base = now();
    marker.requested_at =
        base - chrono::Duration::seconds(PENDING_TOPOLOGY_APPLY_STALE_AFTER_SECONDS + 1);
    assert!(
        marker.is_stale(base),
        "a marker past the staleness threshold must be flagged suspect"
    );
}

#[test]
fn marker_exactly_at_threshold_is_not_stale() {
    // `is_stale` uses strict `>`; the boundary second is not yet suspect.
    let mut marker = sample_marker();
    let base = now();
    marker.requested_at =
        base - chrono::Duration::seconds(PENDING_TOPOLOGY_APPLY_STALE_AFTER_SECONDS);
    assert!(
        !marker.is_stale(base),
        "the exact-threshold marker must not be flagged stale (strict greater-than)"
    );
}
