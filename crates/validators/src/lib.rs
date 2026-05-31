//! Validator pipeline for briefs.
//!
//! Real validator implementations live in [`impls`]. Pipelines whose
//! validators have not yet been implemented dispatch to an empty list
//! rather than silently-passing stubs.

#![forbid(unsafe_code)]

use async_trait::async_trait;
use orchestrator_types::review::Severity;
use serde::Serialize;
use std::path::PathBuf;

pub mod impls;

pub use impls::registry_for;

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
