//! Pure-function tests for `compute_shipped_rate_series`.
//!
//! No Redis, no infrastructure — fixtures only.
//! Covers: bookkeeping exclusion, mixed verdicts, out-of-order timestamp
//! normalization (chronological sort), and the fewer-than-window edge case.

use orchestrator_dashboard::routes::views::compute_shipped_rate_series;

#[test]
fn empty_input_returns_none() {
    assert!(compute_shipped_rate_series(&[]).is_none());
}

#[test]
fn all_in_flight_returns_none() {
    let rows = [
        (false, "submitted", "2026-06-01"),
        (false, "coder-agentry", "2026-06-02"),
    ];
    assert!(
        compute_shipped_rate_series(&rows).is_none(),
        "in-flight records are not terminal and must not appear in the series"
    );
}

#[test]
fn bookkeeping_shipped_excluded_from_count_and_rolling() {
    // 1 bookkeeping shipped + 1 work shipped → only 1 work brief in series
    let rows = [
        (true, "shipped", "2026-06-01"),  // bookkeeping — must be excluded
        (false, "shipped", "2026-06-02"), // work — must be included
    ];
    let (series, rolling, cumulative) =
        compute_shipped_rate_series(&rows).expect("one terminal work record present");
    assert_eq!(series.len(), 1, "bookkeeping row must not appear in series");
    assert!(
        (rolling - 100.0).abs() < 0.01,
        "rolling should be 100% (1 shipped), got {rolling}"
    );
    assert!((cumulative - 100.0).abs() < 0.01);
}

#[test]
fn bookkeeping_failed_excluded() {
    // bookkeeping failed + 2 work records (1 failed, 1 shipped)
    let rows = [
        (true, "failed", "2026-06-01"),   // bookkeeping — excluded
        (false, "failed", "2026-06-02"),  // work failed — included
        (false, "shipped", "2026-06-03"), // work shipped — included
    ];
    let (series, rolling, cumulative) =
        compute_shipped_rate_series(&rows).expect("two terminal work records");
    assert_eq!(series.len(), 2, "only 2 work records should appear");
    // window >= n=2 → rolling at last = 1 shipped / 2 = 50%
    assert!(
        (rolling - 50.0).abs() < 0.01,
        "rolling should be 50%, got {rolling}"
    );
    assert!((cumulative - 50.0).abs() < 0.01);
}

#[test]
fn mixed_shipped_and_failed_correct_rolling_per_point() {
    // 4 work briefs in chronological order: shipped, failed, shipped, shipped
    let rows = [
        (false, "shipped", "2026-06-01"),
        (false, "failed", "2026-06-02"),
        (false, "shipped", "2026-06-03"),
        (false, "shipped", "2026-06-04"),
    ];
    let (series, rolling, cumulative) =
        compute_shipped_rate_series(&rows).expect("four terminal work records");
    assert_eq!(series.len(), 4);
    // All 4 fit in window (window=10 > n=4) → rolling at last = 3/4 = 75%
    assert!(
        (rolling - 75.0).abs() < 0.01,
        "rolling (last point, window covers all 4) should be 75%, got {rolling}"
    );
    assert!((cumulative - 75.0).abs() < 0.01);

    // Verify rolling rate at each chronological point
    let (_, pct_0) = series[0];
    assert!((pct_0 - 100.0).abs() < 0.01, "point 0: 1/1 shipped = 100%");
    let (_, pct_1) = series[1];
    assert!((pct_1 - 50.0).abs() < 0.01, "point 1: 1/2 shipped = 50%");
    let (_, pct_2) = series[2];
    assert!((pct_2 - 66.67).abs() < 0.5, "point 2: 2/3 shipped ≈ 67%");
}

#[test]
fn out_of_order_timestamps_normalized_to_chronological() {
    // 11 records: 9 shipped (early dates "2026-06-01" to "2026-06-09"),
    // then 2 failed (late dates "2026-06-10" and "2026-06-11").
    // Input arrives in REVERSE chronological order (latest first).
    // With window=10: rolling at last position covers indices [1..10]
    // = [s2..s9, f10, f11] = 8 shipped / 10 = 80%.
    let rows = [
        (false, "failed", "2026-06-11"), // reversed order in input
        (false, "failed", "2026-06-10"),
        (false, "shipped", "2026-06-09"),
        (false, "shipped", "2026-06-08"),
        (false, "shipped", "2026-06-07"),
        (false, "shipped", "2026-06-06"),
        (false, "shipped", "2026-06-05"),
        (false, "shipped", "2026-06-04"),
        (false, "shipped", "2026-06-03"),
        (false, "shipped", "2026-06-02"),
        (false, "shipped", "2026-06-01"), // earliest, last in input
    ];
    let (series, rolling, _) =
        compute_shipped_rate_series(&rows).expect("11 terminal work records");
    assert_eq!(series.len(), 11);
    // If correctly sorted chronological: rolling at last = 8/10 = 80%
    assert!(
        (rolling - 80.0).abs() < 0.01,
        "rolling should be 80% (chronological sort required), got {rolling}"
    );
    // First chronological point (2026-06-01) is shipped → rolling 1/1 = 100%
    let (shipped_0, pct_0) = series[0];
    assert!(
        shipped_0,
        "first chronological point must be a shipped record"
    );
    assert!(
        (pct_0 - 100.0).abs() < 0.01,
        "first point rolling should be 100%, got {pct_0}"
    );
}

#[test]
fn fewer_than_window_edge_uses_all_available_records() {
    // 3 records (< window=10): 1 shipped, 2 failed.
    // The window shrinks to 3 for the last point.
    let rows = [
        (false, "shipped", "2026-06-01"),
        (false, "failed", "2026-06-02"),
        (false, "failed", "2026-06-03"),
    ];
    let (series, rolling, cumulative) =
        compute_shipped_rate_series(&rows).expect("three terminal work records");
    assert_eq!(series.len(), 3);
    // Rolling at last: window includes all 3 = 1/3 ≈ 33.3%
    assert!(
        (rolling - 33.33).abs() < 0.5,
        "fewer-than-window should use all available, got {rolling}"
    );
    assert!(
        (cumulative - 33.33).abs() < 0.5,
        "cumulative should also be 1/3, got {cumulative}"
    );
}
