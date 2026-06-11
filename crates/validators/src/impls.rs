//! Real Validator implementations ported from the reviewer-mechanical bash
//! script in `orchestrator-runtime/src/seed.rs`.
//!
//! Each validator drives a single subprocess (cargo / git / bash /
//! `dead-pub-check`) and translates the result into a [`ValidatorReport`]:
//! pass on exit 0, otherwise a Blocker [`ValidatorFinding`] with a 2 KiB tail of the
//! combined stderr+stdout output. Brief 4 wires `registry_for(brief.kind)`
//! to the ship tool — for now nothing reads these impls.

use async_trait::async_trait;
use orchestrator_types::{review::Severity, ValidatorPipeline};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use tokio::process::Command;
use tracing::debug;

use crate::{BriefCtx, Validator, ValidatorFinding, ValidatorReport};

/// Reviewer-mechanical's combined-tail cap. Matches the 2000-char limit
/// used by `REVIEWER_MECHANICAL_AGENTRY_SCRIPT`.
const TAIL_BYTES: usize = 2048;

/// Per-brief target dir to avoid clobbering the coder's `target/`. The ship
/// tool may share this dir across validators in the same brief, but each
/// brief gets its own root.
fn target_dir(brief_id: &str) -> PathBuf {
    PathBuf::from(format!("/tmp/agentry-validators/{brief_id}/target"))
}

/// Last `n` bytes of `s` as a `String`, snapped to a UTF-8 char boundary.
fn tail(s: &str, n: usize) -> String {
    if s.len() <= n {
        return s.to_string();
    }
    let mut start = s.len() - n;
    while start < s.len() && !s.is_char_boundary(start) {
        start += 1;
    }
    s[start..].to_string()
}

/// `tail(stderr) + "\n---stdout---\n" + tail(stdout)`, each segment capped.
fn combined_output(stderr: &[u8], stdout: &[u8]) -> String {
    let stderr = String::from_utf8_lossy(stderr);
    let stdout = String::from_utf8_lossy(stdout);
    format!(
        "{}\n---stdout---\n{}",
        tail(&stderr, TAIL_BYTES),
        tail(&stdout, TAIL_BYTES)
    )
}

/// `cargo fmt --check` in the workspace.
pub struct FmtCheck;
pub static FMT_CHECK: FmtCheck = FmtCheck;

#[async_trait]
impl Validator for FmtCheck {
    fn name(&self) -> &'static str {
        "fmt_check"
    }
    async fn run(&self, ctx: &BriefCtx) -> anyhow::Result<ValidatorReport> {
        let out = Command::new("cargo")
            .args(["fmt", "--check"])
            .current_dir(&ctx.workspace_path)
            .env("CARGO_TARGET_DIR", target_dir(&ctx.brief_id))
            .output()
            .await?;
        if out.status.success() {
            return Ok(ValidatorReport::pass(self.name()));
        }
        Ok(ValidatorReport::fail(
            self.name(),
            vec![ValidatorFinding {
                file: None,
                line: None,
                severity: Severity::Blocker,
                message: combined_output(&out.stderr, &out.stdout),
            }],
        ))
    }
}

/// `cargo clippy --workspace --all-targets -- -D warnings`.
pub struct ClippyWorkspace;
pub static CLIPPY_WORKSPACE: ClippyWorkspace = ClippyWorkspace;

#[async_trait]
impl Validator for ClippyWorkspace {
    fn name(&self) -> &'static str {
        "clippy_workspace"
    }
    async fn run(&self, ctx: &BriefCtx) -> anyhow::Result<ValidatorReport> {
        let out = Command::new("cargo")
            .args([
                "clippy",
                "--workspace",
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ])
            .current_dir(&ctx.workspace_path)
            .env("CARGO_TARGET_DIR", target_dir(&ctx.brief_id))
            .output()
            .await?;
        if out.status.success() {
            return Ok(ValidatorReport::pass(self.name()));
        }
        Ok(ValidatorReport::fail(
            self.name(),
            vec![ValidatorFinding {
                file: None,
                line: None,
                severity: Severity::Blocker,
                message: combined_output(&out.stderr, &out.stdout),
            }],
        ))
    }
}

/// `cargo clippy -p <crate>` for every crate touched by `ctx.changed_files`.
///
/// Walks each changed path up the directory tree until it finds a
/// `Cargo.toml` containing `[package]` — that file's `name = "..."` line
/// names the crate. When `changed_files` is empty (e.g. the ship tool
/// hasn't populated it yet), this validator falls back to
/// [`ClippyWorkspace`] behaviour so a brief without diff context still
/// gets a real check.
pub struct ClippyScoped;
pub static CLIPPY_SCOPED: ClippyScoped = ClippyScoped;

#[async_trait]
impl Validator for ClippyScoped {
    fn name(&self) -> &'static str {
        "clippy_scoped"
    }
    async fn run(&self, ctx: &BriefCtx) -> anyhow::Result<ValidatorReport> {
        if ctx.changed_files.is_empty() {
            return run_workspace_clippy(ctx, self.name()).await;
        }
        let crates = collect_changed_crates(ctx).await?;
        if crates.is_empty() {
            return Ok(ValidatorReport::pass(self.name()));
        }
        run_scoped_clippy(ctx, self.name(), &crates).await
    }
}

/// Whole-workspace clippy invocation. Used when the brief has no
/// changed_files (empty diff path). Output mirrors `ClippyWorkspace`
/// but is reported under the caller's `name`.
async fn run_workspace_clippy(
    ctx: &BriefCtx,
    name: &'static str,
) -> anyhow::Result<ValidatorReport> {
    let out = Command::new("cargo")
        .args([
            "clippy",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ])
        .current_dir(&ctx.workspace_path)
        .env("CARGO_TARGET_DIR", target_dir(&ctx.brief_id))
        .output()
        .await?;
    if out.status.success() {
        return Ok(ValidatorReport::pass(name));
    }
    Ok(ValidatorReport::fail(
        name,
        vec![ValidatorFinding {
            file: None,
            line: None,
            severity: Severity::Blocker,
            message: combined_output(&out.stderr, &out.stdout),
        }],
    ))
}

/// Walk `ctx.changed_files` and collect the enclosing crate name for
/// each. Files outside a crate (docs/, scripts/) are silently
/// dropped; the caller treats an empty result as "nothing to lint".
async fn collect_changed_crates(ctx: &BriefCtx) -> anyhow::Result<BTreeSet<String>> {
    let mut crates: BTreeSet<String> = BTreeSet::new();
    for rel in &ctx.changed_files {
        let abs = ctx.workspace_path.join(rel);
        if let Some(name) = enclosing_crate_name(&abs).await? {
            crates.insert(name);
        }
    }
    Ok(crates)
}

/// Run `cargo clippy -p <crate> --all-targets -- -D warnings` for
/// each crate in `crates`. Collects per-crate failures into the
/// `ValidatorReport`. Partition-and-aggregate semantics — every
/// crate's clippy runs, even if an earlier one failed; the report
/// surfaces every blocker so the operator sees the full picture in
/// one cycle instead of fixing one then re-running.
async fn run_scoped_clippy(
    ctx: &BriefCtx,
    name: &'static str,
    crates: &BTreeSet<String>,
) -> anyhow::Result<ValidatorReport> {
    let mut findings = Vec::new();
    for crate_name in crates {
        let out = Command::new("cargo")
            .args([
                "clippy",
                "-p",
                crate_name,
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ])
            .current_dir(&ctx.workspace_path)
            .env("CARGO_TARGET_DIR", target_dir(&ctx.brief_id))
            .output()
            .await?;
        if !out.status.success() {
            let body = combined_output(&out.stderr, &out.stdout);
            findings.push(ValidatorFinding {
                file: None,
                line: None,
                severity: Severity::Blocker,
                message: format!("crate `{crate_name}` failed clippy:\n{body}"),
            });
        }
    }
    if findings.is_empty() {
        Ok(ValidatorReport::pass(name))
    } else {
        Ok(ValidatorReport::fail(name, findings))
    }
}

/// Walk `start`'s ancestors, return the `name` field of the first
/// `Cargo.toml` containing a `[package]` table. Returns `None` if no such
/// manifest exists between `start` and the filesystem root.
async fn enclosing_crate_name(start: &Path) -> anyhow::Result<Option<String>> {
    let mut cur: Option<&Path> = if start.is_dir() {
        Some(start)
    } else {
        start.parent()
    };
    while let Some(dir) = cur {
        if let Some(result) = crate_name_from_manifest(dir).await? {
            return Ok(result);
        }
        cur = dir.parent();
    }
    Ok(None)
}

/// Inspect `dir/Cargo.toml` for a `[package]` section.
/// Returns `Some(Some(name))` when found, `Some(None)` when `[package]`
/// exists but has no parseable name (bail out rather than climbing past a
/// virtual workspace manifest), and `None` when no qualifying manifest.
async fn crate_name_from_manifest(dir: &Path) -> anyhow::Result<Option<Option<String>>> {
    let manifest = dir.join("Cargo.toml");
    if !manifest.is_file() {
        return Ok(None);
    }
    let body = tokio::fs::read_to_string(&manifest).await?;
    if !has_package_section(&body) {
        // Virtual workspace (or other non-package manifest): keep climbing.
        return Ok(None);
    }
    Ok(Some(parse_package_name(&body)))
}

fn has_package_section(toml: &str) -> bool {
    toml.lines()
        .map(str::trim)
        .any(|l| l == "[package]" || l.starts_with("[package]"))
}

fn parse_package_name(toml: &str) -> Option<String> {
    let mut in_package = false;
    for line in toml.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_package = trimmed == "[package]";
            continue;
        }
        if !in_package {
            continue;
        }
        let Some(rest) = trimmed.strip_prefix("name") else {
            continue;
        };
        let rest = rest.trim_start();
        let Some(rest) = rest.strip_prefix('=') else {
            continue;
        };
        let rest = rest.trim();
        // Strip surrounding quotes if present.
        let name = rest
            .trim_start_matches('"')
            .trim_end_matches('"')
            .trim_start_matches('\'')
            .trim_end_matches('\'');
        if !name.is_empty() {
            return Some(name.to_string());
        }
    }
    None
}

/// `cargo test --workspace`.
pub struct TestWorkspace;
pub static TEST_WORKSPACE: TestWorkspace = TestWorkspace;

#[async_trait]
impl Validator for TestWorkspace {
    fn name(&self) -> &'static str {
        "test_workspace"
    }
    async fn run(&self, ctx: &BriefCtx) -> anyhow::Result<ValidatorReport> {
        let out = Command::new("cargo")
            .args(["test", "--workspace"])
            .current_dir(&ctx.workspace_path)
            .env("CARGO_TARGET_DIR", target_dir(&ctx.brief_id))
            .output()
            .await?;
        if out.status.success() {
            return Ok(ValidatorReport::pass(self.name()));
        }
        Ok(ValidatorReport::fail(
            self.name(),
            vec![ValidatorFinding {
                file: None,
                line: None,
                severity: Severity::Blocker,
                message: combined_output(&out.stderr, &out.stdout),
            }],
        ))
    }
}

/// `bash scripts/arch-check.sh` — agentry's spec/cfdb gate.
///
/// Tolerates the script not existing in non-agentry repos: when
/// `scripts/arch-check.sh` is absent the validator is a no-op and returns
/// [`ValidatorReport::pass`] with no findings. The ship tool is reused
/// across projects, only some of which use the arch-check pipeline.
pub struct ArchCheck;
pub static ARCH_CHECK: ArchCheck = ArchCheck;

#[async_trait]
impl Validator for ArchCheck {
    fn name(&self) -> &'static str {
        "arch_check"
    }
    async fn run(&self, ctx: &BriefCtx) -> anyhow::Result<ValidatorReport> {
        let script = ctx.workspace_path.join("scripts/arch-check.sh");
        if !script.is_file() {
            return Ok(ValidatorReport::pass(self.name()));
        }
        let out = Command::new("bash")
            .arg("scripts/arch-check.sh")
            .current_dir(&ctx.workspace_path)
            .output()
            .await?;
        if out.status.success() {
            return Ok(ValidatorReport::pass(self.name()));
        }
        Ok(ValidatorReport::fail(
            self.name(),
            vec![ValidatorFinding {
                file: None,
                line: None,
                severity: Severity::Blocker,
                message: combined_output(&out.stderr, &out.stdout),
            }],
        ))
    }
}

/// Path to the bind-mounted `dead-pub-check` binary on the role host.
const DEAD_PUB_CHECK_BIN: &str = "/usr/local/bin/dead-pub-check";

/// Invokes the bind-mounted `dead-pub-check` binary with
/// `{diff, workspace_root}` JSON on stdin (matching the protocol in
/// `crates/coder-precommit/src/bin/dead_pub_check.rs`). Falls through to
/// pass when the binary is not present, mirroring the
/// `dead_pub_check_unavailable` warn-skip handling in the existing
/// reviewer-mechanical script.
pub struct DeadPubCheck;
pub static DEAD_PUB_CHECK: DeadPubCheck = DeadPubCheck;

#[async_trait]
impl Validator for DeadPubCheck {
    fn name(&self) -> &'static str {
        "dead_pub_check"
    }
    async fn run(&self, ctx: &BriefCtx) -> anyhow::Result<ValidatorReport> {
        if !Path::new(DEAD_PUB_CHECK_BIN).is_file() {
            debug!("dead_pub_check_unavailable: {DEAD_PUB_CHECK_BIN} not present; skipping gate");
            return Ok(ValidatorReport::pass(self.name()));
        }

        // Diff vs HEAD captures the coder's uncommitted changes — matches the
        // reviewer-mechanical seed which uses `git diff --cached` at
        // pre-commit time. Brief 4 may extend BriefCtx with base_branch.
        let diff_out = Command::new("git")
            .args(["diff", "-U0"])
            .current_dir(&ctx.workspace_path)
            .output()
            .await?;
        let diff = if diff_out.status.success() {
            String::from_utf8_lossy(&diff_out.stdout).to_string()
        } else {
            String::new()
        };

        let workspace_root = ctx.workspace_path.to_string_lossy().to_string();
        let payload = serde_json::json!({
            "diff": diff,
            "workspace_root": workspace_root,
        })
        .to_string();

        use std::process::Stdio;
        use tokio::io::AsyncWriteExt;

        let mut child = Command::new(DEAD_PUB_CHECK_BIN)
            .current_dir(&ctx.workspace_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(payload.as_bytes()).await?;
            stdin.shutdown().await?;
        }
        let out = child.wait_with_output().await?;
        if out.status.success() {
            return Ok(ValidatorReport::pass(self.name()));
        }
        Ok(ValidatorReport::fail(
            self.name(),
            vec![ValidatorFinding {
                file: None,
                line: None,
                severity: Severity::Blocker,
                message: combined_output(&out.stderr, &out.stdout),
            }],
        ))
    }
}

/// Resolve the validator pipeline for a given brief kind.
///
/// Order is the order validators run in (sequential; the ship tool may choose
/// to run them in parallel via `JoinSet` — order here is informational).
///
/// `Triage` and `TrivialDoc` dispatch to an empty list: their previous
/// content was entirely no-op stubs (`report_only`, `markdown_lint`,
/// `specs_arch_check`) that gave a false-green signal to ship. Real
/// implementations for those pipelines land when an actual checker
/// is wired.
#[must_use]
pub fn registry_for(pipeline: ValidatorPipeline) -> Vec<&'static dyn Validator> {
    match pipeline {
        ValidatorPipeline::Mechanical => vec![&FMT_CHECK, &CLIPPY_SCOPED, &ARCH_CHECK],
        ValidatorPipeline::Refactor => {
            vec![&CLIPPY_WORKSPACE, &TEST_WORKSPACE, &ARCH_CHECK]
        }
        ValidatorPipeline::BugFix => vec![&TEST_WORKSPACE, &ARCH_CHECK],
        ValidatorPipeline::Feature => vec![&TEST_WORKSPACE, &ARCH_CHECK, &CLIPPY_WORKSPACE],
        ValidatorPipeline::Substrate => vec![&TEST_WORKSPACE, &ARCH_CHECK, &CLIPPY_WORKSPACE],
        ValidatorPipeline::Triage | ValidatorPipeline::TrivialDoc => vec![],
    }
}
