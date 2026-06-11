//! Regression tests pinning the unwrap-fence threshold alignment.
//!
//! The unwraps row in FENCE_MATRIX must be SeverityAtLeast(Low) so that
//! ra-query is invoked with --severity low and returns every unwrap site
//! the reviewer tier rejects:
//!
//!   Low    — test-fn .unwrap()
//!   Medium — plain production .unwrap()
//!   High   — (none assigned by current ra-query ladder)
//!   Critical — .ok()/.err().unwrap(), unwrap-in-loop
//!
//! Diff-scoping is provided by run_fence: only changed *.rs files are
//! passed to ra-query, so pre-existing debt in untouched code is never
//! flagged.
//!
//! (per reviewer_fence.md ## Threshold and ## UnwrapSeverity — the ladder
//!  Low < Medium < High < Critical with >= comparison;
//!  INV-reviewer_fence-threshold-comparison is unchanged: Blocker-only)

use agentry_role_runtime::precommit_gate::{
    unwraps_to_findings, FenceKind, Threshold, UnwrapSeverity, FENCE_MATRIX,
};
use orchestrator_types::review::{FindingOrigin, Severity};
use serde_json::json;

/// FENCE_MATRIX must carry SeverityAtLeast(Low) for the Unwraps row so that
/// run_metric_fences_for_file invokes ra-query with --severity low and
/// returns all unwrap sites the reviewer tier rejects.
#[test]
fn unwrap_threshold_is_low() {
    let Some(entry) = FENCE_MATRIX
        .iter()
        .find(|(k, _, _)| *k == FenceKind::Unwraps)
    else {
        panic!("unwraps row missing from FENCE_MATRIX");
    };
    assert_eq!(entry.1, Threshold::SeverityAtLeast(UnwrapSeverity::Low));
}

/// A plain production .unwrap() sits at Medium in the ra-query severity
/// ladder. unwraps_to_findings must emit a Blocker for it, confirming that
/// Medium-severity sites returned by ra-query --severity low are caught.
#[test]
fn unwraps_plain_production_unwrap_emits_blocker() {
    let json = json!({
        "functions": [{
            "name": "produce",
            "line": 5,
            "unwraps": [{ "line": 7, "method": "unwrap", "severity": "medium" }],
        }],
    });
    let v = unwraps_to_findings("src/lib.rs", &json);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].severity, Severity::Blocker);
    match &v[0].origin {
        FindingOrigin::Mechanical { rule, .. } => {
            assert_eq!(rule.as_deref(), Some("unwraps"));
        }
        other => panic!("expected Mechanical origin, got {other:?}"),
    }
}

/// A test-fn .unwrap() sits at Low in the ra-query severity ladder.
/// unwraps_to_findings must emit a Blocker for it — previously these were
/// filtered out by --severity high; the new SeverityAtLeast(Low) threshold
/// ensures ra-query returns them and the fence catches them.
#[test]
fn unwraps_test_fn_unwrap_emits_blocker() {
    let json = json!({
        "functions": [{
            "name": "test_something",
            "line": 100,
            "unwraps": [{ "line": 102, "method": "unwrap", "severity": "low" }],
        }],
    });
    let v = unwraps_to_findings("src/lib.rs", &json);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].severity, Severity::Blocker);
}

/// Critical shapes (.ok()/.err().unwrap(), unwrap-in-loop) sit at Critical
/// in the ra-query ladder. They must still trip the fence after the
/// threshold change to SeverityAtLeast(Low).
#[test]
fn unwraps_critical_shape_emits_blocker() {
    let json = json!({
        "functions": [{
            "name": "risky",
            "line": 10,
            "unwraps": [{ "line": 12, "method": "unwrap", "severity": "critical" }],
        }],
    });
    let v = unwraps_to_findings("src/lib.rs", &json);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].severity, Severity::Blocker);
}

/// Diff-scoping: run_fence passes only changed *.rs files to ra-query and
/// therefore to unwraps_to_findings. A file not in the diff is never passed
/// to this function, so it can never produce findings. This test pins the
/// scoping property at the function boundary: findings are attributed only
/// to the file argument, and a file whose JSON reports no unwrap sites
/// (the empty-functions case that unchanged files map to) produces nothing.
#[test]
fn unwraps_findings_scoped_to_queried_file() {
    let json = json!({
        "functions": [{
            "name": "f",
            "line": 1,
            "unwraps": [{ "line": 2, "method": "unwrap", "severity": "medium" }],
        }],
    });
    let v = unwraps_to_findings("src/a.rs", &json);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].file.as_deref(), Some("src/a.rs"));
    // A file absent from the diff is never passed to this function — the
    // empty-JSON case below models that absence.
    let empty = json!({"functions": []});
    assert!(unwraps_to_findings("src/b.rs", &empty).is_empty());
}
