//! Per-brief walk-ownership claim — atomic Redis-side guard that ensures
//! at most one concurrent FSM driver per brief.
//!
//! INV-brief_lifecycle-single-walker: one brief, at most one walker. A second
//! concurrent driver is refused atomically (SETNX — not check-then-act).
//! The claim survives a dead walker via TTL; the compare-and-delete release
//! prevents a TTL-expiry + reacquisition race from allowing stale deletions.

use crate::lifecycle_ports::TraceWriter;
use crate::lifecycle_redis::RedisTraceWriter;
use orchestrator_infra::redis_io;
use orchestrator_infra::Result;
use orchestrator_types::{BriefId, Event, EventKind};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;

/// TTL applied to the walker claim on acquire. Generous enough that a
/// healthy brief (max declared budget ≤ 3 600 s per brief-anchors.md)
/// always completes and releases before expiry; short enough that a dead
/// walker's stale claim does not permanently wedge the brief.
const WALKER_CLAIM_TTL_SECS: u64 = 10_800; // 3 h

/// Attempt to acquire the per-brief walker claim atomically (SETNX + EX).
///
/// Returns:
/// - `Ok(None)` — claim acquired; this driver is the sole active walker.
/// - `Ok(Some(current_holder))` — claim already held; `current_holder` is
///   the stored holder identity for the structured refusal event.
/// - `Err(e)` — Redis infrastructure error.
///
/// No retry: a refused walk is refused, not awaited. Liveness comes from
/// claim expiry (TTL), not from waiting.
///
/// `pub` — peer `tests/` crate calls this directly in regression pins.
pub async fn try_acquire(
    conn: &mut ConnectionManager,
    brief_id: &BriefId,
    holder: &str,
) -> Result<Option<String>> {
    let key = brief_id.key_walker_claim();
    let acquired = redis_io::set_nx_ex(conn, &key, holder, WALKER_CLAIM_TTL_SECS).await?;
    if acquired {
        return Ok(None);
    }
    let current: Option<String> = conn.get(&key).await?;
    Ok(Some(current.unwrap_or_else(|| "<expired>".to_string())))
}

/// Force-acquire the claim unconditionally (SET with EX, no NX). Used by
/// the boot-time resume path: the daemon has just restarted, so the previous
/// holder is definitively dead. Any stale claim key is safely overwritten.
///
/// `pub` — peer `tests/` crate uses this to simulate a force-takeover.
pub async fn force_acquire(
    conn: &mut ConnectionManager,
    brief_id: &BriefId,
    holder: &str,
) -> Result<()> {
    let key = brief_id.key_walker_claim();
    let _: () = conn.set_ex(&key, holder, WALKER_CLAIM_TTL_SECS).await?;
    Ok(())
}

/// Release the walker claim if the stored value matches `holder`.
///
/// Uses compare-and-delete (`redis_io::compare_and_delete`) so that a
/// TTL-expiry + reacquisition race cannot cause this call to delete
/// a different holder's claim. Best-effort: errors are logged at WARN
/// and swallowed — claim release must not alter the terminal verdict.
///
/// `pub` — peer `tests/` crate calls this in regression pins.
pub async fn release(conn: &mut ConnectionManager, brief_id: &BriefId, holder: &str) {
    let key = brief_id.key_walker_claim();
    match redis_io::compare_and_delete(conn, &key, holder).await {
        Ok(true) => tracing::info!(
            brief = %brief_id.0,
            holder = %holder,
            "walker_claim: released"
        ),
        Ok(false) => tracing::info!(
            brief = %brief_id.0,
            holder = %holder,
            "walker_claim: not held by us or already expired; nothing released"
        ),
        Err(e) => tracing::warn!(
            brief = %brief_id.0,
            error = %e,
            "walker_claim: release failed (best-effort; brief already terminal)"
        ),
    }
}

/// Emit a structured trace event to `agentry:brief:{id}:trace` signalling
/// that a walk was refused because another driver holds the claim.
///
/// Called by walk-entry paths (sequencer, resume) on claim refusal. The
/// event carries the `refused_path` (which entry path was blocked) and
/// the `current_holder` identity stored in the claim key. Best-effort:
/// errors are logged at WARN and swallowed.
///
/// `pub` — peer `tests/` crate verifies the structured event in regression
/// pins.
pub async fn emit_refusal_trace_event(
    conn: &mut ConnectionManager,
    brief_id: &BriefId,
    refused_path: &str,
    current_holder: &str,
) {
    let payload = serde_json::json!({
        "event": "WalkerClaimRefused",
        "refused_path": refused_path,
        "current_holder": current_holder,
    });
    let event = Event::new(EventKind::Event { payload });
    let mut writer = RedisTraceWriter::new(conn.clone());
    if let Err(e) = writer.append(brief_id, "daemon", &event).await {
        tracing::warn!(
            brief = %brief_id.0,
            error = %e,
            "walker_claim: refusal trace event failed"
        );
    }
}
