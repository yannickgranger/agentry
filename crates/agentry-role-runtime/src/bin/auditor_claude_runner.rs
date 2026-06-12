//! auditor-claude-runner — full role lifecycle for auditor-claude-agentry.
//!
//! EPIC #161 Wave 2 ports `AUDITOR_CLAUDE_AGENTRY_SCRIPT` (~180 LoC bash
//! heredoc) to a Rust runner binary, mirroring the Wave 1 pattern
//! (coder-claude-runner, reviewer-claude-runner, ac-verifier-runner,
//! null-agent). The role's entrypoint_script becomes a one-line shell
//! wrapper that execs `/usr/local/bin/auditor-claude-runner`.
//!
//! ## Phases (verbatim port of bash semantics)
//!
//! 1. Read startup bundle on stdin, extract `brief.id`.
//! 2. `cd /workspace`. Failure → emit `cd /workspace failed` + done failed.
//! 3. Emit `auditor starting`.
//! 4. Cargo report stages (each tail-truncated to 8 KiB, soft-fail):
//!    - `cargo clippy --workspace --all-targets -- -D warnings` → `clippy_report`
//!    - `RUSTFLAGS=-Dwarnings cargo build --workspace` → `build_report`
//!    - `cargo test --workspace` → `test_report`
//!    - `cargo +nightly udeps --workspace --output json` → `udeps_report`
//!      (4 KiB tail; default to `{}` on failure / not-installed)
//! 5. ra-query unwraps stage — walk `crates/**/*.rs` (excluding tests),
//!    invoke `ra-query unwraps <file> --severity critical --format json`,
//!    aggregate per-file critical counts and the raw result. Emit
//!    `unwraps_report` with the aggregated tail. Skip cleanly with
//!    `ra_query_unavailable` when binary missing.
//! 6. ra-query complexity stage — same walk, `ra-query complexity <file>
//!    --threshold 15 --format json`. Emit `complexity_report` /
//!    `ra_query_unavailable_complexity`.
//! 7. ra-query pub-surface + callers stage — walk crates' Cargo.toml at
//!    `crates/*/Cargo.toml`, run `ra-query pub-surface <crate_dir>` then
//!    `ra-query callers <file>:<line>` per item; per-file dead-pub items
//!    (zero callers, lib.rs excluded). Emit `pub_surface_report` /
//!    `ra_query_unavailable_pub_surface`.
//! 8. Self-heal child-brief dispatch — for each top-3 unwrap file, top-3
//!    dead-pub file, and every udep pair, write a child brief JSON to
//!    `/workspace/audit-children/`. Track host-mapped paths in `refs[]`.
//! 9. If `refs[]` non-empty, emit a `_chain_trigger` message with
//!    `next_brief_refs:[...]` so the daemon's terminal handler dispatches
//!    the children when the auditor ships.
//! 10. emit_done shipped.
//!
//! Every stage tolerates its underlying tool being absent — the bash used
//! `command -v` guards and `|| echo` fallbacks; the Rust port mirrors with
//! `Command::spawn` NotFound branches and `_unavailable` events.
//!
//! `DoneGuard` covers any unwound path (panic, abrupt return) so the
//! daemon always sees a terminal `done` event (EPIC #161 B0 invariant).

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use agentry_role_runtime::bundle::{pointer_str, pointer_str_or, read_bundle_value};
use agentry_role_runtime::git_diff::parse_diff_added_lines;
use agentry_role_runtime::parse_util::tail_bytes;
use agentry_role_runtime::planner::{BUGFIX_CHILD_TOPOLOGY, DEFAULT_CHILD_TOPOLOGY};
use agentry_role_runtime::precommit_gate::parse_unwraps_findings;
use agentry_role_runtime::trace::{
    emit_done, emit_event, emit_finding, emit_message, orphan_pub_finding, ra_query_skipped_event,
    DoneGuard,
};
use chrono::Utc;
use coder_precommit::ra_query::{RaQueryClient, RaQueryOutcome, RaQuerySubcommand};
use orchestrator_types::{DoneReason, EventVerdict};
use serde_json::{json, Value};

const WORKSPACE_DIR: &str = "/workspace";
const HOST_WORKSPACE_PREFIX: &str = "/var/mnt/workspaces/agentry-work/briefs";
const CARGO_TAIL: usize = 8192;
const UDEPS_TAIL: usize = 4096;
const FINDINGS_TAIL: usize = 8192;
const TOP_N_FILES: usize = 3;

fn main() {
    if agentry_role_runtime::build_provenance::handle_version_flag() {
        std::process::exit(0);
    }
    let _guard = DoneGuard::new();

    let bundle = match parse_bundle_or_fail() {
        Some(b) => b,
        None => return,
    };
    let brief_id = pointer_str(&bundle, "/brief/id").to_string();
    if !chdir_workspace_or_fail() {
        return;
    }
    emit_event(json!({"msg": "auditor starting"}));

    let udeps_value = run_cargo_report_stages();
    let unwrap_findings = run_unwraps_aggregate_stage();
    run_complexity_aggregate_stage();
    let pub_findings = run_pub_surface_aggregate_stage();
    run_unwraps_per_site_findings_stage();
    run_orphan_pub_findings_stage(&bundle);
    dispatch_self_heal_children(&brief_id, &unwrap_findings, &pub_findings, &udeps_value);

    emit_done(EventVerdict::Shipped, None);
}

// ---------------------------------------------------------------------------
// Phase helpers
// ---------------------------------------------------------------------------

/// Read and parse the startup bundle from stdin. On failure, emit a
/// `bundle_parse_failed` done event and return None so `main` can exit
/// cleanly. Mirrors the bash `set -e` short-circuit on a malformed
/// bundle.
fn parse_bundle_or_fail() -> Option<Value> {
    match read_bundle_value() {
        Ok(v) => Some(v),
        Err(e) => {
            emit_event(json!({
                "error": "failed to parse startup bundle",
                "detail": e.to_string(),
            }));
            emit_done(
                EventVerdict::Failed,
                Some(DoneReason {
                    cause: "bundle_parse_failed".into(),
                    exit_code: None,
                    disagreements: Vec::new(),
                }),
            );
            None
        }
    }
}

/// `cd /workspace`. On failure, emit + done failed and return false so
/// `main` returns. Mirrors the bash `cd /workspace || { ...; }`.
fn chdir_workspace_or_fail() -> bool {
    if std::env::set_current_dir(WORKSPACE_DIR).is_err() {
        emit_event(json!({"error": "cd /workspace failed"}));
        emit_done(EventVerdict::Failed, None);
        return false;
    }
    true
}

/// Run clippy/build/test/udeps and emit their tail-truncated reports.
/// Returns the parsed udeps JSON Value (or `{}` on udeps failure) for
/// later self-heal use.
fn run_cargo_report_stages() -> Value {
    let clippy_out = run_capturing(
        "cargo",
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
        &[],
    );
    emit_event(json!({"msg": "clippy_report", "out": tail_bytes(&clippy_out, CARGO_TAIL)}));

    let build_out = run_capturing(
        "cargo",
        &["build", "--workspace"],
        &[("RUSTFLAGS", "-Dwarnings")],
    );
    emit_event(json!({"msg": "build_report", "out": tail_bytes(&build_out, CARGO_TAIL)}));

    let test_out = run_capturing("cargo", &["test", "--workspace"], &[]);
    emit_event(json!({"msg": "test_report", "out": tail_bytes(&test_out, CARGO_TAIL)}));

    let udeps_json_text = run_udeps_json();
    emit_event(
        json!({"msg": "udeps_report", "out": tail_bytes(udeps_json_text.as_bytes(), UDEPS_TAIL)}),
    );
    serde_json::from_str(&udeps_json_text).unwrap_or_else(|_| json!({}))
}

/// Walk `crates/**/*.rs` invoking `ra-query unwraps ... --severity
/// critical`, aggregate per-file critical counts and raw results, emit
/// `unwraps_report` (or `ra_query_unavailable`). Returns the per-file
/// findings list for self-heal ranking.
fn run_unwraps_aggregate_stage() -> Vec<Value> {
    let mut unwrap_findings: Vec<Value> = Vec::new();
    if !RaQueryClient::is_available() {
        emit_event(json!({
            "msg": "ra_query_unavailable",
            "detail": "skipping unwraps stage",
        }));
        return unwrap_findings;
    }
    let mut total_critical: u64 = 0;
    for file in walk_crate_rs_files() {
        let file_s = file.to_string_lossy().into_owned();
        let res = match RaQueryClient::capture(
            RaQuerySubcommand::Unwraps,
            &[&file_s, "--severity", "critical", "--format", "json"],
        ) {
            RaQueryOutcome::Ok(v) => v,
            _ => json!({"functions": []}),
        };
        let critical_count = sum_unwraps_count(&res);
        if critical_count > 0 {
            unwrap_findings.push(json!({
                "file": file.to_string_lossy(),
                "critical_count": critical_count,
                "result": res,
            }));
            total_critical += critical_count;
        }
    }
    let findings_json_tail = tail_bytes(
        serde_json::to_string(&unwrap_findings)
            .unwrap_or_else(|_| "[]".into())
            .as_bytes(),
        FINDINGS_TAIL,
    );
    emit_event(json!({
        "msg": "unwraps_report",
        "critical_total": total_critical,
        "findings_json_tail": findings_json_tail,
    }));
    unwrap_findings
}

/// Walk `crates/**/*.rs` invoking `ra-query complexity ... --threshold
/// 15`, aggregate per-file complex counts, emit `complexity_report`
/// (or `ra_query_unavailable_complexity`). No return value — the
/// complexity report is purely informational, not consumed downstream.
fn run_complexity_aggregate_stage() {
    if !RaQueryClient::is_available() {
        emit_event(json!({
            "msg": "ra_query_unavailable_complexity",
            "detail": "skipping complexity stage",
        }));
        return;
    }
    let mut cfindings: Vec<Value> = Vec::new();
    let mut total_complex: u64 = 0;
    for file in walk_crate_rs_files() {
        let file_s = file.to_string_lossy().into_owned();
        let res = match RaQueryClient::capture(
            RaQuerySubcommand::Complexity,
            &[&file_s, "--threshold", "15", "--format", "json"],
        ) {
            RaQueryOutcome::Ok(v) => v,
            _ => json!({"functions": []}),
        };
        let complex_count = res
            .get("functions")
            .and_then(Value::as_array)
            .map(|a| a.len() as u64)
            .unwrap_or(0);
        if complex_count > 0 {
            cfindings.push(json!({
                "file": file.to_string_lossy(),
                "complex_count": complex_count,
                "result": res,
            }));
            total_complex += complex_count;
        }
    }
    let findings_json_tail = tail_bytes(
        serde_json::to_string(&cfindings)
            .unwrap_or_else(|_| "[]".into())
            .as_bytes(),
        FINDINGS_TAIL,
    );
    emit_event(json!({
        "msg": "complexity_report",
        "complex_total": total_complex,
        "findings_json_tail": findings_json_tail,
    }));
}

/// Walk each crate's `Cargo.toml`, ask `ra-query pub-surface` for the
/// crate's pub items, query `ra-query callers` per item, group items
/// with zero callers per file (excluding `lib.rs`). Emit
/// `pub_surface_report` (or `ra_query_unavailable_pub_surface`).
/// Returns per-file dead-pub findings for self-heal ranking.
fn run_pub_surface_aggregate_stage() -> Vec<Value> {
    let mut pub_findings: Vec<Value> = Vec::new();
    if !RaQueryClient::is_available() {
        emit_event(json!({
            "msg": "ra_query_unavailable_pub_surface",
            "detail": "skipping pub-surface stage",
        }));
        return pub_findings;
    }
    let mut total_dead_pub: u64 = 0;
    for ctoml in walk_crate_cargo_tomls() {
        let cdir = match ctoml.parent() {
            Some(p) => p.to_path_buf(),
            None => continue,
        };
        let cdir_s = cdir.to_string_lossy().into_owned();
        let pout = match RaQueryClient::capture(
            RaQuerySubcommand::PubSurface,
            &[&cdir_s, "--format", "json"],
        ) {
            RaQueryOutcome::Ok(v) => v,
            _ => json!([]),
        };
        let items = match pout.as_array() {
            Some(a) => a,
            None => continue,
        };
        let crate_dead = collect_dead_pub_items_for_crate(items);
        for (file, dead_items) in crate_dead {
            let dead_count = dead_items.len() as u64;
            pub_findings.push(json!({
                "file": file,
                "dead_count": dead_count,
                "items": dead_items,
            }));
            total_dead_pub += dead_count;
        }
    }
    let findings_json_tail = tail_bytes(
        serde_json::to_string(&pub_findings)
            .unwrap_or_else(|_| "[]".into())
            .as_bytes(),
        FINDINGS_TAIL,
    );
    emit_event(json!({
        "msg": "pub_surface_report",
        "dead_pub_total": total_dead_pub,
        "findings_json_tail": findings_json_tail,
    }));
    pub_findings
}

/// For a single crate's pub-surface item list, group items with zero
/// callers per source file (excluding `lib.rs`). Resolves all items
/// through ONE batched `ra-query callers` invocation per crate
/// (canonical batch resolve — `specs/concepts/ra_query.md ## RaQueryClient`).
/// Failure default: a failed batch treats all items in it as having zero
/// callers (degrade-toward-reporting — missing data surfaces as dead candidate).
/// Items with unresolvable column (col == 0) are also treated as zero callers.
fn collect_dead_pub_items_for_crate(
    items: &[Value],
) -> std::collections::BTreeMap<String, Vec<Value>> {
    let mut crate_dead: std::collections::BTreeMap<String, Vec<Value>> =
        std::collections::BTreeMap::new();

    // (ifile, iline, iname) for items passing the lib.rs filter with resolved col.
    let mut resolvable: Vec<(String, u64, String)> = Vec::new();
    let mut positions: Vec<String> = Vec::new();

    for item in items {
        let ifile = item
            .get("file")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if ifile.is_empty() || ifile.ends_with("/lib.rs") {
            continue;
        }
        let iline = item.get("line").and_then(Value::as_u64).unwrap_or(0);
        let iname = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let col = resolve_col_for_name(&ifile, iline, &iname);
        if col == 0 {
            // col==0 unresolvable: degrade-toward-reporting treats as zero callers.
            crate_dead
                .entry(ifile)
                .or_default()
                .push(json!({"name": iname, "line": iline}));
        } else {
            positions.push(format!("{ifile}:{iline}:{col}"));
            resolvable.push((ifile, iline, iname));
        }
    }

    if resolvable.is_empty() {
        return crate_dead;
    }

    let counts = match RaQueryClient::callers_batch_counts(&positions, WORKSPACE_DIR) {
        RaQueryOutcome::Ok(counts) => counts,
        _ => {
            // batch failed: degrade-toward-reporting — all items treated as zero callers.
            for (ifile, iline, iname) in resolvable {
                crate_dead
                    .entry(ifile)
                    .or_default()
                    .push(json!({"name": iname, "line": iline}));
            }
            return crate_dead;
        }
    };

    for ((ifile, iline, iname), count) in resolvable.iter().zip(counts.iter()) {
        if count.unwrap_or(0) == 0 {
            crate_dead
                .entry(ifile.clone())
                .or_default()
                .push(json!({"name": iname, "line": iline}));
        }
    }
    crate_dead
}

/// Per-site Warn ReviewFinding stage (brief #87 phase2). Distinct
/// from the aggregate `unwraps_report` above: that emits one event
/// with file-level critical counts so the self-heal dispatch can rank
/// top-3 files; this stage emits one Warn finding per unwrap site so
/// downstream dashboards / coder rework prompts can address sites
/// individually. Severity is always Warn — the brief calls out NEVER
/// emitting Blocker.
fn run_unwraps_per_site_findings_stage() {
    if !RaQueryClient::is_available() {
        emit_event(ra_query_skipped_event(
            "unwraps_findings",
            "ra-query binary missing",
        ));
        return;
    }
    let mut findings_emitted: u64 = 0;
    for file in walk_crate_rs_files() {
        let file_str = file.to_string_lossy().to_string();
        let res = match RaQueryClient::capture(
            RaQuerySubcommand::Unwraps,
            &[&file_str, "--format", "json"],
        ) {
            RaQueryOutcome::Ok(v) => v,
            _ => continue,
        };
        for f in parse_unwraps_findings(&file_str, &res) {
            emit_finding(&f);
            findings_emitted += 1;
        }
    }
    emit_event(json!({
        "msg": "ra_query_unwraps_findings_complete",
        "findings_emitted": findings_emitted,
    }));
}

/// Orphan-pub Warn finding stage. For each pub item INTRODUCED in
/// this brief (line number falls inside the unified-zero diff vs
/// base_branch) and reachable by zero workspace callers, emit a Warn
/// `orphan_pub` finding. Best-effort: a missing ra-query, git
/// failure, or unparseable pub-surface output shorts out with a
/// `_skipped` event and the auditor proceeds.
fn run_orphan_pub_findings_stage(bundle: &Value) {
    if !RaQueryClient::is_available() {
        emit_event(ra_query_skipped_event(
            "orphan_pub",
            "ra-query binary missing",
        ));
        return;
    }
    let base_branch = pointer_str_or(bundle, "/brief/payload/base_branch", "develop");
    let diff_text = match git_diff_unified_zero(&base_branch) {
        Ok(d) => d,
        Err(e) => {
            emit_event(ra_query_skipped_event(
                "orphan_pub",
                &format!("git diff failed: {e}"),
            ));
            return;
        }
    };
    let added: std::collections::BTreeMap<String, std::collections::BTreeSet<u32>> =
        parse_diff_added_lines(&diff_text);
    if added.is_empty() {
        emit_event(json!({
            "msg": "ra_query_orphan_pub_complete",
            "findings_emitted": 0,
            "detail": "no added lines in diff",
        }));
        return;
    }
    let mut findings_emitted: u64 = 0;
    for ctoml in walk_crate_cargo_tomls() {
        let cdir = match ctoml.parent() {
            Some(p) => p.to_path_buf(),
            None => continue,
        };
        let cdir_s = cdir.to_string_lossy().into_owned();
        let pout = match RaQueryClient::capture(
            RaQuerySubcommand::PubSurface,
            &[&cdir_s, "--format", "json"],
        ) {
            RaQueryOutcome::Ok(v) => v,
            _ => continue,
        };
        let items = match pout.as_array() {
            Some(a) => a,
            None => continue,
        };
        findings_emitted += emit_orphan_pub_findings_for_crate(items, &added);
    }
    emit_event(json!({
        "msg": "ra_query_orphan_pub_complete",
        "findings_emitted": findings_emitted,
    }));
}

/// Inner loop of the orphan-pub stage: for one crate's pub-surface
/// items, emit a Warn finding for each item whose line was added in
/// this brief AND has zero workspace callers. Resolves all qualifying
/// items through ONE batched `ra-query callers` invocation per crate
/// (canonical batch resolve — `specs/concepts/ra_query.md ## RaQueryClient`).
/// Failure default: a failed batch skips all items in it, emitting no
/// findings (degrade-toward-silence). Returns the number of findings emitted.
fn emit_orphan_pub_findings_for_crate(
    items: &[Value],
    added: &std::collections::BTreeMap<String, std::collections::BTreeSet<u32>>,
) -> u64 {
    // (ifile_rel, iline, iname, ikind) for items passing the diff filter.
    let mut resolvable: Vec<(String, u32, String, String)> = Vec::new();
    let mut positions: Vec<String> = Vec::new();

    for item in items {
        // pub-surface emits absolute paths; borrow as &str for both the
        // position build (absolute) and the relative path derivation.
        let ifile = match item.get("file").and_then(Value::as_str) {
            Some(s) if !s.is_empty() => s,
            _ => continue,
        };
        // diff map is workspace-relative; normalise the absolute path.
        let ifile_rel = ifile
            .strip_prefix(&format!("{WORKSPACE_DIR}/"))
            .unwrap_or(ifile)
            .to_string();
        let iline = match item.get("line").and_then(Value::as_u64) {
            Some(l) => l as u32,
            None => continue,
        };
        let added_lines = match added.get(&ifile_rel) {
            Some(s) => s,
            None => continue,
        };
        if !added_lines.contains(&iline) {
            continue;
        }
        let iname = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("?")
            .to_string();
        let ikind = item
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("item")
            .to_string();
        let col = resolve_col_for_name(ifile, iline as u64, &iname);
        if col == 0 {
            // col==0 unresolvable: degrade-toward-silence, skip.
            continue;
        }
        positions.push(format!("{ifile}:{iline}:{col}"));
        resolvable.push((ifile_rel, iline, iname, ikind));
    }

    if resolvable.is_empty() {
        return 0;
    }

    let counts = match RaQueryClient::callers_batch_counts(&positions, WORKSPACE_DIR) {
        RaQueryOutcome::Ok(counts) => counts,
        // batch failed: degrade-toward-silence — skip all items in batch.
        _ => return 0,
    };

    let mut findings_emitted: u64 = 0;
    for ((ifile_rel, iline, iname, ikind), count) in resolvable.iter().zip(counts.iter()) {
        if count == &Some(0) {
            emit_finding(&orphan_pub_finding(ifile_rel, *iline, iname, ikind));
            findings_emitted += 1;
        }
    }
    findings_emitted
}

/// Self-heal child-brief dispatch. Builds one child brief per top-3
/// unwrap file, one per top-3 dead-pub file, and one per udep pair,
/// writes them under `/workspace/audit-children/`, and emits a
/// `_chain_trigger` message with the host-mapped refs if any
/// children were written.
fn dispatch_self_heal_children(
    brief_id: &str,
    unwrap_findings: &[Value],
    pub_findings: &[Value],
    udeps_value: &Value,
) {
    let _ = std::fs::create_dir_all(format!("{WORKSPACE_DIR}/audit-children"));
    let host_workspace = format!("{HOST_WORKSPACE_PREFIX}/{brief_id}");
    let mut refs: Vec<String> = Vec::new();

    dispatch_top_unwrap_children(brief_id, unwrap_findings, &host_workspace, &mut refs);
    dispatch_top_dead_pub_children(brief_id, pub_findings, &host_workspace, &mut refs);
    dispatch_udep_children(brief_id, udeps_value, &host_workspace, &mut refs);

    if !refs.is_empty() {
        emit_message("_chain_trigger", json!({"next_brief_refs": refs}));
    }
}

/// Rank unwrap findings by critical_count desc, take top-N, write one
/// child brief per file, push the host-mapped path into `refs`.
fn dispatch_top_unwrap_children(
    brief_id: &str,
    unwrap_findings: &[Value],
    host_workspace: &str,
    refs: &mut Vec<String>,
) {
    let mut top_unwraps: Vec<&Value> = unwrap_findings.iter().collect();
    top_unwraps.sort_by_key(|v| {
        std::cmp::Reverse(v.get("critical_count").and_then(Value::as_u64).unwrap_or(0))
    });
    for (j, finding) in top_unwraps.into_iter().take(TOP_N_FILES).enumerate() {
        let ufile = finding.get("file").and_then(Value::as_str).unwrap_or("");
        let base = basename(ufile);
        let sites = build_unwrap_sites_block(finding);
        let child = build_unwrap_child_brief(brief_id, j, ufile, &base, &sites);
        if let Some(p) = write_child(j, "unwrap", &child) {
            refs.push(format!("{host_workspace}/audit-children/{p}"));
        }
    }
}

/// Rank dead-pub findings by dead_count desc, take top-N, write one
/// child brief per file, push the host-mapped path into `refs`.
fn dispatch_top_dead_pub_children(
    brief_id: &str,
    pub_findings: &[Value],
    host_workspace: &str,
    refs: &mut Vec<String>,
) {
    let mut top_dead: Vec<&Value> = pub_findings.iter().collect();
    top_dead.sort_by_key(|v| {
        std::cmp::Reverse(v.get("dead_count").and_then(Value::as_u64).unwrap_or(0))
    });
    for (j, finding) in top_dead.into_iter().take(TOP_N_FILES).enumerate() {
        let pfile = finding.get("file").and_then(Value::as_str).unwrap_or("");
        let base = basename(pfile);
        let sites = build_dead_pub_sites_block(finding);
        let child = build_dead_pub_child_brief(brief_id, j, pfile, &base, &sites);
        if let Some(p) = write_child(j, "dead-pub", &child) {
            refs.push(format!("{host_workspace}/audit-children/{p}"));
        }
    }
}

/// For each udep (crate, dep) pair, write one child brief directly
/// (no kind-prefixed filename — preserves the legacy
/// `child-<i>.json` naming for udep children).
fn dispatch_udep_children(
    brief_id: &str,
    udeps_value: &Value,
    host_workspace: &str,
    refs: &mut Vec<String>,
) {
    let udep_pairs = collect_udep_pairs(udeps_value);
    for (i, (crate_name, dep)) in udep_pairs.iter().enumerate() {
        let child = build_udep_child_brief(brief_id, i, crate_name, dep);
        let filename = format!("child-{i}.json");
        let full = format!("{WORKSPACE_DIR}/audit-children/{filename}");
        if std::fs::write(&full, child.to_string()).is_ok() {
            refs.push(format!("{host_workspace}/audit-children/{filename}"));
        }
    }
}

// ---------------------------------------------------------------------------
// Process helpers
// ---------------------------------------------------------------------------

/// Run a command, capturing combined stdout+stderr. Mirrors bash
/// `cmd 2>&1 | tail -c N || true` — a missing binary or non-zero exit
/// leaves an empty buffer (or the spawn-error string), never panics.
fn run_capturing(program: &str, args: &[&str], envs: &[(&str, &str)]) -> Vec<u8> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(WORKSPACE_DIR)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let out = match cmd.output() {
        Ok(o) => o,
        Err(e) => return format!("spawn {program}: {e}").into_bytes(),
    };
    let mut combined = out.stdout;
    combined.extend_from_slice(&out.stderr);
    combined
}

/// `cargo +nightly udeps --workspace --output json` with bash semantics:
/// missing toolchain or non-zero exit → empty `{}` object string.
/// stderr is intentionally discarded (bash redirects it to /dev/null).
fn run_udeps_json() -> String {
    let out = match Command::new("cargo")
        .args(["+nightly", "udeps", "--workspace", "--output", "json"])
        .current_dir(WORKSPACE_DIR)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
    {
        Ok(o) => o,
        Err(_) => return "{}".to_string(),
    };
    let s = String::from_utf8_lossy(&out.stdout).into_owned();
    if s.trim().is_empty() {
        "{}".to_string()
    } else {
        s
    }
}

/// `git diff --unified=0 <base_branch>...HEAD` capturing stdout. Used by
/// the orphan-pub stage to identify pub items added in this brief. The
/// 3-dot range is symmetric (HEAD vs merge-base with base) — the same
/// shape `reviewer_claude_runner` uses for its review prompt.
fn git_diff_unified_zero(base_branch: &str) -> Result<String, String> {
    let range = format!("origin/{base_branch}...HEAD");
    let out = Command::new("git")
        .args(["diff", "--unified=0", &range])
        .current_dir(WORKSPACE_DIR)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("spawn git diff: {e}"))?;
    if !out.status.success() {
        let mut combined = Vec::with_capacity(out.stdout.len() + out.stderr.len());
        combined.extend_from_slice(&out.stdout);
        combined.extend_from_slice(&out.stderr);
        let tail = String::from_utf8_lossy(&combined).into_owned();
        let trimmed: String = tail.lines().rev().take(5).collect::<Vec<_>>().join(" | ");
        return Err(trimmed);
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

// ---------------------------------------------------------------------------
// Filesystem walks
// ---------------------------------------------------------------------------

/// Walk `crates/` for `*.rs` files, excluding `tests/`, `tests.rs`, and
/// `target/`. Mirrors bash `find crates -name '*.rs' -not -path '*/tests/*'
/// -not -name 'tests.rs' -not -path '*/target/*'`.
fn walk_crate_rs_files() -> Vec<PathBuf> {
    let mut out = Vec::new();
    walk_dir(Path::new("crates"), &mut out, &mut |path| {
        if path.extension().and_then(OsStr::to_str) != Some("rs") {
            return false;
        }
        if path.file_name().and_then(OsStr::to_str) == Some("tests.rs") {
            return false;
        }
        let s = path.to_string_lossy();
        if s.contains("/tests/") || s.contains("/target/") {
            return false;
        }
        true
    });
    out
}

/// Walk `crates/*/Cargo.toml` (mindepth 2, maxdepth 2) excluding paths
/// under `target/`. Mirrors bash `find crates -mindepth 2 -maxdepth 2
/// -name 'Cargo.toml' -not -path '*/target/*'`.
fn walk_crate_cargo_tomls() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let crates_dir = Path::new("crates");
    let entries = match std::fs::read_dir(crates_dir) {
        Ok(e) => e,
        Err(_) => return out,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        if path.to_string_lossy().contains("/target/") {
            continue;
        }
        let cargo = path.join("Cargo.toml");
        if cargo.is_file() {
            out.push(cargo);
        }
    }
    out
}

fn walk_dir(dir: &Path, out: &mut Vec<PathBuf>, accept: &mut dyn FnMut(&Path) -> bool) {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let ft = match entry.file_type() {
            Ok(t) => t,
            Err(_) => continue,
        };
        if ft.is_dir() {
            // Prune target/ early to avoid descending into compiled artifacts.
            if path.file_name().and_then(OsStr::to_str) == Some("target") {
                continue;
            }
            walk_dir(&path, out, accept);
        } else if ft.is_file() && accept(&path) {
            out.push(path);
        }
    }
}

/// Resolve the 1-based column offset of `name` on line `line` of `file`.
/// Mirrors the column-resolve pattern in `dead_pub_check` and
/// `coder_claude_runner` (`find` offset + 1; 0 when not found or unreadable).
fn resolve_col_for_name(file: &str, line: u64, name: &str) -> usize {
    let content = std::fs::read_to_string(file).unwrap_or_default();
    content
        .lines()
        .nth(line.saturating_sub(1) as usize)
        .and_then(|l| l.find(name).map(|off| off + 1))
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// JSON aggregation helpers
// ---------------------------------------------------------------------------

/// Sum `[.functions[]?.unwraps[]?] | length` from an `ra-query unwraps`
/// JSON response. The bash uses jq for the same expression.
fn sum_unwraps_count(v: &Value) -> u64 {
    let functions = match v.get("functions").and_then(Value::as_array) {
        Some(a) => a,
        None => return 0,
    };
    let mut total = 0;
    for fn_v in functions {
        if let Some(unwraps) = fn_v.get("unwraps").and_then(Value::as_array) {
            total += unwraps.len() as u64;
        }
    }
    total
}

fn basename(s: &str) -> String {
    Path::new(s)
        .file_name()
        .and_then(OsStr::to_str)
        .unwrap_or(s)
        .to_string()
}

fn build_unwrap_sites_block(finding: &Value) -> String {
    let functions = finding
        .pointer("/result/functions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut lines = Vec::new();
    for fn_v in functions {
        let fn_name = fn_v
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("?")
            .to_string();
        let unwraps = fn_v
            .get("unwraps")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for u in unwraps {
            let file = u.get("file").and_then(Value::as_str).unwrap_or("?");
            let line = u.get("line").and_then(Value::as_u64).unwrap_or(0);
            let reason = u
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("no reason");
            lines.push(format!(
                "  - {fn_name} at {file}:{line} — critical — {reason}"
            ));
        }
    }
    lines.join("\n")
}

fn build_dead_pub_sites_block(finding: &Value) -> String {
    let pfile = finding.get("file").and_then(Value::as_str).unwrap_or("?");
    let items = finding
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut lines = Vec::new();
    for item in items {
        let line = item.get("line").and_then(Value::as_u64).unwrap_or(0);
        let name = item.get("name").and_then(Value::as_str).unwrap_or("?");
        lines.push(format!("  - {pfile}:{line} — {name}"));
    }
    lines.join("\n")
}

fn build_unwrap_child_brief(
    brief_id: &str,
    j: usize,
    ufile: &str,
    base: &str,
    sites: &str,
) -> Value {
    json!({
        "id": format!("brf_self_heal_{brief_id}_unwrap_{j}"),
        "project": Value::Null,
        "topology": {"name": DEFAULT_CHILD_TOPOLOGY, "version": 1},
        "payload": {
            "issue_number": 0,
            "issue_title": format!("fix(unwraps): replace critical unwraps in {base}"),
            "issue_body": format!(
                "Replace critical unwraps in {ufile}.\n\nSites:\n{sites}\n\nFor each site choose the right replacement: ? if the function returns Result/Option, expect(\"<context>\") if the invariant truly holds and you can articulate why, unwrap_or / unwrap_or_else / ok_or if a fallback is appropriate. Do NOT silently swallow errors. Do NOT add bare expect(\"\") or expect(\"this should not fail\") — provide real context."
            ),
            "acceptance": "cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && scripts/arch-check.sh",
            "target_repo": "yg/agentry",
            "base_branch": "develop",
            "pr_title": format!("fix(unwraps): replace critical unwraps in {base}"),
            "pr_body": format!(
                "Auto-dispatched by auditor (ra-query unwraps --severity critical, file ranked top-{j} by critical count)."
            ),
        },
        "budget": {"max_wall_seconds": 1500},
        "escalation": "autonomous",
        "parent_brief": brief_id,
        "submitted_by": "auditor-self-heal",
        "submitted_at": Utc::now().to_rfc3339(),
    })
}

fn build_dead_pub_child_brief(
    brief_id: &str,
    j: usize,
    pfile: &str,
    base: &str,
    sites: &str,
) -> Value {
    json!({
        "id": format!("brf_self_heal_{brief_id}_dead_pub_{j}"),
        "project": Value::Null,
        "topology": {"name": DEFAULT_CHILD_TOPOLOGY, "version": 1},
        "payload": {
            "issue_number": 0,
            "issue_title": format!("fix(dead-pub): remove or expose dead pub items in {base}"),
            "issue_body": format!(
                "Dead pub items in {pfile} (zero workspace callers per ra-query callers).\n\nSites:\n{sites}\n\nFor each site: DELETE the pub keyword OR add a `pub use` re-export in lib.rs to expose it as documented API surface. Do NOT silently leave items pub-but-unused — pick one path and apply it."
            ),
            "acceptance": "cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && scripts/arch-check.sh",
            "target_repo": "yg/agentry",
            "base_branch": "develop",
            "pr_title": format!("fix(dead-pub): remove or expose dead pub items in {base}"),
            "pr_body": format!(
                "Auto-dispatched by auditor (ra-query pub-surface + ra-query callers, file ranked top-{j} by dead-pub count)."
            ),
        },
        "budget": {"max_wall_seconds": 1500},
        "escalation": "autonomous",
        "parent_brief": brief_id,
        "submitted_by": "auditor-self-heal",
        "submitted_at": Utc::now().to_rfc3339(),
    })
}

fn build_udep_child_brief(brief_id: &str, i: usize, crate_name: &str, dep: &str) -> Value {
    json!({
        "id": format!("brf_self_heal_{brief_id}_udep_{i}"),
        "project": Value::Null,
        "topology": {"name": BUGFIX_CHILD_TOPOLOGY, "version": 1},
        "payload": {
            "issue_number": 0,
            "issue_title": format!("fix(deps): remove unused {dep} from {crate_name}"),
            "issue_body": format!(
                "DELETE `{dep}.workspace = true` from crates/{crate_name}/Cargo.toml. cargo-udeps reports unused."
            ),
            "acceptance": "cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && RUSTFLAGS=\"-Dwarnings\" cargo build --workspace && cargo test --workspace",
            "target_repo": "yg/agentry",
            "base_branch": "develop",
            "pr_title": format!("fix(deps): remove unused {dep} from {crate_name}"),
            "pr_body": "Auto-dispatched by auditor.",
        },
        "budget": {"max_wall_seconds": 900},
        "escalation": "autonomous",
        "parent_brief": brief_id,
        "submitted_by": "auditor-self-heal",
        "submitted_at": Utc::now().to_rfc3339(),
    })
}

fn write_child(j: usize, kind: &str, child: &Value) -> Option<String> {
    let filename = format!("child-{kind}-{j}.json");
    let full = format!("{WORKSPACE_DIR}/audit-children/{filename}");
    match std::fs::write(&full, child.to_string()) {
        Ok(_) => Some(filename),
        Err(e) => {
            emit_event(json!({
                "warn": "failed to write child brief",
                "kind": kind,
                "index": j,
                "detail": e.to_string(),
            }));
            None
        }
    }
}

/// Mirror the bash jq pipeline:
/// `[.unused_deps // {} | to_entries[] | .key as $k |
///  ((.value.normal // []) + (.value.development // []) + (.value.build // []))[]
///   as $d | {crate:($k|split(" ")[0]), dep:$d}]`
fn collect_udep_pairs(udeps: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let unused = match udeps.get("unused_deps").and_then(Value::as_object) {
        Some(o) => o,
        None => return out,
    };
    for (key, value) in unused {
        // `$k|split(" ")[0]` — first whitespace-separated token.
        let crate_name = key.split_whitespace().next().unwrap_or(key);
        collect_entry_pairs(crate_name, value, &mut out);
    }
    out
}

// Per-entry kind iteration: mirrors `((.value.normal // []) + (.value.development // []) +
// (.value.build // []))[] as $d | {crate, dep:$d}` for a single `to_entries[]` item.
fn collect_entry_pairs(crate_name: &str, value: &Value, out: &mut Vec<(String, String)>) {
    for kind in &["normal", "development", "build"] {
        if let Some(arr) = value.get(*kind).and_then(Value::as_array) {
            for dep in arr {
                if let Some(s) = dep.as_str() {
                    out.push((crate_name.to_string(), s.to_string()));
                }
            }
        }
    }
}
