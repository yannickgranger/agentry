//! Cron-driven emitter for `Trigger::RoutineTick`. Pushes one event per
//! cron occurrence to `agentry:dreaming:triggers` (MAXLEN ~ 1000).
//! Consumer wiring lands in #604.

use chrono::{DateTime, Utc};
use croner::Cron;
use orchestrator_infra::{Error, Result};
use orchestrator_types::Trigger;
use redis::aio::ConnectionManager;
use std::str::FromStr;
use std::time::Duration;

const TRIGGERS_STREAM: &str = "agentry:dreaming:triggers";
const STREAM_MAXLEN: i64 = 1000;
const MAX_BACKOFF_SECONDS: u64 = 60;

/// Long-running scheduler: parses `cron_spec` once, sleeps until each
/// next UTC occurrence, then XADDs a `Trigger::RoutineTick` event onto
/// `agentry:dreaming:triggers` with `MAXLEN ~ STREAM_MAXLEN`.
///
/// A malformed cron spec returns `Err` immediately so operator misconfig
/// shows up in the daemon log instead of silently masking the failure
/// behind a hardcoded default. Redis errors during the running loop are
/// logged at WARN and retried with exponential backoff (1s → 2s → … →
/// 60s cap); a successful XADD resets the backoff.
pub async fn run_routine_tick_scheduler(
    mut conn: ConnectionManager,
    cron_spec: String,
) -> Result<()> {
    let schedule = Cron::from_str(&cron_spec).map_err(|e| {
        Error::Config(format!(
            "routine_tick_scheduler: failed to parse AGENTRY_DREAMING__ROUTINE_CRON \"{cron_spec}\": {e}"
        ))
    })?;
    tracing::info!(
        cron = %cron_spec,
        stream = TRIGGERS_STREAM,
        "routine_tick_scheduler: starting"
    );

    let mut backoff_exp: u32 = 0;
    loop {
        let now = Utc::now();
        let Some(next) = compute_next_occurrence(&schedule, now) else {
            return Err(Error::Config(format!(
                "routine_tick_scheduler: cron spec \"{cron_spec}\" yields no future occurrence"
            )));
        };
        let wait = (next - now)
            .to_std()
            .unwrap_or_else(|_| Duration::from_secs(0));
        tokio::time::sleep(wait).await;

        let at = Utc::now().to_rfc3339();
        // `Trigger::RoutineTick` carries `#[serde(rename_all = "snake_case")]`,
        // so to_value yields `Value::String("routine_tick")`. Go through the
        // enum rather than hard-coding the literal so a rename of the variant
        // surfaces as a compile error here, not a silent payload mismatch.
        let trigger_value = match serde_json::to_value(Trigger::RoutineTick) {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!(
                    error = %e,
                    "routine_tick_scheduler: RoutineTick serialize failed; trigger not emitted"
                );
                apply_backoff(&mut backoff_exp).await;
                continue;
            }
        };
        let payload = serde_json::json!({
            "trigger": trigger_value,
            "at": at,
        });
        let body = match serde_json::to_string(&payload) {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!(error = %e, "routine_tick_scheduler: serialize payload failed");
                apply_backoff(&mut backoff_exp).await;
                continue;
            }
        };

        let xadd = orchestrator_infra::redis_io::xadd_capped(
            &mut conn,
            TRIGGERS_STREAM,
            STREAM_MAXLEN,
            &[("trigger", body.as_str())],
        )
        .await;

        match xadd {
            Ok(stream_id) => {
                backoff_exp = 0;
                tracing::info!(
                    stream_id = %stream_id,
                    next_after = %next.to_rfc3339(),
                    "routine_tick_scheduler: pushed routine_tick"
                );
            }
            Err(e) => {
                tracing::warn!(error = %e, "routine_tick_scheduler: XADD failed");
                apply_backoff(&mut backoff_exp).await;
            }
        }
    }
}

/// Compute the next UTC occurrence of `schedule` strictly after `after`.
/// Returns `None` on impossible specs (e.g. Feb 30 caught by croner's
/// search limit) so the caller can convert it into a hard error rather
/// than spinning the loop.
///
/// `#[doc(hidden)] pub` for peer-test access only; not part of the
/// daemon's public API. Inline `#[cfg(test)]` under `src/` is banned by
/// `arch-ban-inline-cfg-test-in-src`, hence the test-hatch shape.
#[doc(hidden)]
#[must_use]
pub fn compute_next_occurrence(schedule: &Cron, after: DateTime<Utc>) -> Option<DateTime<Utc>> {
    schedule.find_next_occurrence(&after, false).ok()
}

/// Parse a cron spec without computing any occurrence. Thin wrapper so
/// peer tests can assert the parser's accept/reject contract without
/// pulling `croner` into the test target's direct dep tree.
///
/// `#[doc(hidden)] pub` for peer-test access only; same justification
/// as `compute_next_occurrence`.
#[doc(hidden)]
pub fn parse_cron_spec(spec: &str) -> std::result::Result<Cron, String> {
    Cron::from_str(spec).map_err(|e| e.to_string())
}

async fn apply_backoff(backoff_exp: &mut u32) {
    let secs = (1u64 << (*backoff_exp).min(6)).min(MAX_BACKOFF_SECONDS);
    tokio::time::sleep(Duration::from_secs(secs)).await;
    *backoff_exp = backoff_exp.saturating_add(1);
}
