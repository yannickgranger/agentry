//! ops-dispatcher — idle gate check + SETNX autoloader lock claim (#692 Slice A).
//!
//! Slice A scope: re-verify fleet idle state, then attempt
//! `SET agentry:autoloader:in_flight NX EX <ttl>`. Backlog selection,
//! brief authoring, and dispatch are Slice B (#948).
//!
//! Exposed as a pair of `pub` functions so `ops_dispatcher_runner` (in
//! `src/bin/`) can call them independently and emit distinct trace events
//! per outcome. No new pub types are introduced here — per the graph-specs
//! dialect, only pub struct/enum/trait/type declarations require spec headings.

use orchestrator_infra::redis_io;
use orchestrator_types::lifecycle::{BriefState, BriefStateRecord};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;

/// Redis key for the single-session autoloader lock.
/// Per `specs/concepts/dreaming.md ## OpsDispatcher`: one ops-dispatcher
/// session may be active at a time; TTL is `idle_seconds * 2` (min 120s).
pub const AUTOLOADER_LOCK_KEY: &str = "agentry:autoloader:in_flight";

const BRIEF_STATE_KEY_PATTERN: &str = "agentry:brief:*:state";
const SCAN_COUNT: usize = 100;
const MIN_LOCK_TTL_SECONDS: u64 = 120;

/// Scan `agentry:brief:*:state` records and return `true` when at least one
/// brief is in `Submitted` or `Walking` state.
///
/// Per `specs/concepts/dreaming.md ## OpsDispatcher` — idle gate: if any brief
/// has transitioned to `Walking` since the trigger was emitted, the runner exits
/// without dispatching.
///
/// Graceful degradation: Redis or parse errors on individual state keys are
/// silently skipped (the key may have expired between SCAN and GET); a SCAN
/// failure propagates as `Err` so the caller can surface it as a trace event.
pub async fn check_any_in_flight(conn: &mut ConnectionManager) -> Result<bool, String> {
    let keys = redis_io::scan_match(conn, BRIEF_STATE_KEY_PATTERN, SCAN_COUNT)
        .await
        .map_err(|e| format!("scan_match brief:*:state failed: {e}"))?;

    for key in keys {
        let raw: Option<String> = match conn.get(&key).await {
            Ok(v) => v,
            Err(_) => continue,
        };
        let Some(raw) = raw else { continue };
        let Ok(record) = serde_json::from_str::<BriefStateRecord>(&raw) else {
            continue;
        };
        if matches!(
            record.state,
            BriefState::Submitted | BriefState::Walking { .. }
        ) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Attempt `SET agentry:autoloader:in_flight NX EX <ttl>`.
///
/// Returns `Ok(true)` when the lock was claimed (this session is now the sole
/// active ops-dispatcher), `Ok(false)` when the key already exists (a concurrent
/// session holds the lock).
///
/// TTL is `idle_seconds_observed * 2` clamped to a minimum of 120 s so the lock
/// outlives the expected session wall-time without requiring an explicit release.
/// Per `specs/concepts/dreaming.md ## OpsDispatcher`.
pub async fn try_claim_autoloader_lock(
    conn: &mut ConnectionManager,
    idle_seconds_observed: u64,
) -> Result<bool, String> {
    let ttl_secs = (idle_seconds_observed.saturating_mul(2)).max(MIN_LOCK_TTL_SECONDS);
    redis_io::set_nx_ex(conn, AUTOLOADER_LOCK_KEY, "1", ttl_secs)
        .await
        .map_err(|e| format!("SET NX EX {AUTOLOADER_LOCK_KEY} failed: {e}"))
}
