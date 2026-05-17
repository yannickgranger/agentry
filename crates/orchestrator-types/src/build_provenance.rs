//! Build provenance — the typed record the daemon writes to Redis at
//! startup, consumed by Slice C of EPIC #635 (dispatcher refusal on SHA
//! mismatch). See specs/concepts/build_provenance.md.
//!
//! The build.rs that embeds AGENTRY_GIT_SHA / AGENTRY_BUILD_TS lives
//! in this crate's root (crates/orchestrator-types/build.rs). This
//! placement is LOAD-BEARING: cargo:rustc-env directives only apply to
//! the build script's own crate, so option_env!() below must live in
//! the same crate as the build.rs. Moving build.rs without moving
//! option_env!() (or vice versa) silently degrades sha+built_at to
//! "unknown".

use serde::{Deserialize, Serialize};

pub const MARKER_KEY: &str = "agentry:daemon:build_provenance";

/// Typed record carrying the daemon's build provenance. Written to
/// `MARKER_KEY` at daemon startup; survives daemon swaps. Cardinality-1
/// per daemon process.
///
/// INVARIANTS (locked in at the daemon write site in orchestratord.rs):
///   - Written BEFORE `daemon::run` enters its brief intake loop (placement)
///   - Atomic SET (Redis `SET` is atomic, cardinality-1)
///   - In-process `await?` ordering (timing/ordering guarantee)
///   - SET failure aborts daemon startup via `?` propagation
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildProvenance {
    pub sha: String,
    pub built_at: String,
    pub version: String,
}

impl BuildProvenance {
    /// Construct from compile-time-embedded env vars set by THIS
    /// crate's build.rs (crates/orchestrator-types/build.rs). The build
    /// script + option_env!() pair lives in the same crate by design;
    /// see the module doc-comment for why moving them apart silently
    /// breaks the marker.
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
