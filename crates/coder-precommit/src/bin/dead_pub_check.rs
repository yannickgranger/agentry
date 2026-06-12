//! Pre-commit dead-pub gate. Reads `{diff, workspace_root}` JSON on stdin,
//! parses unified-diff text for newly-added `pub` items, resolves their
//! caller counts through ONE batched `ra-query callers` invocation per run
//! (#1943 — each per-item process cold-loaded the full workspace in embedded
//! rust-analyzer), and emits one JSONL finding per item with zero callers
//! plus a summary line. Behaviour-preserving port of the bash gate removed
//! in PR #133's follow-up; the binary form gives file:line accuracy from the
//! diff hunk headers and structural immunity to the empty-grep pipefail
//! failure class that bit PRs #129/#130/#135.

use std::io::{self, BufWriter, Read, Write};
use std::path::PathBuf;

use coder_precommit::precommit_gate::{parse_new_pub_items, NewPubItem};
use coder_precommit::ra_query::{RaQueryClient, RaQueryOutcome};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct Input {
    diff: String,
    #[serde(default)]
    workspace_root: String,
}

/// Resolve the 1-based column of `item.bare_name` on its line, or 0 when the
/// file/line/name cannot be resolved (position unresolvable — degrade open).
fn resolve_col(workspace: &std::path::Path, item: &NewPubItem) -> usize {
    let abs = workspace.join(&item.file);
    let content = std::fs::read_to_string(&abs).unwrap_or_default();
    let target = content
        .lines()
        .nth(item.line.saturating_sub(1) as usize)
        .unwrap_or("");
    target.find(&item.bare_name).map(|off| off + 1).unwrap_or(0)
}

/// Caller counts for all resolvable items via ONE batched invocation.
/// `Err(())` = binary missing (caller announces degrade-open and exits
/// clean). A `ProcessFailed` / `MalformedJson` batch absorbs to "has
/// callers" for EVERY item in it — absorption follows invocation
/// granularity (`specs/concepts/precommit_callers_gate.md
/// #### Dead-pub-check binary IPC contract`); a substrate failure must
/// never produce a zero-callers finding. A successful invocation whose
/// entry has no recognisable callers shape keeps the historical
/// missing-field-reads-as-zero semantic.
fn batch_callers(positions: &[String], workspace_s: &str, n: usize) -> Result<Vec<usize>, ()> {
    match RaQueryClient::callers_batch_counts(positions, workspace_s) {
        RaQueryOutcome::Ok(counts) => Ok(counts.iter().map(|c| c.unwrap_or(0)).collect()),
        RaQueryOutcome::BinaryMissing => Err(()),
        RaQueryOutcome::ProcessFailed { .. } | RaQueryOutcome::MalformedJson { .. } => {
            Ok(vec![1; n])
        }
    }
}

fn run<W: Write>(input: Input, mut out: W) -> io::Result<()> {
    let workspace: PathBuf = if input.workspace_root.is_empty() {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
    } else {
        PathBuf::from(&input.workspace_root)
    };
    let workspace_s = workspace.to_string_lossy().into_owned();
    let items = parse_new_pub_items(&input.diff);
    let total = items.len();

    // col==0 items are excluded from the batch and degrade open (treated as
    // has-callers), exactly as the per-item form skipped them.
    let mut resolvable: Vec<&NewPubItem> = Vec::new();
    let mut positions: Vec<String> = Vec::new();
    for item in &items {
        let col = resolve_col(workspace.as_path(), item);
        if col == 0 {
            continue;
        }
        let abs = workspace.join(&item.file);
        positions.push(format!("{}:{}:{}", abs.to_string_lossy(), item.line, col));
        resolvable.push(item);
    }

    let counts = match batch_callers(&positions, &workspace_s, resolvable.len()) {
        Ok(c) => c,
        Err(()) => {
            writeln!(
                out,
                "{}",
                serde_json::json!({
                    "severity": "info",
                    "category": "ra-query-unavailable",
                    "message": "ra-query binary not on PATH; skipping dead-pub gate"
                })
            )?;
            return Ok(());
        }
    };

    let mut zero_callers = 0usize;
    for (item, count) in resolvable.iter().zip(counts) {
        if count == 0 {
            zero_callers += 1;
            writeln!(
                out,
                "{}",
                serde_json::json!({
                    "severity": "warn",
                    "category": "dead-pub",
                    "file": item.file,
                    "line": item.line,
                    "message": format!(
                        "newly-added pub {} '{}' has zero callers in workspace",
                        item.kind, item.bare_name
                    ),
                })
            )?;
        }
    }
    writeln!(
        out,
        "{}",
        serde_json::json!({
            "severity": "info",
            "category": "dead-pub-summary",
            "message": format!(
                "checked {} newly-added pub items, {} with zero callers",
                total, zero_callers
            ),
        })
    )?;
    Ok(())
}

fn main() {
    let mut buf = String::new();
    if let Err(e) = io::stdin().read_to_string(&mut buf) {
        eprintln!("dead-pub-check: failed to read stdin: {e}");
        std::process::exit(1);
    }
    let input: Input = match serde_json::from_str(&buf) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("dead-pub-check: malformed stdin JSON: {e}");
            std::process::exit(1);
        }
    };
    let stdout = io::stdout();
    let writer = BufWriter::new(stdout.lock());
    if let Err(e) = run(input, writer) {
        eprintln!("dead-pub-check: write error: {e}");
        std::process::exit(1);
    }
}
