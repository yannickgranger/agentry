//! Data-layer coverage for the dashboard recon surface (#1968).
//!
//! A brief in the FSM-suppressed recon pass has a `:body` but no `:state`, so
//! `derive_active_briefs` misses it and the orphan scan would render it as a
//! red ORPHANED false positive (or drop it when its `:trace` is still empty).
//! `build_recon_row` is the data-layer derivation that tags such a brief
//! `_dashboard_state = "recon"` instead. These tests pin the tag + field
//! carry-through without redis or HTML — the render badge keys off the tag.

use orchestrator_dashboard::routes::views::{build_orphan_row, build_recon_row};
use serde_json::{json, Value};

fn sample_body() -> Value {
    json!({
        "topology": { "name": "agentry-self-host-v0", "version": 1 },
        "submitted_at": "2026-06-12T17:36:00Z",
        "payload": {
            "target_repo": "yg/agentry",
            "pr_title": "fix: something",
            "issue_number": 1968,
            "issue_title": "daemon liveness"
        }
    })
}

#[test]
fn recon_row_is_tagged_recon_not_orphaned() {
    let row = build_recon_row("brf_in_recon".to_string(), &sample_body());
    assert_eq!(
        row.get("_dashboard_state").and_then(Value::as_str),
        Some("recon"),
        "a brief mid-recon must be tagged `recon`, never `orphaned` — the badge keys off this"
    );
}

#[test]
fn orphan_row_stays_tagged_orphaned() {
    // Guard: the recon refactor must not silently change the orphan tag.
    let row = build_orphan_row("brf_orphaned".to_string(), &sample_body());
    assert_eq!(
        row.get("_dashboard_state").and_then(Value::as_str),
        Some("orphaned"),
        "the orphan surface tag must be unchanged by the recon refactor"
    );
}

#[test]
fn recon_row_carries_body_fields() {
    let row = build_recon_row("brf_in_recon".to_string(), &sample_body());
    assert_eq!(row.get("id").and_then(Value::as_str), Some("brf_in_recon"));
    assert_eq!(
        row.get("target_repo").and_then(Value::as_str),
        Some("yg/agentry"),
        "recon row must surface target_repo for the operator blurb"
    );
    assert_eq!(
        row.pointer("/payload/issue_number").and_then(Value::as_u64),
        Some(1968),
        "recon row must surface issue_number for the 'what' blurb"
    );
    assert!(
        row.get("topology").is_some(),
        "recon row must carry topology through"
    );
}

#[test]
fn recon_and_orphan_rows_share_common_fields() {
    // Both rows derive their common fields from the same body extraction —
    // only the `_dashboard_state` tag differs.
    let body = sample_body();
    let recon = build_recon_row("brf_x".to_string(), &body);
    let orphan = build_orphan_row("brf_x".to_string(), &body);
    for field in ["id", "topology", "submitted_at", "target_repo", "pr_title"] {
        assert_eq!(
            recon.get(field),
            orphan.get(field),
            "field `{field}` must be identical between recon and orphan rows"
        );
    }
    assert_ne!(
        recon.get("_dashboard_state"),
        orphan.get("_dashboard_state"),
        "only the state tag distinguishes the two surfaces"
    );
}
