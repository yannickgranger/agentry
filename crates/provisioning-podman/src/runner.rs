//! The host-side U1 check: read each deployed `*-runner` binary's embedded build
//! provenance and compare its SHA against the deploy basis. [`HostRunnerProbe`]
//! execs `<runner> --version` and parses the `BuildProvenance` JSON the runner
//! prints; [`run_u1_all`] enumerates the runner glob, runs U1 per binary, and —
//! the #713 guard — fails on an empty glob rather than silently passing. The
//! engine owns the per-runner rule (`run_u1` / `RunnerProvenanceResult::evaluate`);
//! this adapter owns the I/O (the exec + parse) and the glob enumeration. See
//! `specs/concepts/provisioning.md ## HostRunnerProbe`.

use async_trait::async_trait;
use orchestrator_types::BuildProvenance;
use provisioning::{
    run_u1, CheckOutcome, ProvisionCheck, ProvisionVerdict, RunnerProbe, RunnerProvenanceResult,
};
use tokio::process::Command;

/// The name suffix every role-runner binary carries (e.g. `coder_claude-runner`).
const RUNNER_SUFFIX: &str = "-runner";

/// The host-side implementation of [`RunnerProbe`]: it execs `<runner> --version`,
/// parses the single JSON line into `orchestrator-types`' [`BuildProvenance`], and
/// reports the embedded SHA. A non-zero / empty / unparseable `--version` is
/// `Unreadable`. Stateless — `--version` is a fast, side-effect-free pre-check.
///
/// See `specs/concepts/provisioning.md ## HostRunnerProbe`.
#[derive(Clone, Copy, Debug, Default)]
pub struct HostRunnerProbe;

#[async_trait]
impl RunnerProbe for HostRunnerProbe {
    async fn provenance(&self, runner: &str) -> RunnerProvenanceResult {
        let output = match Command::new(runner).arg("--version").output().await {
            Ok(output) => output,
            Err(err) => {
                return RunnerProvenanceResult::Unreadable {
                    detail: format!("exec {runner} --version: {err}"),
                };
            }
        };
        if !output.status.success() || output.stdout.is_empty() {
            return RunnerProvenanceResult::Unreadable {
                detail: format!(
                    "{runner} --version exited {:?} with {} bytes of stdout",
                    output.status.code(),
                    output.stdout.len()
                ),
            };
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        match serde_json::from_str::<BuildProvenance>(stdout.trim()) {
            Ok(prov) => RunnerProvenanceResult::Observed { sha: prov.sha },
            Err(err) => RunnerProvenanceResult::Unreadable {
                detail: format!("parse {runner} --version as BuildProvenance: {err}"),
            },
        }
    }
}

/// Run U1 across every `*-runner` binary in `runner_dir`, comparing each one's
/// embedded SHA against the deploy `basis`, into a `ProvisionVerdict`. Each check
/// is labelled `U1:{binary-name}`.
///
/// The **#713 guard**: an empty glob — `runner_dir` absent / unreadable, or
/// holding no `*-runner` binary — is a single `Fail` check labelled `U1`, never a
/// silent pass: a redeploy that staged zero runners must abort, not green.
pub async fn run_u1_all(
    probe: &dyn RunnerProbe,
    runner_dir: &str,
    basis: &str,
) -> ProvisionVerdict {
    let runners = match enumerate_runners(runner_dir) {
        Ok(runners) => runners,
        Err(detail) => return empty_glob_fail(detail),
    };
    if runners.is_empty() {
        return empty_glob_fail(format!("no *-runner binaries found in {runner_dir}"));
    }
    let mut checks = Vec::with_capacity(runners.len());
    for (name, path) in runners {
        let mut check = run_u1(probe, &path, basis).await;
        check.id = format!("U1:{name}");
        checks.push(check);
    }
    ProvisionVerdict { checks }
}

/// The `(name, path)` of every `*-runner` file in `runner_dir`, sorted by name for
/// a deterministic verdict order. An unreadable directory is an `Err`.
fn enumerate_runners(runner_dir: &str) -> Result<Vec<(String, String)>, String> {
    let entries = std::fs::read_dir(runner_dir)
        .map_err(|err| format!("read runner dir {runner_dir}: {err}"))?;
    let mut runners = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(RUNNER_SUFFIX) && entry.path().is_file() {
            runners.push((name, entry.path().to_string_lossy().into_owned()));
        }
    }
    runners.sort();
    Ok(runners)
}

/// A one-check `Fail` verdict labelled `U1` — the #713 empty-glob guard.
fn empty_glob_fail(detail: String) -> ProvisionVerdict {
    ProvisionVerdict {
        checks: vec![ProvisionCheck {
            id: "U1".to_string(),
            outcome: CheckOutcome::Fail {
                expected: "at least one *-runner binary staged".to_string(),
                actual: detail,
            },
        }],
    }
}
