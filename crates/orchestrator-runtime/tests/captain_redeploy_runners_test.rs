//! Integration test for `captain redeploy --target runners` (#713).
//!
//! The redeploy ceremony's old runner-install step hand-listed two of the
//! fourteen runner binaries, leaving the rest at a stale SHA and triggering
//! `ContainerSHAStaleness` spawn refusals. The fix installs ALL runners via
//! `cargo install --bins` (cargo enumerates every `[[bin]]` — drift-proof) and
//! verifies their embedded SHAs. This test pins the CLI wiring: the `runners`
//! target must invoke `cargo install --bins` against the runner crate, and
//! `--dry-run` must stop before mutating `~/.local/bin`.

use std::process::Command;

/// `--dry-run` prints the install command but installs nothing — so a stale
/// install list can never silently regress to `--bin X --bin Y`.
#[test]
fn redeploy_runners_dry_run_emits_cargo_install_bins_and_skips_install() {
    let out = Command::new(env!("CARGO_BIN_EXE_captain"))
        .args(["redeploy", "--target", "runners", "--dry-run"])
        .output()
        .expect("run captain redeploy");
    assert!(
        out.status.success(),
        "captain redeploy --dry-run should succeed; stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    // Drift-proof source of truth: --bins (NOT a hand-listed --bin set).
    assert!(
        stderr.contains("cargo install --path crates/agentry-role-runtime --bins"),
        "runners target must install ALL bins via --bins; stderr:\n{stderr}"
    );
    // Dry-run must not have run the install or the verify.
    assert!(
        stderr.contains("dry-run; skipping runner install"),
        "dry-run must skip the actual install; stderr:\n{stderr}"
    );
}

/// `--target all` must include `runners` so a full redeploy installs every
/// runner — the regression that #713 fixed (full redeploy left runners stale).
#[test]
fn redeploy_all_dry_run_includes_runners() {
    let out = Command::new(env!("CARGO_BIN_EXE_captain"))
        .args(["redeploy", "--target", "all", "--dry-run"])
        .output()
        .expect("run captain redeploy");
    assert!(
        out.status.success(),
        "captain redeploy all --dry-run failed"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("--bins"),
        "`all` must include the runners target (cargo install --bins); stderr:\n{stderr}"
    );
}
