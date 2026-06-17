//! `run_prelaunch_checks` composition: U1 over the runner glob + the D1
//! instance-lock check, into one verdict. Exercised with fake probes and a temp
//! runner dir — no real exec, flock, or redis.

use async_trait::async_trait;
use provisioning::{CheckOutcome, LockProbe, LockProbeResult, RunnerProbe, RunnerProvenanceResult};
use provisioning_podman::run_prelaunch_checks;
use std::fs::{self, File};
use std::path::PathBuf;

struct FixedProvenance(RunnerProvenanceResult);

#[async_trait]
impl RunnerProbe for FixedProvenance {
    async fn provenance(&self, _runner: &str) -> RunnerProvenanceResult {
        self.0.clone()
    }
}

struct FixedLock(LockProbeResult);

#[async_trait]
impl LockProbe for FixedLock {
    async fn try_acquire(&self, _state_dir: &str) -> LockProbeResult {
        self.0.clone()
    }
}

/// A temp dir holding one `*-runner` file, removed on drop — so the U1 glob finds a
/// runner (its content is irrelevant; the probe is faked).
struct TempRunnerDir(PathBuf);

impl TempRunnerDir {
    fn new(tag: &str, runner: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("agentry-prelaunch-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        File::create(path.join(runner)).expect("create runner file");
        Self(path)
    }

    fn dir(&self) -> &str {
        self.0.to_str().expect("utf-8 temp path")
    }
}

impl Drop for TempRunnerDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn composes_u1_glob_and_d1_lock() {
    let dir = TempRunnerDir::new("ok", "coder-runner");
    let runner = FixedProvenance(RunnerProvenanceResult::Observed {
        sha: "deadbeef".to_string(),
    });
    let lock = FixedLock(LockProbeResult::Free);

    let verdict =
        run_prelaunch_checks(&runner, &lock, "deadbeef", dir.dir(), "/ignored/state").await;

    // U1 over the glob (one runner) + the D1 lock check, all present and passing.
    assert!(verdict.checks.iter().any(|c| c.id == "U1:coder-runner"));
    assert!(verdict.checks.iter().any(|c| c.id == "D1"));
    assert!(matches!(verdict.outcome(), CheckOutcome::Pass));
}

#[tokio::test]
async fn a_held_lock_fails_the_prelaunch_verdict() {
    let dir = TempRunnerDir::new("held", "coder-runner");
    let runner = FixedProvenance(RunnerProvenanceResult::Observed {
        sha: "deadbeef".to_string(),
    });
    let lock = FixedLock(LockProbeResult::Held { holder: Some(999) });

    let verdict =
        run_prelaunch_checks(&runner, &lock, "deadbeef", dir.dir(), "/ignored/state").await;

    let d1 = verdict
        .checks
        .iter()
        .find(|c| c.id == "D1")
        .expect("D1 check present");
    assert!(matches!(d1.outcome, CheckOutcome::Fail { .. }));
    assert!(matches!(verdict.outcome(), CheckOutcome::Fail { .. }));
}
