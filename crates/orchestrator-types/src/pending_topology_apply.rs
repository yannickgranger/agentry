//! The pending-topology-apply marker: a per-project quiescence hold the
//! Captain raises while applying a new topology to a project.
//!
//! Sibling to [`crate::pending_redeploy`]. Where `PendingRedeploy` is a
//! single fleet-wide marker that holds *all* admission, this marker is
//! **per-project**: it parks one project's intake so its in-flight briefs
//! drain (others keep flowing), the Captain applies the new topology data,
//! then releases the hold. The per-project grain reuses the existing
//! `BriefSequencer` per-project semaphore (see
//! `orchestration.md ## BriefSequencer`).
//!
//! Persisted at a per-project state-redis key via the canonical accessor
//! [`pending_topology_apply_key`]. All redis I/O goes through
//! `orchestrator_infra::redis_io::{write,read,clear}_pending_topology_apply`.

use crate::project::ProjectSlug;
use crate::Ts;
use serde::{Deserialize, Serialize};

/// A pending-topology-apply hold older than this is flagged *suspect* at
/// daemon boot: an operator probably applied a topology and forgot to
/// release the hold, leaving the project's intake silently parked.
/// Surfacing the suspicion is the fix — the marker is NEVER auto-deleted
/// (the operator owns the hold lifecycle). Mirrors
/// [`crate::pending_redeploy::PENDING_REDEPLOY_STALE_AFTER_SECONDS`].
pub const PENDING_TOPOLOGY_APPLY_STALE_AFTER_SECONDS: i64 = 6 * 3600;

/// Per-project state-redis key for the pending-topology-apply marker.
///
/// Single canonical accessor — no hand-formatted key literals anywhere
/// outside this function. All callers must delegate here so a namespace
/// shape change propagates automatically (mirrors the `pending_redeploy_key`
/// and `BriefId` key-accessor discipline). The project slug is appended so
/// each project carries an independent hold.
#[must_use]
pub fn pending_topology_apply_key(project: &ProjectSlug) -> String {
    format!("agentry:pending_topology_apply:{project}")
}

/// Per-project state-redis key for the list of briefs **parked** while a
/// [`PendingTopologyApply`] hold is active for that project.
///
/// When the hold is set, the `BriefSequencer` does not admit that project's
/// briefs into the intake chain; it RPUSHes them here (FIFO) so they survive
/// the cursor advance, and drains them back on hold release (others keep
/// flowing). Single canonical accessor — no hand-formatted key literals
/// outside this function, mirroring [`pending_topology_apply_key`].
#[must_use]
pub fn topology_parked_key(project: &ProjectSlug) -> String {
    format!("agentry:pending_topology_apply:{project}:parked")
}

/// Per-project pending-topology-apply marker persisted at
/// [`pending_topology_apply_key`].
///
/// Raised by `provisioning quiesce --reason topology-apply --project P`;
/// cleared by `--release`. While present, the `BriefSequencer` holds
/// admission for project `P` only — its in-flight briefs run to terminal
/// (the drain) so the Captain can apply the new topology data against a
/// quiescent project, then release. A value object: immutable data,
/// equality-by-value (see `orchestration.md ## PendingTopologyApply`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingTopologyApply {
    /// The project whose intake this hold parks.
    pub project: ProjectSlug,
    /// Requesting session identifier (opaque, mirrors `Brief.submitted_by`
    /// and `PendingRedeploy.requesting_session`).
    pub requesting_session: String,
    /// When the hold was raised.
    pub requested_at: Ts,
    /// When the daemon first observed project `P` reaching quiescence (its
    /// in-flight briefs all terminal) while this hold was pending. `None`
    /// until the drain completes; `Some` once persisted — the restart-safe
    /// dedup mark so the daemon does not re-emit the notification after a
    /// restart.
    ///
    /// `skip_serializing_if`: omitted from JSON when `None` for backward
    /// compatibility with marker records written before this field existed.
    /// `default`: an absent field during deserialization yields `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiesced_at: Option<Ts>,
}

impl PendingTopologyApply {
    /// Age of the marker in whole seconds at `now`, measured from
    /// `requested_at`. Saturates at zero for a `requested_at` in the future
    /// (clock skew) so the result is never negative.
    #[must_use]
    pub fn age_seconds(&self, now: Ts) -> i64 {
        (now - self.requested_at).num_seconds().max(0)
    }

    /// Whether the marker is *suspect-stale* at `now` — older than
    /// [`PENDING_TOPOLOGY_APPLY_STALE_AFTER_SECONDS`]. Used by the daemon
    /// boot announce to flag a hold an operator likely forgot. NEVER a
    /// trigger to delete the marker — surfacing the suspicion is the action.
    #[must_use]
    pub fn is_stale(&self, now: Ts) -> bool {
        self.age_seconds(now) > PENDING_TOPOLOGY_APPLY_STALE_AFTER_SECONDS
    }
}
