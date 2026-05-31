use std::fs;
use std::path::PathBuf;
use std::process::Command;

/// Verifies the arch-check.sh ci-watcher seed ↔ constant fence catches
/// a manufactured drift (issue #1053).
///
/// Two-part structure:
/// 1. Structural: arch-check.sh contains the jq fence and the drift diagnostic.
/// 2. Behavioral: a minimal script mirroring the jq invocation exits non-zero
///    against a seed with the wrong name and emits the expected diagnostic.
///
/// Named `ci_watcher_seed_drift_smoke_runs_clean` per the bootstrap convention:
/// `<scaffold>_runs_clean` = the fence behavior is preserved.
#[test]
fn ci_watcher_seed_drift_smoke_runs_clean() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root from CARGO_MANIFEST_DIR");

    // Part 1 — structural: scripts/arch-check.sh must contain the jq fence.
    let arch_check_path = workspace_root.join("scripts/arch-check.sh");
    let arch_check_src = fs::read_to_string(&arch_check_path)
        .unwrap_or_else(|e| panic!("read {}: {e}", arch_check_path.display()));
    assert!(
        arch_check_src.contains(r#".name == "ci-watcher-agentry""#),
        "scripts/arch-check.sh must contain the jq seed-name fence (issue #1053)"
    );
    assert!(
        arch_check_src.contains(
            "seed/roles/ci-watcher-agentry-v1.json .name field diverged from CI_WATCHER_NODE_NAME"
        ),
        "scripts/arch-check.sh must contain the drift diagnostic substring (issue #1053)"
    );

    // Part 2 — behavioral: the jq fence exits non-zero against a drift seed.
    //
    // arch-check.sh begins with `cd $(git rev-parse --show-toplevel)`, so it
    // cannot be run against a temp tree. Instead we run a minimal script
    // containing only the jq invocation, mirroring the exact command in
    // arch-check.sh so the behavioral proof covers the actual fence line.
    let tmp = tempfile::tempdir().expect("create tempdir");
    let seed_roles = tmp.path().join("seed").join("roles");
    fs::create_dir_all(&seed_roles).expect("create seed/roles dirs");
    fs::write(
        seed_roles.join("ci-watcher-agentry-v1.json"),
        r#"{"name":"manufactured-drift-name"}"#,
    )
    .expect("write drift seed");

    let fence_script = tmp.path().join("fence.sh");
    fs::write(
        &fence_script,
        concat!(
            "#!/usr/bin/env bash\nset -euo pipefail\n",
            "jq -e '.name == \"ci-watcher-agentry\"'",
            " seed/roles/ci-watcher-agentry-v1.json > /dev/null",
            " || { echo \"arch-check: seed/roles/ci-watcher-agentry-v1.json",
            " .name field diverged from CI_WATCHER_NODE_NAME constant in",
            " fsm_merge_status.rs \u{2014} rename one and both must move in lockstep,",
            " see issue #1053\"; exit 1; }\n",
        ),
    )
    .expect("write fence.sh");

    let out = Command::new("bash")
        .arg(&fence_script)
        .current_dir(tmp.path())
        .output()
        .expect("spawn fence.sh");

    assert!(
        !out.status.success(),
        "expected non-zero exit for drift seed, got status={:?}\nstdout={}\nstderr={}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains(
            "seed/roles/ci-watcher-agentry-v1.json .name field diverged from CI_WATCHER_NODE_NAME"
        ),
        "stdout must contain the drift diagnostic, got stdout={stdout:?}\nstderr={:?}",
        String::from_utf8_lossy(&out.stderr),
    );
}
