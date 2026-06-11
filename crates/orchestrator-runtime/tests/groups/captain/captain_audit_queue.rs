//! Regression tests for the `audit-queue` trigger-composition engine.
//!
//! Tests call `compose_audit_queue` directly (pub surface only) against
//! fixture directories — no shelling out to the captain binary and no reads
//! from the live `docs/audit` ledger.

use orchestrator_runtime::cli_audit_queue::{
    compose_audit_queue, parse_xray_contexts, AuditQueueEntry, AuditSignal,
};
use std::fs;
use std::path::Path;

/// Write a minimal `docs/audit/<name>.toml` fixture into `dir`.
fn write_audit_toml(dir: &Path, name: &str, last_audited: &str) {
    fs::write(
        dir.join(format!("{name}.toml")),
        format!(
            "last-audited = \"{last_audited}\"\nbrief-id = \"test\"\nfindings-summary = \"test\"\n"
        ),
    )
    .expect("write fixture toml");
}

fn find_entry<'a>(entries: &'a [AuditQueueEntry], ctx: &str) -> Option<&'a AuditQueueEntry> {
    entries.iter().find(|e| e.context == ctx)
}

// ── Staleness signal ─────────────────────────────────────────────────────────

#[test]
fn stale_context_is_queued_with_staleness_signal() {
    let dir = tempfile::tempdir().expect("tempdir");
    // 2020-01-01 is always older than 6 months from any plausible test run date.
    write_audit_toml(dir.path(), "old_context", "2020-01-01");

    let entries = compose_audit_queue(dir.path(), &[]);
    let entry = find_entry(&entries, "old_context").expect("old_context must appear");
    assert!(
        entry.signals.contains(&AuditSignal::Staleness),
        "stale context must carry Staleness signal; got {:?}",
        entry.signals
    );
    assert_eq!(
        entry.last_audited.as_deref(),
        Some("2020-01-01"),
        "last_audited must be populated from the toml"
    );
}

#[test]
fn fresh_context_is_absent_from_queue() {
    let dir = tempfile::tempdir().expect("tempdir");
    // 2099-01-01 is always in the future relative to any plausible test run date.
    write_audit_toml(dir.path(), "new_context", "2099-01-01");

    let entries = compose_audit_queue(dir.path(), &[]);
    assert!(
        find_entry(&entries, "new_context").is_none(),
        "fresh context must not appear in the queue; entries: {entries:?}"
    );
}

// ── X-ray signal (absent) ────────────────────────────────────────────────────

#[test]
fn absent_xray_command_does_not_abort_composition() {
    // graph-specs is not on PATH in the test environment; the signal must
    // degrade silently — compose_audit_queue must succeed and return a result
    // that contains no Xray-attributed entries.
    let dir = tempfile::tempdir().expect("tempdir");
    let entries = compose_audit_queue(dir.path(), &[]);
    let xray_entries: Vec<_> = entries
        .iter()
        .filter(|e| e.signals.contains(&AuditSignal::Xray))
        .collect();
    assert!(
        xray_entries.is_empty(),
        "absent graph-specs must contribute no Xray entries; got {xray_entries:?}"
    );
}

#[test]
fn parse_xray_contexts_returns_empty_for_coarse_output() {
    // The current graph-specs output is coarse (no per-context lines).
    // parse_xray_contexts must return an empty vec for this format.
    let coarse = "611 pub fn uncited / 0 cited / all orphaned\n";
    let contexts = parse_xray_contexts(coarse);
    assert!(
        contexts.is_empty(),
        "coarse output must yield no contexts; got {contexts:?}"
    );
}

#[test]
fn parse_xray_contexts_parses_context_lines() {
    // Validate the parser when per-context lines are present.
    let output = "context: agent_contract   uncited=12\ncontext: briefing  uncited=3\n";
    let contexts = parse_xray_contexts(output);
    assert_eq!(contexts, vec!["agent_contract", "briefing"]);
}

// ── On-demand signal ─────────────────────────────────────────────────────────

#[test]
fn on_demand_context_always_appears() {
    let dir = tempfile::tempdir().expect("tempdir");
    let on_demand = vec!["my_context".to_string()];

    let entries = compose_audit_queue(dir.path(), &on_demand);
    let entry = find_entry(&entries, "my_context").expect("on-demand context must appear");
    assert!(
        entry.signals.contains(&AuditSignal::OnDemand),
        "on-demand context must carry OnDemand signal; got {:?}",
        entry.signals
    );
}

#[test]
fn on_demand_context_appears_even_without_audit_toml() {
    let dir = tempfile::tempdir().expect("tempdir");
    // No toml written — context has no audit record.
    let on_demand = vec!["unknown_context".to_string()];

    let entries = compose_audit_queue(dir.path(), &on_demand);
    let entry = find_entry(&entries, "unknown_context").expect("on-demand context must appear");
    assert!(
        entry.last_audited.is_none(),
        "context without audit record must have no last_audited"
    );
}

// ── Priority ordering ────────────────────────────────────────────────────────

#[test]
fn dual_signal_entry_precedes_single_signal_entry() {
    let dir = tempfile::tempdir().expect("tempdir");
    // "alpha_context" fires two signals: Staleness + OnDemand.
    write_audit_toml(dir.path(), "alpha_context", "2020-01-01");
    // "beta_context" fires one signal: OnDemand only.
    let on_demand = vec!["alpha_context".to_string(), "beta_context".to_string()];

    let entries = compose_audit_queue(dir.path(), &on_demand);

    let alpha_pos = entries
        .iter()
        .position(|e| e.context == "alpha_context")
        .expect("alpha_context must appear");
    let beta_pos = entries
        .iter()
        .position(|e| e.context == "beta_context")
        .expect("beta_context must appear");

    assert!(
        alpha_pos < beta_pos,
        "dual-signal entry (alpha_context) must precede single-signal entry (beta_context); \
         got alpha={alpha_pos} beta={beta_pos} in {entries:?}"
    );
}

// ── Merged attribution ───────────────────────────────────────────────────────

#[test]
fn context_firing_two_signals_yields_one_row_with_both() {
    let dir = tempfile::tempdir().expect("tempdir");
    // Make the context both stale AND on-demand.
    write_audit_toml(dir.path(), "dual_context", "2020-01-01");
    let on_demand = vec!["dual_context".to_string()];

    let entries = compose_audit_queue(dir.path(), &on_demand);

    // Must appear exactly once.
    let matching: Vec<_> = entries
        .iter()
        .filter(|e| e.context == "dual_context")
        .collect();
    assert_eq!(
        matching.len(),
        1,
        "dual-firing context must produce exactly one row; got {matching:?}"
    );

    let entry = matching[0];
    assert!(
        entry.signals.contains(&AuditSignal::Staleness),
        "row must carry Staleness; signals: {:?}",
        entry.signals
    );
    assert!(
        entry.signals.contains(&AuditSignal::OnDemand),
        "row must carry OnDemand; signals: {:?}",
        entry.signals
    );
}
