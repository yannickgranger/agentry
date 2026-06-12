//! The pending-redeploy marker: fleet-level aggregation of per-brief
//! redeploy requests into a single pending obligation.
//!
//! Persisted at a single well-known state-redis key via the canonical
//! accessor `pending_redeploy_key()`. All redis I/O goes through
//! `orchestrator_infra::redis_io::{write,read,clear}_pending_redeploy`.

use crate::brief::RedeployTarget;
use crate::Ts;
use serde::{Deserialize, Serialize};

/// A pending-redeploy admission hold older than this is flagged *suspect* at
/// daemon boot (#1969): an operator probably forgot to run `just redeploy` or
/// to cancel the hold, and the intake loop has been silently parked. Surfacing
/// the suspicion is the fix — the marker is NEVER auto-deleted (the operator
/// owns the hold lifecycle).
pub const PENDING_REDEPLOY_STALE_AFTER_SECONDS: i64 = 6 * 3600;

/// Well-known state-redis key for the pending-redeploy marker.
///
/// Single canonical accessor — no hand-formatted key literals anywhere
/// outside this function. All callers must delegate here so a namespace
/// shape change propagates automatically (mirrors the `BriefId` key
/// accessor discipline in `briefing.md ## BriefId`).
#[must_use]
pub fn pending_redeploy_key() -> &'static str {
    "agentry:pending_redeploy"
}

/// Pending-redeploy marker persisted at a single well-known state-redis key.
///
/// Carries the fleet-level aggregation of per-brief redeploy obligations
/// into one pending commitment. The per-brief `Brief.redeploy_required`
/// field is data only; this marker is the fleet-level decision that a
/// redeploy is owed (see `briefing.md ## PendingRedeploy`).
///
/// Created by `captain pending-redeploy request`; cleared on redeploy
/// completion or `captain pending-redeploy cancel`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PendingRedeploy {
    /// Requesting session identifier (opaque, mirrors `Brief.submitted_by`).
    pub requesting_session: String,
    /// The merged base SHA the redeploy must build from.
    pub merged_base_sha: String,
    /// Union of `RedeployTarget` values from landed briefs that requested it.
    pub targets: Vec<RedeployTarget>,
    /// When the redeploy was requested.
    pub requested_at: Ts,
    /// When the daemon first observed the fleet reaching quiescence while this
    /// marker was pending. `None` until the edge-triggered quiescence notify
    /// fires; `Some` once persisted — the mark is the restart-safe dedup key
    /// so the daemon does not re-emit the notification after a restart.
    ///
    /// `skip_serializing_if`: omitted from JSON when `None` for backward
    /// compatibility with marker records written before this field was added.
    /// `default`: absent field during deserialization yields `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiesced_at: Option<Ts>,
}

impl PendingRedeploy {
    /// Age of the marker in whole seconds at `now`, measured from
    /// `requested_at`. Saturates at zero for a `requested_at` in the future
    /// (clock skew) so the result is never negative.
    #[must_use]
    pub fn age_seconds(&self, now: Ts) -> i64 {
        (now - self.requested_at).num_seconds().max(0)
    }

    /// Whether the marker is *suspect-stale* at `now` — older than
    /// [`PENDING_REDEPLOY_STALE_AFTER_SECONDS`]. Used by the daemon boot
    /// announce (#1969) to flag a hold an operator likely forgot. NEVER a
    /// trigger to delete the marker — surfacing the suspicion is the action.
    #[must_use]
    pub fn is_stale(&self, now: Ts) -> bool {
        self.age_seconds(now) > PENDING_REDEPLOY_STALE_AFTER_SECONDS
    }
}
