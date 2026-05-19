//! Build script for agentry-role-runtime — embeds AGENTRY_GIT_SHA and
//! AGENTRY_BUILD_TS via `cargo:rustc-env=` so `option_env!()` in
//! `src/build_provenance.rs` resolves at compile time.
//!
//! This MUST live in agentry-role-runtime (the same crate as the
//! `option_env!()` call): `cargo:rustc-env=` directives scope to the
//! build script's own crate and do not propagate to dependents. Slice B
//! of EPIC #635 mirrors the Slice A pattern from orchestrator-types.

use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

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

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| iso8601_utc(d.as_secs()))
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
