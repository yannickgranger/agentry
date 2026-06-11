//! Captain `audit-queue` command — drift-audit trigger composition engine.
//!
//! Composes the three drift-audit trigger signals defined in
//! `RFC-drift-audit-cadence §4` and returns a prioritized list of bounded
//! contexts that should enter the audit-pass queue.
//!
//! Adding a fourth signal requires one entry in the `signals` vec inside
//! `compose_audit_queue` plus a new `AuditSignal` variant and predicate
//! function — existing predicates and the composition loop are untouched
//! (additive by construction, per `RFC-drift-audit-cadence §4.2`).

use crate::captain_ground::AUDIT_STALENESS_MONTHS;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;

/// Which trigger signal fired for a bounded context.
///
/// Additive extension (`RFC-drift-audit-cadence §4.2`): a new trigger adds a
/// variant here plus a predicate function; existing predicates and the
/// composition loop in `compose_audit_queue` are untouched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditSignal {
    /// Signal 1: X-ray threshold (state-based). Wraps
    /// `graph-specs report --verb-coverage`. Contributes an empty set
    /// silently when the subcommand is absent on the host.
    Xray,
    /// Signal 2: Staleness (time-based). `last-audited` older than
    /// `AUDIT_STALENESS_MONTHS` (the const in `captain_ground`).
    Staleness,
    /// Signal 3: On-demand (operator-driven). Named via `--context <name>`.
    OnDemand,
}

/// One row of the prioritized audit-queue output list.
///
/// A context appears at most once — multiple firing signals merge into one
/// entry (more signals = higher priority). Never dispatches: the entry is
/// display/decision data for the captain only; no brief submission happens
/// from this surface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AuditQueueEntry {
    /// Bounded-context name (file stem of `docs/audit/<context>.toml`).
    pub context: String,
    /// Every signal that fired for this context (complete attribution).
    pub signals: Vec<AuditSignal>,
    /// `last-audited` date string from `docs/audit/<context>.toml`, when present.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_audited: Option<String>,
}

/// TOML shape of `docs/audit/<context>.toml`. Only `last-audited` is consumed.
#[derive(serde::Deserialize)]
struct AuditRecord {
    #[serde(rename = "last-audited")]
    last_audited: Option<String>,
}

/// Scan `audit_dir` and return a map from context name (file stem) to its
/// `last-audited` date string. Silently skips files that are unreadable,
/// non-TOML, or missing the `last-audited` field.
pub fn scan_audit_dir(audit_dir: &Path) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(audit_dir) else {
        return map;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("toml") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let Ok(content) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(record) = toml::from_str::<AuditRecord>(&content) else {
            continue;
        };
        if let Some(date) = record.last_audited {
            map.insert(stem.to_string(), date);
        }
    }
    map
}

/// Returns context names whose `last-audited` is older than `AUDIT_STALENESS_MONTHS`.
/// Silently skips entries with unparseable date strings.
fn staleness_signal(audit_records: &BTreeMap<String, String>) -> Vec<String> {
    use chrono::{Datelike, NaiveDate, Utc};
    let today = Utc::now().date_naive();
    let mut stale = Vec::new();
    for (ctx, date_str) in audit_records {
        let Ok(last) = NaiveDate::parse_from_str(date_str, "%Y-%m-%d") else {
            continue;
        };
        let months_elapsed = (today.year() as i64 * 12 + today.month() as i64)
            - (last.year() as i64 * 12 + last.month() as i64);
        if months_elapsed >= AUDIT_STALENESS_MONTHS as i64 {
            stale.push(ctx.clone());
        }
    }
    stale
}

/// Returns context names flagged by `graph-specs report --verb-coverage`.
///
/// Contributes an empty set silently when the subcommand is absent on the host
/// or when the output does not contain per-context attribution lines (the
/// graceful degradation of `RFC-drift-audit-cadence §4.1`).
fn xray_signal() -> Vec<String> {
    let output = match std::process::Command::new("graph-specs")
        .args(["report", "--verb-coverage"])
        .output()
    {
        Ok(o) => o,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(_) => return Vec::new(),
    };
    if !output.status.success() {
        return Vec::new();
    }
    parse_xray_contexts(&String::from_utf8_lossy(&output.stdout))
}

/// Parse per-context names from `graph-specs report --verb-coverage` stdout.
///
/// Expects lines of the form `context: <name> ...`. Returns empty when the
/// format does not match — graceful degradation for the current coarse output
/// format which does not yet provide per-context attribution.
pub fn parse_xray_contexts(output: &str) -> Vec<String> {
    let mut contexts = Vec::new();
    for line in output.lines() {
        if let Some(rest) = line.trim().strip_prefix("context:") {
            let ctx = rest
                .trim()
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_string();
            if !ctx.is_empty() {
                contexts.push(ctx);
            }
        }
    }
    contexts
}

/// Returns the named contexts unconditionally (on-demand passthrough).
fn on_demand_signal(contexts: &[String]) -> Vec<String> {
    contexts.to_vec()
}

/// Compose the three drift-audit trigger signals and return a prioritized list
/// of bounded contexts that should enter the audit-pass queue.
///
/// `audit_dir` is parameterized so callers (and tests) can point at a fixture
/// directory instead of the live `docs/audit` ledger.
///
/// Additive by construction: adding a fourth signal requires one entry in the
/// `signals` vec below plus a new `AuditSignal` variant and predicate —
/// zero edits to existing predicates or to this loop.
pub fn compose_audit_queue(
    audit_dir: &Path,
    on_demand_contexts: &[String],
) -> Vec<AuditQueueEntry> {
    let audit_records = scan_audit_dir(audit_dir);

    let signals: Vec<(AuditSignal, Vec<String>)> = vec![
        (AuditSignal::Xray, xray_signal()),
        (AuditSignal::Staleness, staleness_signal(&audit_records)),
        (AuditSignal::OnDemand, on_demand_signal(on_demand_contexts)),
    ];

    let mut by_context: BTreeMap<String, Vec<AuditSignal>> = BTreeMap::new();
    for (signal, contexts) in &signals {
        for ctx in contexts {
            by_context
                .entry(ctx.clone())
                .or_default()
                .push(signal.clone());
        }
    }

    let mut entries: Vec<AuditQueueEntry> = by_context
        .into_iter()
        .map(|(context, sigs)| {
            let last_audited = audit_records.get(&context).cloned();
            AuditQueueEntry {
                context,
                signals: sigs,
                last_audited,
            }
        })
        .collect();

    // Prioritize by signal count (more = higher priority); context name breaks ties.
    entries.sort_by(|a, b| {
        b.signals
            .len()
            .cmp(&a.signals.len())
            .then_with(|| a.context.cmp(&b.context))
    });
    entries
}
