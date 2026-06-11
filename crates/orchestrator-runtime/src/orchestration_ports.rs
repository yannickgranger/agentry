//! Ports for the `orchestration` bounded context.
//!
//! See `specs/concepts/orchestration.md` for the conceptual surface.
//! This module declares the port traits that the daemon's DOL
//! (dispatch-on-landing) reducer consumes; the production
//! `RedisDolAdapter` lives in `crate::lifecycle_redis`.
//!
//! RFC v4 step 7 council CP-1 + CP-2: per ISP, the dispatch-on-landing
//! responsibilities split into two traits — one for emitting the meta
//! verdict (with an idempotent guard surface) and one for recording
//! child + verifier verdicts into the meta-brief's accumulated state.
//! Splitting them is cheap (one impl on the production adapter
//! satisfies both) and lets future test doubles target only the
//! interface they need.
//!
//! RFC v4 post-review-post-review pass P4a-redux (council 3-1 RATIFY,
//! 2026-05-25): trait method return types are `Result<T, DolError>` —
//! a local enum collocated with the traits per CCP, matching the
//! `lifecycle_ports.rs ::EventSourceError` precedent and the
//! `brief_state_stream.md ## EventSourceError` spec H2 pattern. The
//! prior shape returned `orchestrator_infra::Result<T>` (an
//! infra-layer alias), which was a Dependency Rule violation flagged
//! CRITICAL by the post-review adversarial sub-agent sweep.

use async_trait::async_trait;
use orchestrator_types::{Brief, BriefId, Profile, Verdict};
use thiserror::Error;

/// Outcome of the atomic SETNX-then-XADD that gates and performs the
/// meta verdict emission. Returned by `DolEmitPort::try_emit_meta_verdict`.
///
/// `FirstClaim { verdict_stream_id }` means this caller won the atomic
/// claim AND the meta verdict was atomically emitted to
/// `agentry:verdicts` in the same Redis EVAL invocation; the carried
/// `verdict_stream_id` is the new XADD entry id. `AlreadyClaimed`
/// means a sibling caller already won the claim (concurrent
/// terminal-handlers for the same meta-brief, or a stale re-entry
/// post-cleanup); the caller MUST treat the meta verdict as already
/// emitted and skip onward. The discriminant carries ubiquitous
/// language — `bool` would lose the "which arm did what" distinction
/// that operators rely on when debugging idempotency incidents.
///
/// `Copy` is dropped because `FirstClaim` carries a `String`. The
/// payload is read once at the caller (logged in the success trace)
/// and dropped; cloning is unnecessary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmitGuardOutcome {
    /// This caller atomically won the claim AND emitted the meta
    /// verdict to `agentry:verdicts` in the same EVAL invocation.
    /// `verdict_stream_id` is the XADD entry id of the new verdict
    /// stream entry (suitable for tracing and audit cross-reference).
    FirstClaim {
        /// XADD stream entry id returned by Redis (`<ms>-<seq>` shape).
        verdict_stream_id: String,
    },
    /// A sibling caller already won the claim; the meta verdict has
    /// already been (or is being) emitted by another path.
    AlreadyClaimed,
}

/// Error surface returned by [`DolEmitPort`] and [`DolRecordPort`]
/// trait methods. See `specs/concepts/orchestration.md ## DolError`
/// for the conceptual surface.
///
/// Two variants: `Backend` for Redis (or infra-helper) failures,
/// `Encode` for `Verdict` JSON serialisation failures inside the
/// record-side methods. Collocated with the traits per CCP. The DOL
/// reducer caller in `crate::dispatch_on_landing` converts `DolError`
/// back to [`orchestrator_infra::Error`] at the call boundary via
/// [`dol_to_infra`] — the orphan rule blocks a direct
/// `impl From<DolError> for orchestrator_infra::Error` from living in
/// either crate without inducing a circular dep, so a boundary helper
/// carries the conversion.
#[derive(Debug, Error)]
pub enum DolError {
    /// Underlying backend (Redis or infra-helper) failure bubbled up.
    #[error("dol backend: {0}")]
    Backend(String),
    /// `Verdict` JSON serialisation failure inside a record-side method.
    #[error("dol encode: {0}")]
    Encode(String),
}

impl From<redis::RedisError> for DolError {
    fn from(e: redis::RedisError) -> Self {
        DolError::Backend(e.to_string())
    }
}

impl From<serde_json::Error> for DolError {
    fn from(e: serde_json::Error) -> Self {
        DolError::Encode(e.to_string())
    }
}

impl From<orchestrator_infra::Error> for DolError {
    fn from(e: orchestrator_infra::Error) -> Self {
        match e {
            orchestrator_infra::Error::Json(je) => DolError::Encode(je.to_string()),
            other => DolError::Backend(other.to_string()),
        }
    }
}

/// Convert a [`DolError`] to [`orchestrator_infra::Error`] at the
/// composition boundary. Required because the orphan rule blocks a
/// direct `impl From<DolError> for orchestrator_infra::Error` from
/// living in either crate without inducing a circular dep. DOL
/// reducer call sites in `crate::dispatch_on_landing` use
/// `.map_err(dol_to_infra)?` to propagate into their
/// `orchestrator_infra::Result<T>` return type.
pub(crate) fn dol_to_infra(e: DolError) -> orchestrator_infra::Error {
    orchestrator_infra::Error::Config(format!("{e}"))
}

/// The forge read port the brief-execution driver depends on.
///
/// Carries as a trait-object on [`crate::daemon::DaemonAdapters`] so the
/// daemon library never names a concrete HTTP transport. The one operation
/// today is the brief-profile fetch: given a brief and the loaded `Config`,
/// resolve the brief's `target_repo` and fetch that repo's
/// `.agentry/profile.toml`, returning the parsed [`Profile`] (or `None`
/// when the repo declares none / the target is unresolved).
///
/// `ForgePort` is the missing sibling of the bundle's other injected ports
/// (`Executor`, `BriefInventory`, `ReaperSink`): each is a trait-object so
/// the composition root (`bin/orchestratord.rs`) owns adapter construction
/// and the daemon library stays free of concrete adapter types.
///
/// See `specs/concepts/orchestration.md ## ForgePort`.
#[async_trait]
pub trait ForgePort: Send + Sync {
    /// Resolve and fetch `.agentry/profile.toml` for the brief's
    /// `target_repo`. Returns `None` when the repo declares no profile,
    /// the target is unresolved, or forge credentials are absent.
    /// Fetch errors are non-fatal: the caller downgrades to role defaults.
    async fn fetch_brief_profile(
        &self,
        brief: &Brief,
        cfg: &orchestrator_infra::Config,
    ) -> Option<Profile>;
}

/// Port for the emit-side of dispatch-on-landing. Owns the atomic
/// claim+XADD that emits the meta verdict + the cleanup of helper
/// keys.
#[async_trait]
pub trait DolEmitPort: Send + Sync {
    /// Atomically claim the meta-verdict emission and XADD the verdict
    /// to `agentry:verdicts` in a single Redis EVAL invocation. The
    /// claim marker (24h TTL) and the verdict XADD either both land
    /// or neither does. Returns `FirstClaim { verdict_stream_id }`
    /// exactly once per `meta_id` per 24h retention window; subsequent
    /// calls within the window return `AlreadyClaimed`.
    ///
    /// Atomicity rationale (resolves the inherited SETNX-then-XADD
    /// race tracked by #1038): the pre-1038 shape ran SETNX as a
    /// distinct round-trip from the verdict XADD, leaving a window
    /// where a daemon crash between the two could persist the guard
    /// without ever emitting the verdict — losing the meta-verdict
    /// silently and blocking the 24h TTL window from re-emission. The
    /// EVAL-backed atomic form closes that window.
    async fn try_emit_meta_verdict(
        &mut self,
        meta_id: &str,
        verdict: &Verdict,
    ) -> Result<EmitGuardOutcome, DolError>;

    /// Delete the per-meta helper keys (children_verdicts,
    /// children_pending, verifier_pending, verifier_verdict). Called
    /// AFTER a successful `try_emit_meta_verdict` returning
    /// `FirstClaim`. The claim marker is NOT cleaned up — its 24h TTL
    /// is its retention.
    async fn cleanup_meta_keys(&mut self, meta_id: &str) -> Result<(), DolError>;
}

/// Port for the record-side of dispatch-on-landing. Owns the writes
/// into the meta-brief's accumulated state (children verdicts +
/// verifier verdict + the pending counters).
#[async_trait]
pub trait DolRecordPort: Send + Sync {
    /// Record a child brief's terminal verdict against its meta. SREM
    /// the brief id from `children_pending`; if the removal count is
    /// zero the brief was never a registered child — record nothing and
    /// return `None`. When the removal succeeds (count > 0), RPUSH the
    /// verdict JSON onto `children_verdicts` and return `Some(pending)`
    /// — the remaining pending count — so the caller can decide whether
    /// to advance to `on_all_children_resolved`. The removal-count
    /// discrimination is atomic by construction: SREM reports its own
    /// removal count with no separate pre-check needed.
    async fn record_child_verdict(
        &mut self,
        meta_id: &str,
        brief_id: &BriefId,
        verdict: &Verdict,
    ) -> Result<Option<i64>, DolError>;

    /// Record a verifier brief's terminal verdict against the meta it
    /// verifies: SET `verifier_verdict` + DEL `verifier_pending`.
    /// Caller then invokes the compose path.
    async fn record_verifier_verdict(
        &mut self,
        meta_id: &str,
        verdict: &Verdict,
    ) -> Result<(), DolError>;
}
