//! Cron-driven emitter for `Trigger::CaptainTick`. Per cron occurrence, one
//! `Trigger::CaptainTick` envelope is pushed to `agentry:dreaming:triggers`
//! (MAXLEN ~ 1000) for EACH declared engagement, carrying that engagement's
//! `captain_instance` and `target_repo` — the exact contract the
//! `meta_captain_dispatcher` CaptainTick arm consumes.
//!
//! Mirrors `routine_tick_scheduler` operational behavior: malformed cron is a
//! boot-time config `Err` naming `AGENTRY_MISSION__ROUTINE_CRON`; Redis errors
//! are WARN + capped exponential backoff (1s → 2s → … → 60s cap); a successful
//! round resets the backoff.

use chrono::Utc;
use croner::Cron;
use orchestrator_infra::{Error, MissionEngagement, Result};
use orchestrator_types::Trigger;
use redis::aio::ConnectionManager;
use std::str::FromStr;
use std::time::Duration;

const TRIGGERS_STREAM: &str = "agentry:dreaming:triggers";
const STREAM_MAXLEN: i64 = 1000;
const MAX_BACKOFF_SECONDS: u64 = 60;

/// Long-running scheduler: parses `cron_spec` once, sleeps until each next
/// UTC occurrence, then XADDs one `Trigger::CaptainTick` envelope per
/// declared `engagement` onto `agentry:dreaming:triggers` (MAXLEN ~
/// STREAM_MAXLEN). Returns immediately when `engagements` is empty.
///
/// A malformed cron spec returns `Err` immediately so operator misconfig
/// shows up in the daemon log instead of silently masking the failure
/// behind a hardcoded default. Redis errors during the running loop are
/// logged at WARN and retried with exponential backoff (1s → 2s → … →
/// 60s cap); a successful round resets the backoff.
pub async fn run_captain_tick_scheduler(
    mut conn: ConnectionManager,
    cron_spec: String,
    engagements: Vec<MissionEngagement>,
) -> Result<()> {
    if engagements.is_empty() {
        tracing::info!("captain_tick_scheduler: no engagements declared; exiting");
        return Ok(());
    }

    let schedule = parse_captain_tick_cron_spec(&cron_spec)?;
    tracing::info!(
        cron = %cron_spec,
        engagements = engagements.len(),
        stream = TRIGGERS_STREAM,
        "captain_tick_scheduler: starting"
    );

    let mut backoff_exp: u32 = 0;
    loop {
        let now = Utc::now();
        let Some(next) = crate::routine_tick_scheduler::compute_next_occurrence(&schedule, now)
        else {
            return Err(Error::Config(format!(
                "captain_tick_scheduler: cron spec \"{cron_spec}\" yields no future occurrence"
            )));
        };
        let wait = (next - now)
            .to_std()
            .unwrap_or_else(|_| Duration::from_secs(0));
        tokio::time::sleep(wait).await;

        let at = Utc::now().to_rfc3339();
        let mut any_error = false;

        for engagement in &engagements {
            let payload = match build_captain_tick_payload(&at, engagement) {
                Ok(p) => p,
                Err(e) => {
                    tracing::warn!(
                        error = %e,
                        captain_instance = %engagement.captain_instance,
                        "captain_tick_scheduler: CaptainTick serialize failed; skipping engagement"
                    );
                    any_error = true;
                    continue;
                }
            };
            let body = match serde_json::to_string(&payload) {
                Ok(s) => s,
                Err(e) => {
                    tracing::warn!(
                        error = %e,
                        captain_instance = %engagement.captain_instance,
                        "captain_tick_scheduler: serialize payload failed"
                    );
                    any_error = true;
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
                    tracing::info!(
                        stream_id = %stream_id,
                        captain_instance = %engagement.captain_instance,
                        "captain_tick_scheduler: pushed captain_tick"
                    );
                }
                Err(e) => {
                    tracing::warn!(
                        error = %e,
                        captain_instance = %engagement.captain_instance,
                        "captain_tick_scheduler: XADD failed"
                    );
                    any_error = true;
                }
            }
        }

        if any_error {
            apply_backoff(&mut backoff_exp).await;
        } else {
            backoff_exp = 0;
        }
    }
}

/// Build the `Trigger::CaptainTick` JSON payload for one engagement. The
/// `trigger` value goes through the enum rather than a hard-coded literal so a
/// rename of the variant surfaces as a compile error here, not a silent payload
/// mismatch. Returns `Err` on serialization failure so the caller can skip the
/// engagement with a structured warn instead of panicking.
///
/// `#[doc(hidden)] pub` for peer-test access only; not part of the daemon's
/// public API. Inline `#[cfg(test)]` under `src/` is banned by
/// `arch-ban-inline-cfg-test-in-src`, hence the test-hatch shape.
#[doc(hidden)]
pub fn build_captain_tick_payload(
    at: &str,
    engagement: &MissionEngagement,
) -> std::result::Result<serde_json::Value, serde_json::Error> {
    let trigger_value = serde_json::to_value(Trigger::CaptainTick)?;
    Ok(serde_json::json!({
        "trigger": trigger_value,
        "at": at,
        "captain_instance": engagement.captain_instance,
        "target_repo": engagement.target_repo,
    }))
}

/// Parse a cron spec for the captain tick scheduler. Returns
/// `Err(Error::Config(...))` naming `AGENTRY_MISSION__ROUTINE_CRON` on
/// failure so operator misconfig shows up in the daemon log with the variable
/// name.
///
/// `#[doc(hidden)] pub` for peer-test access only; same justification as
/// `routine_tick_scheduler::parse_cron_spec`.
#[doc(hidden)]
pub fn parse_captain_tick_cron_spec(spec: &str) -> Result<Cron> {
    Cron::from_str(spec).map_err(|e| {
        Error::Config(format!(
            "captain_tick_scheduler: failed to parse AGENTRY_MISSION__ROUTINE_CRON \"{spec}\": {e}"
        ))
    })
}

/// Returns `true` when the scheduler should be spawned at daemon boot:
/// `enabled` is `true` AND at least one engagement is declared.
///
/// `#[doc(hidden)] pub` for peer-test access only.
#[doc(hidden)]
pub fn scheduler_boot_decision(enabled: bool, engagements: &[MissionEngagement]) -> bool {
    enabled && !engagements.is_empty()
}

async fn apply_backoff(backoff_exp: &mut u32) {
    let secs = (1u64 << (*backoff_exp).min(6)).min(MAX_BACKOFF_SECONDS);
    tokio::time::sleep(Duration::from_secs(secs)).await;
    *backoff_exp = backoff_exp.saturating_add(1);
}
