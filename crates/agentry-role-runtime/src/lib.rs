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
pub mod bundle;
pub use bundle::{
    parse_allowed_tools, parse_brief_context, parse_success_criteria, parse_verifies_brief_id,
    parse_work_permit, pointer_str, pointer_str_or, read_bundle, read_bundle_value,
    split_criterion, string_array_field, BriefContext, PriorFinding,
};
pub mod build_provenance;
pub mod ci_watcher_runner;
pub mod claude;
pub mod coder_self_retry;
pub use coder_self_retry::CoderSelfRetry;
pub mod fence_proposer;
pub mod git_diff;
pub use git_diff::{
    changed_rs_files, commit_disagreement_work, parse_diff_added_lines, poll_diff_until_nonempty,
    push_disagreement_branch, working_tree_has_any_changes_in, workspace_is_git_repo,
    CommitDisagreementOutcome, DiffPollOutcome,
};
pub mod intent_indexer;
pub mod lesson_council;
pub mod lessons_writer_claude;
pub mod planner;
pub mod post_mortem_clusterer;
pub mod pr_rebaser;
pub mod precommit_gate;
pub mod prompt;
pub mod ra_query;
pub mod sandbox;
pub use sandbox::{assert_workspace_cwd, init_permit, permit};
pub mod trace;
pub use trace::{
    emit_done, emit_event, emit_finding, emit_message, emit_tool_refused, mech_finding,
    mech_finding_warn, orphan_pub_finding, ra_query_present, ra_query_skipped_event,
    verdict_for_exit_code, DoneGuard,
};
pub mod parse_util;
pub use parse_util::{
    head_bytes, slice_json_array, slice_json_object, slice_last_json_array, strip_fences,
    tail_bytes, tail_lines,
};
pub mod shipper_runner;
pub use build_provenance::{handle_version_flag, RunnerBuildProvenance};
pub use claude::{scope_violation, stream_claude, stream_claude_via_stdin, StreamErr};
pub use precommit_gate::{
    body_has_verb_syntax, check_god_fn, classify_self_review_unapplied, clones_to_findings,
    collect_blocker_findings, complexity_to_findings, decide_gate, derive_fqn,
    drop_empty_blocker_findings, first_blocking_preflight_smell,
    format_mechanical_findings_summary, is_orphan_pub_item, is_v1_plus_topology,
    orphan_pub_item_finding, parse_allowlist_toml, parse_callers_count, parse_findings,
    parse_new_pub_items, parse_self_review_object, parse_severity, parse_unwraps_findings,
    prepass_callers_to_findings, prepass_complexity_to_findings, prepass_unwraps_to_findings,
    ra_query_pre_pass, run_fence, run_ra_query, smell_grep_v_mod_tests,
    smell_huge_baseline_zero_expected, smell_wc_l_without_cfg_test, unwraps_to_findings, FenceKind,
    GateDecision, NewPubItem, PublicApiAllowlist, RaQueryPrePass, SelfReviewClassification,
    SelfReviewResult, Threshold, UnappliedVerb, UnwrapSeverity, FENCE_MATRIX, GATE_CATEGORY,
    GATE_SOURCE, MAX_CYCLOMATIC, MAX_LOC, MAX_PARAMS, PREFLIGHT_CATEGORY, PREFLIGHT_SMELL_CAUSE,
    PREFLIGHT_TOOL,
};
pub use prompt::{
    build_coder_prompt, build_review_prompt, build_review_prompt_with_mechanical_findings,
    build_reviewer_combined, build_rework_banner, build_self_review_prompt,
};

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

// ---------- shared helpers (consolidated from runner binaries, brief #213) ----------

/// Which AC verifier provider an `ac-verifier-runner` invocation runs.
///
/// Each variant maps 1:1 to a bind-mounted host binary on `PATH` inside the
/// container. The string returned by `binary_name` is used both for `Command`
/// dispatch and for human-readable msg prefixes in degradation events
/// (preserving the bash scripts' wording).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Claude,
    Gemini,
    Grok,
    Mistral,
}

impl Provider {
    pub fn binary_name(self) -> &'static str {
        match self {
            Provider::Claude => "ac-verifier",
            Provider::Gemini => "ac-verifier-gemini",
            Provider::Grok => "ac-verifier-grok",
            Provider::Mistral => "ac-verifier-mistral",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "claude" => Some(Provider::Claude),
            "gemini" => Some(Provider::Gemini),
            "grok" => Some(Provider::Grok),
            "mistral" => Some(Provider::Mistral),
            _ => None,
        }
    }
}

/// Probe whether the diff between `origin/<base_branch>` and `HEAD`
/// touches zero `.rs` files. Used by the coder exitpoint to skip the
/// .rs-specific cargo gates (fmt) on diffs that contain only docs,
/// config, or JSON. Acceptance still runs regardless of the probe.
///
/// Runs `git diff --name-only origin/<base>...HEAD -- *.rs` from
/// `workspace`. Returns `Ok(true)` when the output is empty after
/// trimming, `Ok(false)` when at least one `.rs` path is listed, and
/// `Err(_)` on spawn failure or non-zero git exit (caller falls back
/// to the full gate path — fail safe, do not bypass on probe error).
pub fn diff_has_no_rs_files_in(
    workspace: &std::path::Path,
    base_branch: &str,
) -> Result<bool, String> {
    // A .rs file counts as changed if EITHER:
    //   (a) the working tree / index has any .rs modification or new untracked
    //       file (`git status --porcelain -uall`), OR
    //   (b) HEAD already has committed .rs deltas vs `origin/<base>`
    //       (`git diff origin/<base>...HEAD`).
    //
    // At coder exitpoint time the agent's edits are typically uncommitted, so
    // (a) is the load-bearing check. (b) preserves the committed-but-not-pushed
    // case for briefs that loop through rework and accumulate commits before
    // re-entering exitpoint.
    //
    // Returns Ok(true) only when BOTH probes return empty.

    let status_out = Command::new("git")
        .arg("status")
        .arg("--porcelain")
        .arg("--untracked-files=all")
        .arg("--")
        .arg("*.rs")
        .current_dir(workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("spawn git status: {e}"))?;
    if !status_out.status.success() {
        return Err(format!(
            "git status exit {:?}: {}",
            status_out.status.code(),
            String::from_utf8_lossy(&status_out.stderr).trim()
        ));
    }
    if !String::from_utf8_lossy(&status_out.stdout)
        .trim()
        .is_empty()
    {
        return Ok(false);
    }

    let diff_out = Command::new("git")
        .arg("diff")
        .arg("--name-only")
        .arg(format!("origin/{base_branch}...HEAD"))
        .arg("--")
        .arg("*.rs")
        .current_dir(workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("spawn git diff: {e}"))?;
    if !diff_out.status.success() {
        return Err(format!(
            "git diff exit {:?}: {}",
            diff_out.status.code(),
            String::from_utf8_lossy(&diff_out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&diff_out.stdout).trim().is_empty())
}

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
    let abs_canon = abs.canonicalize().unwrap_or_else(|_| abs.clone());
    Ok(arr
        .iter()
        .filter_map(|v| {
            let item_file = v.get("file")?.as_str()?;
            let item_path = Path::new(item_file)
                .canonicalize()
                .unwrap_or_else(|_| Path::new(item_file).to_path_buf());
            if item_path != abs_canon {
                return None;
            }
            let name = v.get("name")?.as_str()?.to_string();
            let kind = v.get("kind")?.as_str()?.to_string();
            let line = v.get("line")?.as_u64()? as usize;
            let col = column_for_name_at_line(&abs, &name, line).unwrap_or(0);
            Some(PubItem {
                name,
                kind,
                file: file.to_string(),
                line,
                col,
            })
        })
        .collect())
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
