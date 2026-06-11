//! Per-runner build provenance. Slice B of EPIC #635.
//!
//! The build.rs that embeds AGENTRY_GIT_SHA / AGENTRY_BUILD_TS lives in
//! THIS crate's root (crates/agentry-role-runtime/build.rs). Placement
//! is LOAD-BEARING: cargo:rustc-env directives only apply to the build
//! script's own crate, so option_env!() below must live in the same
//! crate as the build.rs. Moving build.rs without moving option_env!
//! (or vice versa) silently degrades sha+built_at to "unknown".
//!
//! Distinct from orchestrator_types::BuildProvenance — that record
//! identifies the DAEMON's build (orchestratord binary). This record
//! identifies a ROLE-RUNNER's build. Slice C compares the two: a
//! runner whose embedded sha differs from the daemon's marker SHA is
//! refused at spawn time.

use serde::{Deserialize, Serialize};

/// Typed record of a role-runner binary's build provenance.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunnerBuildProvenance {
    pub sha: String,
    pub built_at: String,
    pub version: String,
}

impl RunnerBuildProvenance {
    #[must_use]
    pub fn current() -> Self {
        Self {
            sha: option_env!("AGENTRY_GIT_SHA")
                .unwrap_or("unknown")
                .to_string(),
            built_at: option_env!("AGENTRY_BUILD_TS")
                .unwrap_or("unknown")
                .to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
        }
    }
}

/// If argv[1] == "--version", print the runner's RunnerBuildProvenance
/// as a single JSON line to stdout and return true. Caller exits with
/// Ok(()) when this returns true — `--version` must be a fast, side-
/// effect-free pre-check (no Redis connect, no podman, no filesystem
/// writes). Returning false means normal role execution should proceed.
///
/// Slice C (EPIC #635) execs `<runner-binary> --version` from the
/// daemon's spawner before spawning a container. The JSON output is the
/// contract — keep it stable across runner binaries.
#[must_use]
pub fn handle_version_flag() -> bool {
    if std::env::args().nth(1).as_deref() == Some("--version") {
        let provenance = RunnerBuildProvenance::current();
        // RunnerBuildProvenance carries only String fields, so
        // serde_json::to_string is infallible by construction. The
        // unwrap_or_else fallback is unreachable in practice; it keeps the
        // --version path panic-free without a stderr diagnostic (which would
        // require a named-file exclusion in the no-eprintln-in-lib fence in
        // scripts/arch-check.sh).
        let json = serde_json::to_string(&provenance).unwrap_or_else(|_| {
            r#"{"sha":"unknown","built_at":"unknown","version":"unknown"}"#.to_string()
        });
        println!("{json}");
        true
    } else {
        false
    }
}
