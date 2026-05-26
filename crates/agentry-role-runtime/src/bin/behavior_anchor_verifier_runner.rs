//! behavior-anchor-verifier-runner — two-SHA proof for Behavior anchors.
//!
//! See `specs/concepts/brief_contract.md::Behavior anchor verification` for
//! the protocol. For each `AssertionAnchor::Behavior` in
//! `brief.contract.assertions`, this binary:
//!
//! 1. Computes the parent SHA as `git merge-base HEAD origin/<base_branch>`.
//! 2. Captures the workspace HEAD SHA (which the runner treats as the
//!    "result" SHA).
//! 3. Clones `/workspace` (read-only mount) into `/tmp/proof-tree` so it can
//!    `git checkout` without ROFS errors.
//! 4. At the parent SHA, runs `<tool> test --test <stem(test_path)> <test_name>` — this MUST FAIL for
//!    the anchor to be non-vacuous.
//! 5. At the result SHA, runs `<tool> test --test <stem(test_path)> <test_name>` — this MUST PASS for
//!    the anchor to be verified.
//!
//! Vacuous (passes at parent) → Blocker `behavior_anchor_vacuous`. Unmet
//! (still fails at HEAD) → Blocker `behavior_anchor_unmet`. Any non-cargo
//! `tool` is unsupported in this slice → Warn `behavior_anchor_unsupported_tool`,
//! skip both proofs for that anchor. No Behavior anchors at all → emit
//! `{msg: "no behavior anchors"}` and `done shipped`.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use agentry_role_runtime::behavior_anchor::{collect_behavior_anchors, derive_cargo_test_target};
use agentry_role_runtime::bundle::{pointer_str_or, read_bundle_value};
use agentry_role_runtime::trace::{emit_done, emit_event, emit_finding, mech_finding, DoneGuard};
use orchestrator_types::contract::AssertionAnchor;
use orchestrator_types::{DoneReason, EventVerdict, FindingOrigin, ReviewFinding, Severity};
use serde_json::json;

const WORKSPACE_DIR: &str = "/workspace";
const PROOF_TREE_DIR: &str = "/tmp/proof-tree";
const PROOF_TARGET_DIR: &str = "/tmp/proof-target";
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

    let proof_tree = PathBuf::from(PROOF_TREE_DIR);
    if let Err(e) = setup_proof_tree(workspace, &proof_tree) {
        emit_event(json!({
            "error": "failed to set up /tmp/proof-tree",
            "detail": e,
        }));
        emit_done(EventVerdict::Failed, None);
        return;
    }
    std::env::set_var("CARGO_TARGET_DIR", PROOF_TARGET_DIR);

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
            &proof_tree,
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

/// Run the two-SHA proof for a single behavior anchor. Returns `true`
/// if the anchor breached (unmet, vacuous, or unsupported-tool soft
/// breach is excluded — unsupported tool is a warn only). The caller
/// aggregates breach across all anchors.
fn verify_one_anchor(
    proof_tree: &Path,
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

    let parent_exit = match run_anchor_test(proof_tree, parent_sha, tool, test_path, test_name) {
        Ok(code) => code,
        Err(e) => {
            emit_proof_run_failure("parent", tool, test_name, &e);
            return true;
        }
    };

    if parent_exit == 0 {
        emit_finding(&mech_finding(
            tool,
            "behavior_anchor_vacuous",
            &format!("test `{test_name}` already passes at parent — anchor proves no work"),
        ));
        return true;
    }

    let result_exit = match run_anchor_test(proof_tree, head_sha, tool, test_path, test_name) {
        Ok(code) => code,
        Err(e) => {
            emit_proof_run_failure("result", tool, test_name, &e);
            return true;
        }
    };

    if result_exit == 0 {
        emit_event(json!({
            "msg": "behavior anchor verified",
            "test_name": test_name,
        }));
        false
    } else {
        emit_finding(&mech_finding(
            tool,
            "behavior_anchor_unmet",
            &format!("test `{test_name}` still fails at HEAD after the brief"),
        ));
        true
    }
}

/// Emit the paired event + finding for a proof-tree spawn/execution
/// failure (parent or result SHA). The classification is always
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

fn setup_proof_tree(workspace: &Path, proof_tree: &Path) -> Result<(), String> {
    if proof_tree.exists() {
        std::fs::remove_dir_all(proof_tree)
            .map_err(|e| format!("rm -rf {}: {e}", proof_tree.display()))?;
    }
    let out = Command::new("git")
        .arg("clone")
        .arg("--shared")
        .arg(workspace)
        .arg(proof_tree)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("spawn git clone --shared: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git clone --shared exit {:?}: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

fn run_anchor_test(
    proof_tree: &Path,
    sha: &str,
    tool: &str,
    test_path: &Path,
    test_name: &str,
) -> Result<i32, String> {
    let checkout = Command::new("git")
        .args(["-c", "advice.detachedHead=false", "checkout", sha])
        .current_dir(proof_tree)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("spawn git checkout {sha}: {e}"))?;
    if !checkout.status.success() {
        return Err(format!(
            "git checkout {sha} exit {:?}: {}",
            checkout.status.code(),
            String::from_utf8_lossy(&checkout.stderr).trim()
        ));
    }
    let test_target = match derive_cargo_test_target(test_path) {
        Ok(t) => t,
        Err(e) => return Err(format!("derive test target: {e}")),
    };
    let status = Command::new(tool)
        .args(["test", "--test", &test_target, test_name])
        .current_dir(proof_tree)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .status()
        .map_err(|e| format!("spawn {tool} test: {e}"))?;
    Ok(status.code().unwrap_or(1))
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
