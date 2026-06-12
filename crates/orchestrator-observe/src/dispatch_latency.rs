//! Per-step latency observability for the `handle_brief` dispatch hot path.
//!
//! Exports `LatencyEvent` (the spec ↔ code anchor for
//! `specs/concepts/dispatch_latency.md ## LatencyEvent`) and
//! `record_step` (the structured emitter). See the spec for SLA targets
//! and the required call-site list.

use orchestrator_types::BriefId;

/// Structured per-step latency event emitted under the `dispatch_latency`
/// tracing target. Field names and types are stable across refactors —
/// log-aggregation queries may depend on `duration_micros` being a plain
/// integer. See `specs/concepts/dispatch_latency.md ## LatencyEvent`.
pub struct LatencyEvent {
    pub brief_id: BriefId,
    pub step_name: &'static str,
    /// Elapsed microseconds from `Instant::now()` to `record_step`.
    /// Saturates at `u64::MAX` (unreachable given brief budget ceilings).
    pub duration_micros: u64,
}

/// Emit one `tracing::info!` event under the `dispatch_latency` target.
///
/// The caller captures `let _t = std::time::Instant::now()` immediately
/// before the `.await` call site and passes `_t` here after the step
/// returns. The emitted event carries `brief`, `step`, and
/// `duration_micros` as structured fields with message `"step latency"`.
///
/// Returns `()`. Tracing-subscriber failures are silently dropped — this
/// is best-effort observability and MUST NOT surface errors to the
/// daemon hot path.
///
/// Cast note: `Instant::elapsed().as_micros()` returns `u128`. The cast
/// to `u64` uses `try_into().unwrap_or(u64::MAX)` (saturating) rather
/// than `as u64` (truncating) so a pathological step duration does not
/// silently wrap to a small value.
pub fn record_step(brief_id: &BriefId, step_name: &'static str, started_at: std::time::Instant) {
    let event = LatencyEvent {
        brief_id: BriefId(brief_id.0.clone()),
        step_name,
        duration_micros: started_at
            .elapsed()
            .as_micros()
            .try_into()
            .unwrap_or(u64::MAX),
    };
    tracing::info!(
        target: "dispatch_latency",
        brief = %event.brief_id.0,
        step = event.step_name,
        duration_micros = event.duration_micros,
        "step latency"
    );
}
