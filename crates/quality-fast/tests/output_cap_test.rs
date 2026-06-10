//! Regression fence for `Check::with_output_capped` — the per-check output
//! bound applied by `quality-mech` at report emission after progress stripping.
//! Pins INV-review-mechanical-blocker-actionable guarantee (1): a failing check
//! whose raw output exceeds the cap still yields its diagnostic lines in the
//! per-check Blocker because the cap is tail-trimmed (diagnostics appear at the
//! end of cargo output, after hundreds of build-progress lines).
//!
//! No inline `#[cfg(test)]` in src/ — satisfies
//! `arch-ban-inline-cfg-test-in-src.cypher`.

use quality_fast::Check;

#[test]
fn capped_output_preserves_error_lines_at_tail() {
    // Build a large stderr buffer: many Compiling lines followed by the actual
    // error diagnostics. After capping, only the tail survives — which is where
    // cargo writes the actionable error lines.
    let mut lines: Vec<String> = (0..500)
        .map(|i| format!("   Compiling dep{i} v1.0.0"))
        .collect();
    lines.push("error[E0308]: mismatched types".to_string());
    lines.push("  --> src/lib.rs:42:5".to_string());
    lines.push("  = note: expected `i32`, found `&str`".to_string());
    let big_stderr = lines.join("\n");

    let cap = 1024usize;
    assert!(
        big_stderr.len() > cap,
        "test requires stderr exceeding the cap ({} <= {})",
        big_stderr.len(),
        cap
    );

    let check = Check {
        name: "clippy[foo]".to_string(),
        ok: false,
        stdout: String::new(),
        stderr: big_stderr,
    };
    let capped = check.with_output_capped(cap);

    assert!(
        capped.stderr.len() <= cap,
        "capped stderr must not exceed cap: {} > {}",
        capped.stderr.len(),
        cap
    );
    assert!(
        capped.stderr.contains("error[E0308]: mismatched types"),
        "error marker must survive the cap (tail-trim preserves end-of-output diagnostics): {:?}",
        &capped.stderr[..capped.stderr.len().min(200)]
    );
    assert!(
        capped.stderr.contains("src/lib.rs:42:5"),
        "file:line must survive the cap: {:?}",
        &capped.stderr[..capped.stderr.len().min(200)]
    );
}

#[test]
fn cap_does_not_truncate_output_within_budget() {
    let short = "error[E0308]: mismatch\n  --> foo.rs:1:1";
    let check = Check {
        name: "clippy[bar]".to_string(),
        ok: false,
        stdout: String::new(),
        stderr: short.to_string(),
    };
    let capped = check.with_output_capped(4096);
    assert_eq!(
        capped.stderr, short,
        "output within cap must be preserved verbatim"
    );
}

#[test]
fn cap_applied_after_progress_strip_keeps_diagnostics() {
    // Simulate the quality-mech pipeline: strip progress then cap.
    // The combined operation must still yield the error lines.
    let mut lines: Vec<String> = (0..200)
        .map(|i| format!("   Compiling crate{i} v0.1.0"))
        .collect();
    lines.push("error: unused variable `x`".to_string());
    lines.push("  --> src/main.rs:5:9".to_string());
    let raw = lines.join("\n");

    let check = Check {
        name: "clippy[baz]".to_string(),
        ok: false,
        stdout: String::new(),
        stderr: raw,
    };
    let processed = check.with_progress_stripped().with_output_capped(4096);

    assert!(
        processed.stderr.contains("error: unused variable"),
        "error must survive strip+cap: {:?}",
        &processed.stderr[..processed.stderr.len().min(200)]
    );
    assert!(
        processed.stderr.contains("src/main.rs:5:9"),
        "file:line must survive strip+cap: {:?}",
        &processed.stderr[..processed.stderr.len().min(200)]
    );
    // Compiling lines are stripped — they must not appear in the output.
    assert!(
        !processed.stderr.contains("Compiling crate0"),
        "progress lines must be stripped before cap"
    );
}
