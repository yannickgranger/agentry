//! Validator pipeline for briefs.
//!
//! Real validator implementations live in [`impls`]. Pipelines whose
//! validators have not yet been implemented dispatch to an empty list
//! rather than silently-passing stubs.

#![forbid(unsafe_code)]

use async_trait::async_trait;
use orchestrator_types::{review::Severity, ValidatorPipeline};
use serde::Serialize;
use std::path::PathBuf;

pub mod impls;

/// Per-brief context handed to every [`Validator`].
#[derive(Debug, Clone)]
pub struct BriefCtx {
    /// Workspace path the validator should inspect.
    pub workspace_path: PathBuf,
    /// Brief identifier (for logs / report attribution).
    pub brief_id: String,
    /// Files changed by the coder vs `base_branch` — populated by the ship
    /// tool from `git diff --name-only`. Empty in stubs/tests.
    pub changed_files: Vec<PathBuf>,
}

/// A single observation produced by a validator — the validators crate's
/// own structured finding. Distinct from `review::ReviewFinding` and the
/// ac-verifier `Finding`. Severity reuses `review::Severity`; validators
/// only ever constructs `Blocker`.
#[derive(Debug, Clone, Serialize)]
pub struct ValidatorFinding {
    pub file: Option<String>,
    pub line: Option<u32>,
    pub severity: Severity,
    pub message: String,
}

/// Outcome of a [`Validator`] run.
#[derive(Debug, Clone, Serialize)]
pub struct ValidatorReport {
    pub validator_name: String,
    pub passed: bool,
    pub findings: Vec<ValidatorFinding>,
}

impl ValidatorReport {
    #[must_use]
    pub fn pass(name: &str) -> Self {
        Self {
            validator_name: name.into(),
            passed: true,
            findings: vec![],
        }
    }

    #[must_use]
    pub fn fail(name: &str, findings: Vec<ValidatorFinding>) -> Self {
        Self {
            validator_name: name.into(),
            passed: false,
            findings,
        }
    }

    /// Append a Blocker [`ValidatorFinding`] carrying `msg` and return self.
    /// Used by the ship binary to surface dispatch / panic errors uniformly
    /// with validator-reported failures.
    #[must_use]
    pub fn with_message(mut self, msg: String) -> Self {
        self.findings.push(ValidatorFinding {
            file: None,
            line: None,
            severity: Severity::Blocker,
            message: msg,
        });
        self
    }
}

#[async_trait]
pub trait Validator: Send + Sync {
    fn name(&self) -> &'static str;
    async fn run(&self, ctx: &BriefCtx) -> anyhow::Result<ValidatorReport>;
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
    use impls::{ARCH_CHECK, CLIPPY_SCOPED, CLIPPY_WORKSPACE, FMT_CHECK, TEST_WORKSPACE};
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
