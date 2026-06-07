//! Pre-commit dead-pub gate. Reads `{diff, workspace_root}` JSON on stdin,
//! parses unified-diff text for newly-added `pub` items, queries `ra-query
//! callers <file:line:col>` for each, and emits one JSONL finding per item
//! with zero callers plus a summary line. Behaviour-preserving port of the
//! bash gate removed in PR #133's follow-up; the binary form gives file:line
//! accuracy from the diff hunk headers and structural immunity to the
//! empty-grep pipefail failure class that bit PRs #129/#130/#135.

use std::io::{self, BufWriter, Read, Write};
use std::path::PathBuf;

use agentry_role_runtime::precommit_gate::parse_new_pub_items;
use agentry_role_runtime::ra_query::{RaQueryClient, RaQueryOutcome, RaQuerySubcommand};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct Input {
    diff: String,
    #[serde(default)]
    workspace_root: String,
}

/// Query `ra-query callers <file:line:col>` for `item`. Returns the caller count
/// on success. On `BinaryMissing`, returns `Err(RaQueryStatus::NotFound)` so the
/// caller can emit the degrade-open info line. On `ProcessFailed` or
/// `MalformedJson`, returns `Ok(1)` (treat as has callers) — per spec, non-NotFound
/// errors are absorbed per-item and must NOT produce a zero-callers finding.
/// Returns `Ok(1)` also when the column cannot be resolved from the source file.
fn callers_for(
    workspace: &std::path::Path,
    workspace_s: &str,
    file: &str,
    line: u32,
    name: &str,
) -> Result<usize, RaQueryStatus> {
    let abs = workspace.join(file);
    let col = {
        let content = std::fs::read_to_string(&abs).unwrap_or_default();
        let target = content
            .lines()
            .nth(line.saturating_sub(1) as usize)
            .unwrap_or("");
        target.find(name).map(|off| off + 1).unwrap_or(0)
    };
    if col == 0 {
        return Ok(1); // position unresolvable — degrade open
    }
    let pos = format!("{}:{}:{}", abs.to_string_lossy(), line, col);
    match RaQueryClient::capture(
        RaQuerySubcommand::Callers,
        &[&pos, "-p", workspace_s, "--format", "json"],
    ) {
        RaQueryOutcome::Ok(v) => {
            let len = v
                .get("callers")
                .and_then(|c| c.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            Ok(len)
        }
        RaQueryOutcome::BinaryMissing => Err(RaQueryStatus::NotFound),
        // Non-NotFound errors: silently treat as "has callers" so a single
        // substrate hiccup does not produce a false zero-callers finding.
        RaQueryOutcome::ProcessFailed { .. } | RaQueryOutcome::MalformedJson { .. } => Ok(1),
    }
}

enum RaQueryStatus {
    NotFound,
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
    let mut zero_callers = 0usize;
    for item in &items {
        match callers_for(
            workspace.as_path(),
            &workspace_s,
            &item.file,
            item.line,
            &item.bare_name,
        ) {
            Err(RaQueryStatus::NotFound) => {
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
            Ok(0) => {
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
            Ok(_) => {}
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
