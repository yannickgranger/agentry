//! Build script for agentry-role-runtime — embeds AGENTRY_GIT_SHA and
//! AGENTRY_BUILD_TS via `cargo:rustc-env=` so `option_env!()` in
//! `src/build_provenance.rs` resolves at compile time.
//!
//! `AGENTRY_BUILD_TS` is the committer timestamp of the embedded SHA
//! (`git show -s --format=%ct`), NOT wall-clock compile time. This is
//! load-bearing for sccache: a given SHA must compile to a byte-identical
//! binary so the cache hits across fresh worktrees / containers / CI runs
//! of the same commit. A wall-clock timestamp busts the cache on every
//! build while carrying no decision value — the SHA fence (EPIC #635)
//! compares `sha`, never `built_at`. See specs/concepts/build_provenance.md.
//!
//! This MUST live in agentry-role-runtime (the same crate as the
//! `option_env!()` call): `cargo:rustc-env=` directives scope to the
//! build script's own crate and do not propagate to dependents. Slice B
//! of EPIC #635 mirrors the Slice A pattern from orchestrator-types.

use std::process::Command;

fn main() {
    let sha = std::env::var("GITHUB_SHA")
        .ok()
        .or_else(|| std::env::var("CI_COMMIT_SHA").ok())
        .or_else(|| {
            Command::new("git")
                .args(["rev-parse", "HEAD"])
                .output()
                .ok()
                .and_then(|o| {
                    if o.status.success() {
                        Some(String::from_utf8_lossy(&o.stdout).trim().to_string())
                    } else {
                        None
                    }
                })
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_string());
    println!("cargo:rustc-env=AGENTRY_GIT_SHA={sha}");

    // Committer timestamp of the embedded SHA — deterministic per commit,
    // so the same SHA yields a byte-identical binary (sccache stability).
    // Falls back to "unknown" when git is unavailable, mirroring `sha`.
    let ts = Command::new("git")
        .args(["show", "-s", "--format=%ct", &sha])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .trim()
                .parse::<u64>()
                .ok()
        })
        .map(iso8601_utc)
        .unwrap_or_else(|| "unknown".to_string());
    println!("cargo:rustc-env=AGENTRY_BUILD_TS={ts}");

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../.git/HEAD");
    println!("cargo:rerun-if-changed=../../.git/refs/heads");
    println!("cargo:rerun-if-changed=../../.git/packed-refs");
}

/// Convert unix epoch seconds to ISO-8601 UTC (e.g. `2026-05-18T00:42:00Z`)
/// via manual civil-date conversion. No chrono dep, no `date -u` subprocess.
fn iso8601_utc(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let secs_of_day = secs % 86_400;
    let hour = secs_of_day / 3600;
    let min = (secs_of_day % 3600) / 60;
    let sec = secs_of_day % 60;
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}Z")
}

/// Howard Hinnant's days-from-civil inverse: given days since 1970-01-01
/// (Unix epoch), return (year, month [1..12], day [1..31]).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}
