//! behavior-anchor-verifier-runner — two-SHA definition check for Behavior anchors.
//!
//! See `specs/concepts/brief_contract.md::Behavior anchor verification` for
//! the protocol. For each `AssertionAnchor::Behavior` in
//! `brief.contract.assertions`, this binary:
//!
//! 1. Computes the parent SHA as `git merge-base HEAD origin/<base_branch>`.
//! 2. Captures the workspace HEAD SHA (which the runner treats as the
//!    "result" SHA).
//! 3. At the parent SHA, runs `git show <parent_sha>:<test_path>` and asserts
//!    the named test fn is NOT defined. If the test is already defined there,
//!    the anchor proves no work (`behavior_anchor_vacuous`).
//! 4. At the result SHA, runs `git show <head_sha>:<test_path>` and asserts the
//!    named test fn IS defined. If it is absent, the brief did not produce the
//!    anchored test (`behavior_anchor_unmet`).
//! 5. Execution-proof (the test actually passes) is delegated to CI on the
//!    shipped PR — the ci-watcher-agentry role downstream blocks merge on a
//!    failing test the same way it blocks on any other check.
//!
//! Per `specs/concepts/brief_contract.md::Behavior anchor verification` —
//! "agent containers don't compile" governs every role spawn including this
//! one. The pre-#1190 design ran `cargo test --test <stem> <name>` at two SHAs
//! inside the verifier container, which compiled the workspace twice from
//! scratch and OOM-killed the host under 4 parallel briefs (incident
//! 2026-05-26 09:14-09:44Z, exit_code=137). The current design reads bytes
//! from the git object store via `git show` and string-matches the function
//! signature — no compilation, no cargo, no temporary clone.
//!
//! Vacuous (test already defined at parent) → Blocker `behavior_anchor_vacuous`.
//! Unmet (test absent at HEAD) → Blocker `behavior_anchor_unmet`. Any non-cargo
//! `tool` is unsupported in this slice → Warn `behavior_anchor_unsupported_tool`,
//! skip both proofs for that anchor. No Behavior anchors at all → emit
//! `{msg: "no behavior anchors"}` and `done shipped`.

use std::path::Path;
use std::process::{Command, Stdio};

use agentry_role_runtime::behavior_anchor::{collect_behavior_anchors, file_body_defines_test};
use agentry_role_runtime::bundle::{pointer_str_or, read_bundle_value};
use agentry_role_runtime::trace::{emit_done, emit_event, emit_finding, mech_finding, DoneGuard};
use orchestrator_types::contract::AssertionAnchor;
use orchestrator_types::{DoneReason, EventVerdict, FindingOrigin, ReviewFinding, Severity};
use serde_json::json;

const WORKSPACE_DIR: &str = "/workspace";
const DEFAULT_BASE_BRANCH: &str = "develop";

fn main() {
    if agentry_role_runtime::build_provenance::handle_version_flag() {
        std::process::exit(0);
    }
    let _guard = DoneGuard::new();

    let bundle = match read_bundle_value() {
        Ok(v) => v,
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
            return;
        }
    };

    let anchors = collect_behavior_anchors(&bundle);
    if anchors.is_empty() {
        emit_event(json!({"msg": "no behavior anchors"}));
        emit_done(EventVerdict::Shipped, None);
        return;
    }

    let base_branch = pointer_str_or(&bundle, "/brief/payload/base_branch", DEFAULT_BASE_BRANCH);

    let workspace = Path::new(WORKSPACE_DIR);
    let head_sha = match git_rev_parse(workspace, "HEAD") {
        Ok(s) => s,
        Err(e) => {
            emit_event(json!({
                "error": "git rev-parse HEAD failed",
                "detail": e,
            }));
            emit_done(EventVerdict::Failed, None);
            return;
        }
    };
    let parent_sha = match git_merge_base(workspace, &base_branch) {
        Ok(s) => s,
        Err(e) => {
            emit_event(json!({
                "error": "git merge-base failed",
                "detail": e,
            }));
            emit_done(EventVerdict::Failed, None);
            return;
        }
    };

    let mut breach = false;
    for anchor in &anchors {
        let AssertionAnchor::Behavior {
            tool,
            test_path,
            test_name,
        } = anchor
        else {
            continue;
        };

        if verify_one_anchor(
            workspace,
            &parent_sha,
            &head_sha,
            tool,
            test_path,
            test_name,
        ) {
            breach = true;
        }
    }

    if breach {
        emit_done(EventVerdict::ReworkNeeded, None);
    } else {
        emit_event(json!({"msg": "all behavior anchors verified"}));
        emit_done(EventVerdict::Shipped, None);
    }
}

/// Run the two-SHA definition check for a single behavior anchor. Returns
/// `true` if the anchor breached (test already defined at parent → vacuous,
/// test absent at HEAD → unmet, or an internal probe failed). Unsupported
/// tool is a warn only — caller does not aggregate it as breach.
fn verify_one_anchor(
    workspace: &Path,
    parent_sha: &str,
    head_sha: &str,
    tool: &str,
    test_path: &Path,
    test_name: &str,
) -> bool {
    if tool != "cargo" {
        emit_finding(&unsupported_tool_finding(tool, test_name));
        return false;
    }

    emit_event(json!({
        "msg": "verifying behavior anchor",
        "tool": tool,
        "test_path": test_path.display().to_string(),
        "test_name": test_name,
    }));

    let parent_defined = match check_test_defined(workspace, parent_sha, test_path, test_name) {
        Ok(b) => b,
        Err(e) => {
            emit_proof_run_failure("parent", tool, test_name, &e);
            return true;
        }
    };

    if parent_defined {
        emit_finding(&mech_finding(
            tool,
            "behavior_anchor_vacuous",
            &format!("test `{test_name}` is already defined at parent SHA — anchor proves no work"),
        ));
        return true;
    }

    let head_defined = match check_test_defined(workspace, head_sha, test_path, test_name) {
        Ok(b) => b,
        Err(e) => {
            emit_proof_run_failure("result", tool, test_name, &e);
            return true;
        }
    };

    if head_defined {
        emit_event(json!({
            "msg": "behavior anchor verified",
            "test_name": test_name,
        }));
        false
    } else {
        emit_finding(&mech_finding(
            tool,
            "behavior_anchor_unmet",
            &format!(
                "test `{test_name}` is not defined at HEAD in `{}` — brief did not produce the anchored test (execution-pass is verified by CI)",
                test_path.display(),
            ),
        ));
        true
    }
}

/// Emit the paired event + finding for a proof-stage probe failure
/// (parent or result SHA). The classification is always
/// `behavior_anchor_unmet` because a proof we could not run is, by
/// definition, not met.
fn emit_proof_run_failure(phase: &str, tool: &str, test_name: &str, detail: &str) {
    emit_event(json!({
        "error": format!("{phase} proof failed to run"),
        "test_name": test_name,
        "detail": detail,
    }));
    emit_finding(&mech_finding(
        tool,
        "behavior_anchor_unmet",
        &format!("{phase} proof for `{test_name}` could not run: {detail}"),
    ));
}

fn git_rev_parse(workspace: &Path, rev: &str) -> Result<String, String> {
    let out = Command::new("git")
        .args(["rev-parse", rev])
        .current_dir(workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("spawn git rev-parse: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "exit {:?}: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn git_merge_base(workspace: &Path, base_branch: &str) -> Result<String, String> {
    let remote_ref = format!("origin/{base_branch}");
    let out = Command::new("git")
        .args(["merge-base", "HEAD", &remote_ref])
        .current_dir(workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("spawn git merge-base: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "exit {:?}: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Read `<test_path>` at `sha` via `git show <sha>:<test_path>` and check
/// whether `test_name` is defined as a function within. Returns
/// `Ok(false)` when the file does not exist at that SHA (its absence is
/// a meaningful negative result, not an infra failure). Returns
/// `Err(_)` only when the git invocation itself fails to spawn or the
/// blob read errors for a reason other than "path not in tree".
///
/// Match shape: a single-line regex against each line of the blob body,
/// looking for an optional `pub ` / `async ` modifier prefix followed by
/// `fn <test_name>` — `<test_name>` is `\Q...\E`-escaped so regex
/// metacharacters in identifiers (Rust forbids all of them today, but
/// keep the escape so the matcher is future-proof and audit-safe). The
/// word-boundary `\b` after the name prevents `fn foo` from matching a
/// search for `test_name = "fo"`.
///
/// Per `specs/concepts/brief_contract.md::Behavior anchor verification`
/// this is the inner predicate of the two-SHA definition proof.
fn check_test_defined(
    workspace: &Path,
    sha: &str,
    test_path: &Path,
    test_name: &str,
) -> Result<bool, String> {
    let path_str = test_path.to_str().ok_or_else(|| {
        format!(
            "test_path is non-UTF8 and cannot be passed to git show: {}",
            test_path.display()
        )
    })?;
    let object = format!("{sha}:{path_str}");
    let out = Command::new("git")
        .args(["show", &object])
        .current_dir(workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("spawn git show {object}: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        // "path '<x>' exists on disk, but not in 'sha'" or "path '<x>' does not
        // exist in 'sha'" — both are valid negatives, not infra errors. Any
        // other failure mode (network, repo corruption, missing sha) is a
        // genuine probe failure.
        let s = stderr.to_lowercase();
        if s.contains("does not exist") || s.contains("exists on disk") {
            return Ok(false);
        }
        return Err(format!(
            "git show {object} exit {:?}: {}",
            out.status.code(),
            stderr.trim()
        ));
    }
    let body = String::from_utf8_lossy(&out.stdout);
    Ok(file_body_defines_test(&body, test_name))
}

fn unsupported_tool_finding(tool: &str, test_name: &str) -> ReviewFinding {
    ReviewFinding {
        file: None,
        line: None,
        severity: Severity::Warn,
        origin: FindingOrigin::Mechanical {
            tool: tool.into(),
            rule: Some("behavior_anchor_unsupported_tool".into()),
        },
        category: "behavior_anchor".into(),
        message: format!(
            "tool `{tool}` not supported by this runner (test `{test_name}`); skipping two-SHA proof"
        ),
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }
}
