//! Callers-zero fence machinery (pre-diff worktree, pub-surface diff,
//! zero-caller classification) — relocated byte-for-byte from
//! `precommit_gate.rs` (#1949, Regime-A mechanical relocation). Crate-private:
//! the only entry point is [`run_callers_fence`], invoked by
//! `precommit_gate::run_fence`.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

use orchestrator_types::{FindingOrigin, ReviewFinding, Severity};

use super::{pub_surface_at, PubItem};
use crate::precommit_gate::{fence_severity, run_ra_query, FenceKind};

/// Build the Warn finding emitted when the pre-diff worktree cannot be
/// created (e.g. read-only workspace mount in the reviewer container).
/// The callers fence is skipped; metric fences (complexity, unwraps) still ran.
fn callers_fence_skipped_finding(e: &str) -> ReviewFinding {
    ReviewFinding {
        file: None,
        line: None,
        severity: Severity::Warn,
        origin: FindingOrigin::Mechanical {
            tool: "ra-query".into(),
            rule: Some("callers_fence_skipped".into()),
        },
        category: "fence".into(),
        message: format!(
            "callers fence skipped: pre-diff worktree creation failed (git worktree add: {e}). \
             Likely a read-only workspace mount; complexity/unwraps fences still ran. \
             Restore writability of `.git/worktrees/` in the reviewer container to re-enable \
             the callers-zero check."
        ),
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }
}

/// Run the callers fence for all changed files: create a pre-diff worktree,
/// iterate via [`callers_fence_loop`], and clean up unconditionally.
///
/// On ROFS worktree-creation failure returns `Ok` with a single Warn finding
/// (not a substrate error — the reviewer container mounts the workspace
/// read-only by design). On ra-query failure inside the loop returns `Err`
/// for [`run_fence`] to route through [`fence_fail_closed`].
pub(crate) fn run_callers_fence(
    workspace: &Path,
    base_branch: &str,
    changed: &[String],
) -> Result<Vec<ReviewFinding>, (&'static str, String)> {
    let pre = match create_pre_diff_worktree(workspace, base_branch) {
        Ok(p) => p,
        Err(e) => return Ok(vec![callers_fence_skipped_finding(&e)]),
    };
    let result = callers_fence_loop(workspace, &pre, changed);
    cleanup_pre_diff_worktree(&pre);
    result
}

/// Iterate `changed` through [`run_callers_fence_for_file`]. Separated from
/// [`run_callers_fence`] so cleanup runs unconditionally regardless of `?`
/// propagation.
fn callers_fence_loop(
    workspace: &Path,
    pre: &Path,
    changed: &[String],
) -> Result<Vec<ReviewFinding>, (&'static str, String)> {
    let removed = removed_pub_items(workspace, pre, changed);
    let mut out = Vec::new();
    for f in changed {
        let abs = workspace.join(f);
        if !abs.is_file() {
            continue;
        }
        out.extend(run_callers_fence_for_file(workspace, pre, f, &removed)?);
    }
    Ok(out)
}

/// Collect the (kind, name) pairs of pub items REMOVED by the diff: present
/// in the pre-diff worktree's surface of a changed file, absent from the
/// post-side (including files deleted outright — their post surface is
/// empty). An added item matching a removed pair is a relocation (a MOVE),
/// not a new pub: its caller graph is pre-existing reality, so the
/// dead-on-arrival split-brain signal does not apply (the FENCE_MATRIX
/// CallersZero row's own rationale: "NOT a metric on pre-existing code";
/// brf_work_1906_memory_crate_v1 — a spec-anchored zero-caller placeholder
/// moved by a Portage was flagged as new). Surface failures here degrade
/// toward the empty set — fewer exclusions, never fewer findings — and the
/// per-file classification still surfaces the failure as a meta-finding.
fn removed_pub_items(workspace: &Path, pre: &Path, changed: &[String]) -> Vec<(String, String)> {
    let mut removed = Vec::new();
    for f in changed {
        let (Ok(pre_items), Ok(post_items)) =
            (pub_surface_at(pre, f), pub_surface_at(workspace, f))
        else {
            continue;
        };
        for p in &pre_items {
            if !post_items
                .iter()
                .any(|q| q.name == p.name && q.kind == p.kind)
            {
                removed.push((p.kind.clone(), p.name.clone()));
            }
        }
    }
    removed
}

/// Extract caller count from a single `ra-query callers` result object.
/// Accepts `{"callers": [...]}` (standard CallersResult shape) and a bare
/// JSON array. Returns `None` when the shape is unrecognised (unresolved).
fn callers_count_from_result(result: &Value) -> Option<usize> {
    result
        .get("callers")
        .and_then(Value::as_array)
        .map(|a| a.len())
        .or_else(|| result.as_array().map(|a| a.len()))
}

/// Run the per-file callers fence: diff post- vs pre-worktree pub surface,
/// and for each newly-introduced pub item ask ra-query who calls it via a
/// SINGLE batched invocation per file (batch contract: multi-position output
/// is a JSON array of CallersResult objects in input order; single-position
/// output is the bare object). Zero callers = Blocker (split-brain
/// candidate); unresolved = Warn. Returns `(reason, detail)` for ra-query /
/// pub-surface failures so the caller can route through `fail_closed`.
fn run_callers_fence_for_file(
    workspace: &Path,
    pre: &Path,
    f: &str,
    removed: &[(String, String)],
) -> Result<Vec<ReviewFinding>, (&'static str, String)> {
    let mut out = Vec::new();
    let post = pub_surface_at(workspace, f);
    let pre_items = pub_surface_at(pre, f);
    let mut new_items = match classify_new_pub_items(f, post, pre_items) {
        Ok(items) => items,
        Err(meta) => {
            let rf = *meta;
            return Err(("pub_surface_unresolved", rf.message));
        }
    };
    // Relocation awareness: an item whose (kind, name) was removed elsewhere
    // in the same diff is a MOVE, not a new pub — see removed_pub_items.
    new_items.retain(|i| {
        !removed
            .iter()
            .any(|(kind, name)| *kind == i.kind && *name == i.name)
    });
    // Collect into a stable slice so both passes see the identical item set.
    let new_items: Vec<&PubItem> = new_items.iter().collect();
    let abs_s = workspace.join(f).to_string_lossy().into_owned();
    // Items with col==0 cannot be resolved by ra-query.
    for item in new_items.iter().copied().filter(|i| i.col == 0) {
        let pos = format!("{}:{}:{}", abs_s, item.line, item.col);
        out.push(callers_unresolved_finding(f, item, &pos));
    }
    // Batch query for items with resolved column positions.
    let resolvable: Vec<&PubItem> = new_items.iter().copied().filter(|i| i.col != 0).collect();
    if resolvable.is_empty() {
        return Ok(out);
    }
    let workspace_s = workspace.to_string_lossy().into_owned();
    let positions: Vec<String> = resolvable
        .iter()
        .map(|i| format!("{}:{}:{}", abs_s, i.line, i.col))
        .collect();
    let mut args: Vec<&str> = vec!["callers"];
    for pos in &positions {
        args.push(pos.as_str());
    }
    args.extend_from_slice(&["-p", &workspace_s, "-f", "json"]);
    let j = run_ra_query(&args).map_err(|e| ("callers_query_failed", format!("{f}: {e}")))?;
    let counts: Vec<Option<usize>> = if resolvable.len() == 1 {
        vec![callers_count_from_result(&j)]
    } else {
        j.as_array()
            .ok_or((
                "callers_query_failed",
                format!("{f}: expected JSON array for batch"),
            ))?
            .iter()
            .map(callers_count_from_result)
            .collect()
    };
    if counts.len() != resolvable.len() {
        return Err((
            "callers_query_failed",
            format!(
                "{f}: batch result count {} != query count {}",
                counts.len(),
                resolvable.len()
            ),
        ));
    }
    for (item, count) in resolvable.iter().zip(counts) {
        match count {
            Some(0) => out.push(callers_zero_finding(f, item)),
            Some(_) => {}
            None => {
                let pos = format!("{}:{}:{}", abs_s, item.line, item.col);
                out.push(callers_unresolved_finding(f, item, &pos));
            }
        }
    }
    Ok(out)
}

/// Decide how to react to a (post, pre) pub-surface pair for one file.
/// On either-side failure, return the meta-finding the caller must emit
/// instead of running difference/callers — v3 regression: pre-side failure
/// must not cascade into N callers_zero false-positives on pre-existing
/// pub items.
fn classify_new_pub_items(
    file: &str,
    post: Result<Vec<PubItem>, String>,
    pre: Result<Vec<PubItem>, String>,
) -> Result<Vec<PubItem>, Box<ReviewFinding>> {
    match (post, pre) {
        (Err(e), _) => Err(Box::new(pub_surface_unresolved_finding(file, "post", &e))),
        (_, Err(e)) => Err(Box::new(pub_surface_unresolved_finding(file, "pre", &e))),
        (Ok(post_items), Ok(pre_items)) => Ok(difference(&post_items, &pre_items)),
    }
}

fn create_pre_diff_worktree(workspace: &Path, base_branch: &str) -> Result<PathBuf, String> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let path =
        std::env::temp_dir().join(format!("agentry-pre-diff-{}-{}", std::process::id(), nanos,));
    let out = Command::new("git")
        .arg("worktree")
        .arg("add")
        .arg("--detach")
        .arg(&path)
        .arg(format!("origin/{base_branch}"))
        .current_dir(workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("spawn git worktree add: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "exit {:?}: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).trim(),
        ));
    }
    Ok(path)
}

fn cleanup_pre_diff_worktree(path: &Path) {
    let _ = Command::new("git")
        .arg("worktree")
        .arg("remove")
        .arg("--force")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn difference(post: &[PubItem], pre: &[PubItem]) -> Vec<PubItem> {
    post.iter()
        .filter(|p| {
            !pre.iter()
                .any(|q| q.name == p.name && q.kind == p.kind && q.file == p.file)
        })
        .cloned()
        .collect()
}

fn callers_zero_finding(file: &str, item: &PubItem) -> ReviewFinding {
    ReviewFinding {
        file: Some(file.to_string()),
        line: Some(item.line as u32),
        severity: fence_severity(FenceKind::CallersZero),
        origin: FindingOrigin::Mechanical {
            tool: "ra-query".into(),
            rule: Some("callers_zero".into()),
        },
        category: "fence".into(),
        message: format!(
            "split-brain candidate: new pub item `{}` has zero callers in workspace",
            item.name,
        ),
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }
}

fn pub_surface_unresolved_finding(file: &str, side: &str, detail: &str) -> ReviewFinding {
    ReviewFinding {
        file: Some(file.to_string()),
        line: None,
        severity: Severity::Warn,
        origin: FindingOrigin::Mechanical {
            tool: "ra-query".into(),
            rule: Some("pub_surface_unresolved".into()),
        },
        category: "fence".into(),
        message: format!(
            "callers fence skipped for `{file}`: {side}-diff pub-surface unresolved ({detail}) — please verify integration manually",
        ),
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }
}

fn callers_unresolved_finding(file: &str, item: &PubItem, pos: &str) -> ReviewFinding {
    ReviewFinding {
        file: Some(file.to_string()),
        line: Some(item.line as u32),
        severity: Severity::Warn,
        origin: FindingOrigin::Mechanical {
            tool: "ra-query".into(),
            rule: Some("callers_unresolved".into()),
        },
        category: "fence".into(),
        message: format!(
            "callers query could not resolve `{}` at {pos} — please verify integration manually",
            item.name,
        ),
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }
}
