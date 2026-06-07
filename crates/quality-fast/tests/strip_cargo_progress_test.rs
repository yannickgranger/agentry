//! Regression fence for `quality_fast::strip_cargo_progress` — the filter
//! that keeps cargo diagnostics from being crowded out of reviewer-mechanical's
//! byte-capped rework feedback by build-progress noise. The peer-test layout
//! satisfies `arch-ban-inline-cfg-test-in-src.cypher` (no inline `#[cfg(test)]`
//! in `src/`).

use quality_fast::strip_cargo_progress;

#[test]
fn drops_progress_lines_keeps_diagnostics() {
    // NB: no `\`-newline continuation — that escape strips the next line's
    // leading whitespace, which would defeat the indented-status-line cases.
    let raw = concat!(
        "   Compiling proc-macro2 v1.0.106\n",
        "   Compiling serde v1.0.228\n",
        "    Checking quality-fast v0.1.0\n",
        "error[E0433]: failed to resolve: use of undeclared crate or module `foo`\n",
        "  --> crates/quality-fast/src/lib.rs:42:5\n",
        "   |\n",
        "42 |     foo::bar();\n",
        "   |     ^^^ use of undeclared crate or module `foo`\n",
        "   = note: some note\n",
        "    Finished `dev` profile\n",
        "error: could not compile `quality-fast` (lib) due to 1 previous error",
    );

    let out = strip_cargo_progress(raw);

    // Progress noise is gone.
    assert!(
        !out.contains("Compiling proc-macro2"),
        "progress not stripped: {out}"
    );
    assert!(
        !out.contains("Checking quality-fast"),
        "progress not stripped: {out}"
    );
    assert!(
        !out.contains("Finished `dev`"),
        "progress not stripped: {out}"
    );

    // Every actionable diagnostic line survives.
    assert!(out.contains("error[E0433]: failed to resolve"));
    assert!(out.contains("--> crates/quality-fast/src/lib.rs:42:5"));
    assert!(out.contains("= note: some note"));
    assert!(out.contains("could not compile `quality-fast`"));
}

#[test]
fn keeps_column_zero_lines_and_test_running_context() {
    // `Running` is intentionally NOT a status verb (cargo test binary context).
    // Column-0 lines (panics, test result lines) are always kept.
    let raw = concat!(
        "     Running unittests src/lib.rs (target/debug/deps/x-abc)\n",
        "thread 'main' panicked at src/lib.rs:10:5:\n",
        "assertion failed: left == right\n",
        "test result: FAILED. 1 passed; 1 failed",
    );
    let out = strip_cargo_progress(raw);
    assert!(
        out.contains("Running unittests"),
        "test-binary context dropped: {out}"
    );
    assert!(out.contains("thread 'main' panicked"));
    assert!(out.contains("test result: FAILED"));
}

#[test]
fn empty_input_is_empty() {
    assert_eq!(strip_cargo_progress(""), "");
}
