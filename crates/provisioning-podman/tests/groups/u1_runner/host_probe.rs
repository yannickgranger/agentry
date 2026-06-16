//! `HostRunnerProbe` exec + parse against a real local executable that prints a
//! build-provenance line. `#[ignore]` (like the redis / meili / podman live
//! tests): the workspace `cargo test` compiles it but never execs without the
//! live suite, so plain CI need not assume an exec-capable temp filesystem.
//!
//! Run with: `cargo test -p provisioning-podman --test u1_runner -- --ignored`

use provisioning::{run_u1, CheckOutcome, RunnerProbe, RunnerProvenanceResult};
use provisioning_podman::{run_u1_all, HostRunnerProbe};
use std::fs::{self, File, Permissions};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

/// A unique temp dir for one test, removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("agentry-u1-live-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self(path)
    }

    /// Write `body` to an executable file `name`, returning its absolute path.
    fn script(&self, name: &str, body: &str) -> String {
        let path = self.0.join(name);
        File::create(&path)
            .and_then(|mut f| f.write_all(body.as_bytes()))
            .expect("write script");
        fs::set_permissions(&path, Permissions::from_mode(0o755)).expect("chmod +x");
        path.to_string_lossy().into_owned()
    }

    fn dir(&self) -> &str {
        self.0.to_str().expect("utf-8 temp path")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A runner stub that prints a valid build-provenance JSON line on any args.
const PROV_SCRIPT: &str =
    "#!/bin/sh\necho '{\"sha\":\"livesha\",\"built_at\":\"2026\",\"version\":\"0.1.0\"}'\n";

#[tokio::test]
#[ignore = "execs a real local binary; run in the live suite (exec-capable fs)"]
async fn host_probe_parses_version_provenance() {
    let dir = TempDir::new("parse");
    let runner = dir.script("coder-runner", PROV_SCRIPT);
    let probe = HostRunnerProbe;

    let observed = probe.provenance(&runner).await;
    assert_eq!(
        observed,
        RunnerProvenanceResult::Observed {
            sha: "livesha".to_string()
        }
    );

    let check = run_u1(&probe, &runner, "livesha").await;
    assert_eq!(check.id, "U1");
    assert_eq!(check.outcome, CheckOutcome::Pass);
}

#[tokio::test]
#[ignore = "execs a real local binary; run in the live suite (exec-capable fs)"]
async fn host_probe_nonzero_exit_is_unreadable() {
    let dir = TempDir::new("nonzero");
    let runner = dir.script("bad-runner", "#!/bin/sh\nexit 3\n");
    let probe = HostRunnerProbe;

    assert!(matches!(
        probe.provenance(&runner).await,
        RunnerProvenanceResult::Unreadable { .. }
    ));
}

#[tokio::test]
#[ignore = "execs a real local binary; run in the live suite (exec-capable fs)"]
async fn run_u1_all_over_live_runners_passes_at_basis() {
    let dir = TempDir::new("glob");
    dir.script("coder-runner", PROV_SCRIPT);

    let verdict = run_u1_all(&HostRunnerProbe, dir.dir(), "livesha").await;

    assert_eq!(verdict.checks.len(), 1);
    assert_eq!(verdict.checks[0].id, "U1:coder-runner");
    assert_eq!(verdict.checks[0].outcome, CheckOutcome::Pass);
}
