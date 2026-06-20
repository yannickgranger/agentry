//! agentry-role-runtime — typed primitives for role binaries.
//!
//! Replaces the `BASH_PRELUDE` heredoc layer with a Rust library every role
//! binary uses to:
//!
//! - Read its startup JSON bundle from stdin (`read_bundle`)
//! - Emit structured NDJSON events on stdout (`emit_event`, `emit_finding`,
//!   `emit_message`, `emit_done`)
//! - Guarantee a terminal `done` event is emitted on every exit path, even
//!   panics or `?`-bubbled errors (`DoneGuard` Drop impl)
//!
//! This is EPIC #161 B0. The `BASH_PRELUDE` EXIT trap from PR #166 (closed
//! superseded) tried to do the same job in bash — repeatedly bitten by
//! pipefail/jq edge cases. The Rust version uses Drop semantics and is
//! structurally immune.
//!
//! Wire format on stdout matches the existing BASH_PRELUDE emit_* shape so the
//! daemon's projector parses the events without changes:
//!
//! ```json
//! {"at":"2026-04-29T01:23:45+00:00","type":"event","payload":{...}}
//! {"at":"...","type":"done","verdict":"shipped"}
//! {"at":"...","type":"done","verdict":"failed","reason":{"cause":"unexpected_exit","exit_code":null}}
//! ```

pub mod archaeologist;
pub mod behavior_anchor;
pub mod build_provenance;
pub mod bundle;
mod callers_fence;
pub mod ci_watcher_runner;
pub mod claude;
pub mod coder_self_retry;
pub mod fence_proposer;
pub mod formatter;
pub mod git_diff;
pub mod intent_indexer;
pub mod lesson_council;
pub mod mission_frame_dispatch;
pub mod mission_gatherer;
pub mod ops_dispatcher;
pub mod parse_util;
pub mod planner;
pub mod post_mortem_clusterer;
pub mod pr_rebaser;
pub mod precommit_gate;
mod prepass;
pub mod prompt;
pub mod recon_verify;
pub mod recon_warmstart;
pub mod sandbox;
mod self_review;
pub mod shipper_runner;
pub mod specs_promotion_fence;
pub mod trace;

use crate::precommit_gate::run_ra_query;
use std::path::{Path, PathBuf};

// ---------- callers fence (Y.4) ----------

/// One pub item from `ra-query pub-surface`, augmented with the column where
/// `name` appears on `line` (the position-form anchor `ra-query callers`
/// requires). `col == 0` means column resolution failed — the caller emits
/// a visible `callers_unresolved` finding rather than silently skipping.
#[derive(Clone, Debug, PartialEq, Eq)]
struct PubItem {
    name: String,
    kind: String,
    file: String,
    line: usize,
    col: usize,
}

fn find_crate_root(file_abs: &Path) -> Option<PathBuf> {
    let mut current = file_abs.parent()?;
    loop {
        if current.join("Cargo.toml").is_file() {
            return Some(current.to_path_buf());
        }
        current = current.parent()?;
    }
}

fn column_for_name_at_line(file_abs: &Path, name: &str, line: usize) -> Option<usize> {
    let content = std::fs::read_to_string(file_abs).ok()?;
    let target = content.lines().nth(line.saturating_sub(1))?;
    let off = target.find(name)?;
    Some(off + 1)
}

fn pub_surface_at(dir: &Path, file: &str) -> Result<Vec<PubItem>, String> {
    let abs = dir.join(file);
    // A file absent from this side (e.g. new file in post that didn't exist
    // in pre) is a legitimate "no pub items here" — not a failure. Real
    // failures (missing crate root, ra-query crash) bubble up below.
    if !abs.is_file() {
        return Ok(Vec::new());
    }
    let crate_root = find_crate_root(&abs)
        .ok_or_else(|| format!("no Cargo.toml found walking up from {}", abs.display()))?;
    let crate_root_s = crate_root.to_string_lossy().into_owned();
    let json = run_ra_query(&["pub-surface", &crate_root_s])
        .map_err(|e| format!("ra-query pub-surface {}: {e}", crate_root_s))?;
    let arr = json
        .as_array()
        .ok_or_else(|| "ra-query pub-surface response was not a JSON array".to_string())?;
    let abs_canon_buf;
    let abs_canon: &Path = match abs.canonicalize() {
        Ok(p) => {
            abs_canon_buf = p;
            &abs_canon_buf
        }
        Err(_) => &abs,
    };
    Ok(arr
        .iter()
        .filter_map(|v| pub_item_from_ra_json(v, &abs, abs_canon, file))
        .collect())
}

/// Map one ra-query `pub-surface` JSON entry to a [`PubItem`], keeping only
/// entries whose `file` canonicalizes to `target` (the file under inspection).
/// Returns `None` for entries in another file or with a missing / ill-typed
/// field. Extracted from [`pub_surface_at`]'s `filter_map` closure so the
/// per-entry branching does not inflate that function's cognitive complexity.
fn pub_item_from_ra_json(
    v: &serde_json::Value,
    abs: &Path,
    target: &Path,
    file: &str,
) -> Option<PubItem> {
    let item_file = v.get("file")?.as_str()?;
    let item_path = Path::new(item_file)
        .canonicalize()
        .unwrap_or_else(|_| Path::new(item_file).to_path_buf());
    if item_path.as_path() != target {
        return None;
    }
    let name = v.get("name")?.as_str()?.to_string();
    let kind = v.get("kind")?.as_str()?.to_string();
    let line = v.get("line")?.as_u64()? as usize;
    let col = column_for_name_at_line(abs, &name, line).unwrap_or(0);
    Some(PubItem {
        name,
        kind,
        file: file.to_string(),
        line,
        col,
    })
}

// ---------- coder-binary helpers (extracted from coder_claude_runner, brief X.7c) ----------

/// Issue-body byte budget used by [`build_self_review_prompt`].
pub const SELF_REVIEW_ISSUE_BODY_BUDGET: usize = 3000;

// ---------- verifier-dol helpers (extracted from verifier_dol_runner, EPIC #161 Wave 3) ----------

/// Bash `tail -c 4096` — the last N bytes of the criterion's combined
/// stdout+stderr output that get attached to the `criterion passed` /
/// `criterion failed` event payload.
pub const CRITERION_OUTPUT_TAIL: usize = 4096;

// ---------- auditor ra-query helpers (brief #87 phase2) ----------
//
// These are the parser primitives behind the auditor-claude-runner's two
// finding-emitting stages: `ra_query_unwraps_stage` (every unwrap site
// becomes one Warn finding) and `ra_query_callers_pubsurface_stage` (each
// new pub item with zero callers becomes one Warn `orphan_pub` finding).
// Both stages are best-effort: a missing `ra-query` binary, a parse error,
// or a non-zero exit shorts out the stage with a `*_skipped` event rather
// than failing the auditor.

/// Tool name embedded in `FindingOrigin::Mechanical` for findings emitted
/// by the ra-query-driven stages.
pub const RA_QUERY_TOOL: &str = "ra-query";

/// Category for the per-unwrap Warn finding stream (auditor stage 1 of 2
/// added in brief #87 phase2). The daemon never gates on Warns; this is
/// purely informational.
pub const UNWRAPS_CATEGORY: &str = "unwraps";

/// Category for the per-orphan-pub Warn finding stream (auditor stage 2
/// of 2 added in brief #87 phase2). A pub item is "orphan" iff it was
/// added in this brief (vs base_branch) AND has zero workspace callers.
pub const ORPHAN_PUB_CATEGORY: &str = "orphan_pub";
