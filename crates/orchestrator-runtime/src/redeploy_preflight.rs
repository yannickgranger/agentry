//! `just redeploy` in-flight preflight (#1517).
//!
//! `just redeploy` runs `just dev-down` to swap binaries; `dev-down`
//! hard-kills the daemon + agent containers and bypasses the
//! `DaemonRestartedDuringExecution` reattach path, so any brief that is
//! still in flight when the swap happens is orphaned. The preflight scans
//! Redis and refuses the swap while any brief is in flight.
//!
//! A brief is **in flight** when EITHER:
//!
//! - it has a `:state` record whose [`BriefState`] is non-terminal
//!   ([`is_non_terminal`]) — the historical KEYS-`agentry:brief:*:state`
//!   scan already covered this, OR
//! - it has a `:body` but no `:state` yet, and that body is younger than
//!   [`NO_STATE_ORPHAN_THRESHOLD_SECONDS`] ([`is_no_state_inflight`]) — a
//!   brief accepted at intake whose first FSM projection has not landed.
//!   The old scan was blind to this window and orphaned #1476 / #1477
//!   exactly this way (the spawn-side of the same family is #1514).
//!
//! The freshness guard reuses the reaper's no-state body-age notion as
//! the single source: an OLD `:body`-without-`:state` is debris the
//! reaper GCs ([`crate::reaper_ports::reap_no_state_orphans`]), so it
//! must NOT block redeploy or un-GC'd residue would wedge the swap
//! forever. Young → block; old → leave to the reaper.
//!
//! [`BriefState`]: orchestrator_types::lifecycle::BriefState
//! [`NO_STATE_ORPHAN_THRESHOLD_SECONDS`]: crate::reaper_ports::NO_STATE_ORPHAN_THRESHOLD_SECONDS

use crate::lifecycle_ports::EventSourceError;
use crate::reaper_ports::{is_no_state_inflight, is_non_terminal, BriefInventory};
use orchestrator_types::{BriefId, Ts};
use serde::Serialize;
use std::time::Duration;

/// Outer bound on the in-flight preflight redis connect (#1609). A few seconds:
/// long enough for a momentarily-slow but reachable state redis, short enough
/// that an *unreachable* one fails fast into the recipe's degraded-mode branch
/// instead of hanging the whole `just redeploy`.
pub const INFLIGHT_CONNECT_BOUND: Duration = Duration::from_secs(5);

/// Bound an in-flight preflight redis connect: `Some(conn)` on a successful
/// connect, `None` when it times out OR errors. The preflight is best-effort
/// safety, so an unreachable state redis must fail FAST (the recipe's
/// degraded-mode branch) rather than block on `ConnectionManager`'s unbounded
/// connection-retry loop — which, with state redis down, hangs `just redeploy`
/// forever (#1609). Both non-success outcomes collapse to `None` because the
/// caller takes the same degraded path on either.
///
/// Generic over the connect future, so the bound is unit-testable in isolation
/// against a never-completing future — no redis, no connection string, no
/// subprocess, no sleep.
pub async fn connect_or_degrade<T, E, F>(bound: Duration, connect: F) -> Option<T>
where
    F: std::future::Future<Output = Result<T, E>>,
{
    match tokio::time::timeout(bound, connect).await {
        Ok(Ok(conn)) => Some(conn),
        Ok(Err(_)) | Err(_) => None,
    }
}

/// Why a brief counts as in flight for the redeploy preflight. Carried on
/// each [`InflightBrief`] so the operator sees which window a brief is in
/// (and so the JSON the CLI prints is self-describing).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InflightReason {
    /// The brief has a `:state` record in a non-terminal lifecycle state.
    NonTerminalState,
    /// The brief has a `:body` but no `:state` yet, and the body is young
    /// enough to be a live intake still being projected (#1517).
    FreshNoState,
}

/// One brief the redeploy preflight found in flight: its id plus the
/// [`InflightReason`] that classified it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InflightBrief {
    pub brief_id: BriefId,
    pub reason: InflightReason,
}

/// Scan `inventory` and return every brief that blocks a `just redeploy`:
/// non-terminal `:state` records, plus `:body`-without-`:state` intakes
/// whose body age is below `no_state_threshold`. An empty result means the
/// fleet is quiescent and the swap is safe.
///
/// Pure on the injected [`BriefInventory`] — production wires the reaper's
/// `RedisInventory`, tests wire an in-memory fake — so the classification
/// is unit-testable without Redis. Errors short-circuit: a scan that cannot
/// enumerate one of the two key families propagates rather than silently
/// reporting a falsely-empty (safe-looking) fleet.
///
/// The two key families are disjoint by construction
/// ([`BriefInventory::list_no_state_orphan_ids`] yields only briefs with no
/// `:state`), so no brief is double-counted.
pub async fn scan_inflight<I: BriefInventory>(
    inventory: &mut I,
    now: Ts,
    no_state_threshold: u64,
) -> Result<Vec<InflightBrief>, EventSourceError> {
    let mut inflight = Vec::new();

    for record in inventory.list_state_records().await? {
        if is_non_terminal(&record.state) {
            inflight.push(InflightBrief {
                brief_id: record.brief_id,
                reason: InflightReason::NonTerminalState,
            });
        }
    }

    for id in inventory.list_no_state_orphan_ids().await? {
        // A body with no readable age (no `submitted_at`) cannot be proven
        // to be a live intake — and a normally-submitted brief always
        // carries `submitted_at` — so it does not block. This also matches
        // the reaper, which leaves such un-ageable residue alone.
        if let Some(age) = inventory.body_age_seconds(&id, now).await? {
            if is_no_state_inflight(age, no_state_threshold) {
                inflight.push(InflightBrief {
                    brief_id: id,
                    reason: InflightReason::FreshNoState,
                });
            }
        }
    }

    Ok(inflight)
}
