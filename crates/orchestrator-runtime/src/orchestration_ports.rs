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
use orchestrator_types::{BriefId, Verdict};
use thiserror::Error;

/// Outcome of the SETNX-style idempotency guard that gates the meta
/// verdict's XADD. Returned by `DolEmitPort::try_claim_emit`.
///
/// `FirstClaim` means this caller won the atomic claim and MUST emit
/// the verdict. `AlreadyClaimed` means a sibling caller already won
/// (concurrent terminal-handlers for the same meta-brief, or a stale
/// re-entry post-cleanup); the caller MUST treat the meta verdict as
/// already emitted and skip the XADD. The discriminant carries
/// ubiquitous language — `bool` would lose the "which arm did what"
/// distinction that operators rely on when debugging idempotency
/// incidents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmitGuardOutcome {
    /// This caller atomically won the claim and is the authoritative
    /// emitter of the meta verdict.
    FirstClaim,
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

/// Port for the emit-side of dispatch-on-landing. Owns the meta
/// verdict's atomic claim + XADD + the cleanup of the helper keys
/// that backed the per-brief accumulated state.
#[async_trait]
pub trait DolEmitPort: Send + Sync {
    /// Attempt the atomic claim that gates meta verdict emission.
    /// Returns `EmitGuardOutcome::FirstClaim` exactly once per
    /// `meta_id` per 24h retention window; subsequent calls within
    /// the window return `EmitGuardOutcome::AlreadyClaimed`.
    async fn try_claim_emit(&mut self, meta_id: &str) -> Result<EmitGuardOutcome, DolError>;

    /// Emit the composed meta verdict to `agentry:verdicts`. MUST be
    /// preceded by a successful `try_claim_emit` returning
    /// `FirstClaim` — calling this without a winning claim risks
    /// double-emit.
    async fn emit_meta_verdict(&mut self, verdict: &Verdict) -> Result<String, DolError>;

    /// Delete the per-meta helper keys (children_verdicts,
    /// children_pending, verifier_pending, verifier_verdict). Called
    /// AFTER a successful `emit_meta_verdict`. The claim marker is
    /// NOT cleaned up — its 24h TTL is its retention.
    async fn cleanup_meta_keys(&mut self, meta_id: &str) -> Result<(), DolError>;
}

/// Port for the record-side of dispatch-on-landing. Owns the writes
/// into the meta-brief's accumulated state (children verdicts +
/// verifier verdict + the pending counters).
#[async_trait]
pub trait DolRecordPort: Send + Sync {
    /// Record a child brief's terminal verdict against its meta:
    /// SREM the brief id from `children_pending` and RPUSH the
    /// verdict JSON onto `children_verdicts`. Returns the remaining
    /// pending count after the SREM so the caller can decide whether
    /// to advance to `on_all_children_resolved`.
    async fn record_child_verdict(
        &mut self,
        meta_id: &str,
        brief_id: &BriefId,
        verdict: &Verdict,
    ) -> Result<i64, DolError>;

    /// Record a verifier brief's terminal verdict against the meta it
    /// verifies: SET `verifier_verdict` + DEL `verifier_pending`.
    /// Caller then invokes the compose path.
    async fn record_verifier_verdict(
        &mut self,
        meta_id: &str,
        verdict: &Verdict,
    ) -> Result<(), DolError>;
}
