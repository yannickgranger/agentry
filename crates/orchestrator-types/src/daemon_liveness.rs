//! The daemon-liveness heartbeat: the intake loop's observable pulse (#1968).
//!
//! The contract is owned by `orchestration.md ## BriefSequencer` ("Liveness
//! surface") and `INV-orchestration-liveness-in-every-silent-state`: the loop
//! refreshes this record in each state where it can be silent indefinitely
//! (idle stream read, pending-redeploy hold, per-project permit wait), so a
//! watcher distinguishes a legitimately silent daemon from a wedged one
//! without killing the process. This module carries only the type; it does not
//! restate the contract.
//!
//! Persisted at a single well-known state-redis key via the canonical accessor
//! [`daemon_liveness_key`]. The write is **best-effort** — a redis hiccup must
//! never block or fail the intake loop. All redis I/O goes through
//! `orchestrator_infra::redis_io::write_daemon_liveness`.

use crate::Ts;
use serde::{Deserialize, Serialize};

/// Well-known state-redis key for the daemon-liveness heartbeat record.
///
/// Single canonical accessor — no hand-formatted key literals anywhere
/// outside this function (mirrors [`crate::pending_redeploy_key`] and the
/// `BriefId` key-accessor discipline in `briefing.md ## BriefId`).
#[must_use]
pub fn daemon_liveness_key() -> &'static str {
    "agentry:daemon:liveness"
}

/// Which parked / active phase of the intake loop produced the heartbeat.
///
/// A rich enum rather than a free `String` so the watcher (and the dashboard)
/// branch on a closed set, and so the three legitimate-silence states are each
/// named explicitly rather than collapsed into "the daemon logged nothing".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LivenessState {
    /// Blocking `XREAD` returned no entry; the loop is idle on an empty stream.
    Idle,
    /// A pending-redeploy admission hold is active; intake is paused so the
    /// fleet can drain to quiescence. The loop sleeps and re-polls.
    RedeployHold,
    /// The loop is blocked acquiring a project-concurrency permit (the project
    /// is at its `max_concurrent_briefs` cap).
    AwaitingPermit,
    /// A brief was just read off the stream and is being dispatched.
    Dispatching,
}

impl LivenessState {
    /// Stable lowercase tag, matching the snake_case serde wire form. Used by
    /// the dashboard badge and log lines so the rendered label never drifts
    /// from the persisted discriminator.
    #[must_use]
    pub fn tag(self) -> &'static str {
        match self {
            LivenessState::Idle => "idle",
            LivenessState::RedeployHold => "redeploy_hold",
            LivenessState::AwaitingPermit => "awaiting_permit",
            LivenessState::Dispatching => "dispatching",
        }
    }
}

/// Daemon-liveness heartbeat persisted at a single well-known state-redis key.
///
/// Cardinality-1 per daemon process: the intake loop overwrites it on every
/// poll tick. A watcher reads `ts` to bound the daemon's last-known-alive
/// instant and `state` to know *why* the daemon is quiet — turning the
/// "idle is indistinguishable from wedged" ambiguity (#1968) into an
/// observable fact.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaemonLiveness {
    /// Which parked / active phase of the intake loop wrote this record.
    pub state: LivenessState,
    /// The intake stream cursor (`last_id`) at the time of the write. Lets a
    /// watcher confirm the loop is advancing through the stream across ticks,
    /// not merely re-writing the same heartbeat from a wedged position.
    pub cursor: String,
    /// When the heartbeat was written.
    pub ts: Ts,
}

impl DaemonLiveness {
    /// Construct a heartbeat for `state` at stream cursor `cursor`, stamped
    /// `now`. `now` is injected (not read from the wall clock here) so the
    /// write site owns its clock and tests are deterministic.
    #[must_use]
    pub fn new(state: LivenessState, cursor: impl Into<String>, now: Ts) -> Self {
        Self {
            state,
            cursor: cursor.into(),
            ts: now,
        }
    }
}
