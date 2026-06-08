//! Regression guard for the ci-watcher red-CI seam.
//!
//! The bin's `emit_ci_red` must derive its finding message from the pure
//! `ci_red_finding_message` helper (which NAMES the unenumerable-context
//! case) rather than open-coding the opaque `(no context)` fallback, and the
//! emitted event must flag whether the failing contexts were enumerable.
//! Mirrors `lifecycle_observability_test.rs`: parses the source as text.

use std::fs;
use std::path::PathBuf;

fn ci_watcher_bin_src() -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("bin")
        .join("ci_watcher_runner.rs");
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()))
}

#[test]
fn emit_ci_red_routes_through_the_named_message_helper() {
    let src = ci_watcher_bin_src();
    assert!(
        src.contains("ci_red_finding_message"),
        "emit_ci_red must build its finding via the pure ci_red_finding_message \
         helper so the unenumerable-context case is named, not opaque"
    );
}

#[test]
fn emit_ci_red_drops_the_opaque_no_context_marker() {
    let src = ci_watcher_bin_src();
    // Guard the EMITTED value (the quoted string literal), not mere mentions:
    // doc comments may still reference the old marker to document the fix.
    assert!(
        !src.contains("\"(no context)\""),
        "the opaque `(no context)` string literal must no longer be emitted — it \
         made the 2026-05-29 canary's red-CI finding illegible"
    );
}

#[test]
fn emit_ci_red_event_flags_enumerability() {
    let src = ci_watcher_bin_src();
    assert!(
        src.contains("enumerable"),
        "the CI-red event must record whether the failing contexts were \
         enumerable so the transit (named vs unreadable) is greppable"
    );
}

#[test]
fn emit_ci_red_classifies_before_routing() {
    let src = ci_watcher_bin_src();
    assert!(
        src.contains("classify_ci_failure"),
        "emit_ci_red must call classify_ci_failure to distinguish infra from \
         code failures before deciding the verdict (INV-InfraBlockerNoBump)"
    );
}

#[test]
fn emit_ci_red_emits_infra_blocker_for_infra_failures() {
    let src = ci_watcher_bin_src();
    assert!(
        src.contains("emit_infra_blocker"),
        "emit_ci_red must call emit_infra_blocker for infrastructure-classified \
         CI failures so the operator sees the advisory signal on the trace stream"
    );
}

#[test]
fn emit_ci_red_uses_infra_ci_cause_for_infra_failures() {
    let src = ci_watcher_bin_src();
    assert!(
        src.contains("infra_ci"),
        "the infrastructure CI failure branch must emit done with cause \
         'infra_ci' so operators and dashboards can distinguish it from \
         poll-exhaustion rework_needed events"
    );
}
