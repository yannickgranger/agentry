//! `run_u1_all` glob + aggregate + the #713 empty-glob guard, exercised with a
//! fixed (fake) `RunnerProbe` over a temp directory of `*-runner` files — NO real
//! exec, so it runs anywhere. The real exec + parse path is covered by the
//! #[ignore]'d `host_probe` live test. See specs/concepts/provisioning.md.

use async_trait::async_trait;
use provisioning::{CheckOutcome, RunnerProbe, RunnerProvenanceResult};
use provisioning_podman::run_u1_all;
use std::fs::{self, File};
use std::path::PathBuf;

/// A fake that reports the same provenance for every runner path.
struct FixedProvenance(RunnerProvenanceResult);

#[async_trait]
impl RunnerProbe for FixedProvenance {
    async fn provenance(&self, _runner: &str) -> RunnerProvenanceResult {
        self.0.clone()
    }
}

/// A unique temp dir for one test, removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!("agentry-u1-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self(path)
    }

    fn path(&self) -> &str {
        self.0.to_str().expect("utf-8 temp path")
    }

    fn touch(&self, name: &str) {
        File::create(self.0.join(name)).expect("touch file");
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn observed(sha: &str) -> FixedProvenance {
    FixedProvenance(RunnerProvenanceResult::Observed {
        sha: sha.to_string(),
    })
}

#[tokio::test]
async fn one_check_per_runner_labelled_by_name() {
    let dir = TempDir::new("per-runner");
    dir.touch("coder_claude-runner");
    dir.touch("reviewer_mechanical-runner");
    dir.touch("not-a-binary.txt"); // ignored: no -runner suffix

    let verdict = run_u1_all(&observed("basis-sha"), dir.path(), "basis-sha").await;

    let ids: Vec<&str> = verdict.checks.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(
        ids,
        vec!["U1:coder_claude-runner", "U1:reviewer_mechanical-runner"],
        "one labelled check per *-runner, sorted, non-runner ignored"
    );
    assert!(
        verdict
            .checks
            .iter()
            .all(|c| c.outcome == CheckOutcome::Pass),
        "every runner is at the basis"
    );
}

#[tokio::test]
async fn empty_dir_fails_not_silently_passes() {
    let dir = TempDir::new("empty");

    let verdict = run_u1_all(&observed("x"), dir.path(), "x").await;

    assert_eq!(verdict.checks.len(), 1);
    assert_eq!(verdict.checks[0].id, "U1");
    assert!(
        matches!(verdict.checks[0].outcome, CheckOutcome::Fail { .. }),
        "an empty runner glob is the #713 Fail, never a silent pass"
    );
}

#[tokio::test]
async fn missing_dir_fails() {
    let missing = std::env::temp_dir().join(format!("agentry-u1-absent-{}", std::process::id()));
    let missing = missing.to_str().expect("utf-8 path");

    let verdict = run_u1_all(&observed("x"), missing, "x").await;

    assert_eq!(verdict.checks.len(), 1);
    assert_eq!(verdict.checks[0].id, "U1");
    assert!(matches!(
        verdict.checks[0].outcome,
        CheckOutcome::Fail { .. }
    ));
}
