//! Idle-tracker for `Trigger::FleetIdle`. Observes brief-state records;
//! after `idle_seconds` of no in-flight briefs, pushes one FleetIdle
//! event to `agentry:dreaming:triggers`. Self-flag-clears when the next
//! in-flight brief is observed.
//!
//! Probe cadence is the lesser of `PROBE_INTERVAL_SECONDS` (30s ceiling
//! for production cost) and `idle_seconds`. The latter cap is what makes
//! peer tests with sub-30s idle windows actually observable: a 30s probe
//! cannot detect a 2s idle window. Production still probes every 30s
//! because the operational `idle_seconds` (default 600) always exceeds
//! the ceiling.
//!
//! Emit-once-per-window is enforced both in-process (`emitted_for_current_window`)
//! and cross-process (`SET NX EX` on `PENDING_FLAG`); the in-process flag
//! exists because a `SET NX EX idle_seconds` on a 2s idle window would
//! otherwise expire mid-test and allow a second emission.

use crate::Result;
use chrono::{DateTime, Utc};
use orchestrator_types::lifecycle::{BriefState, BriefStateRecord};
use orchestrator_types::Trigger;
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use std::time::Duration;

const TRIGGERS_STREAM: &str = "agentry:dreaming:triggers";
const PENDING_FLAG: &str = "agentry:dreaming:fleet_idle_pending";
const PROBE_INTERVAL_SECONDS: u64 = 30;
const STREAM_MAXLEN: i64 = 1000;
const BRIEF_STATE_KEY_PATTERN: &str = "agentry:brief:*:state";
const SCAN_COUNT: i64 = 100;
const MAX_BACKOFF_SECONDS: u64 = 60;

/// Long-running probe: every `probe_interval` seconds it scans
/// `agentry:brief:*:state` records, counts those in `Submitted` or
/// `Walking { .. }`, and — once no in-flight has been observed for
/// `idle_seconds` — emits one `Trigger::FleetIdle` event onto
/// `agentry:dreaming:triggers` (MAXLEN ~ `STREAM_MAXLEN`).
///
/// Self-healing: Redis errors during probe or XADD are logged at WARN and
/// retried with bounded exponential backoff (1s → 2s → … → 60s cap); a
/// successful probe resets the backoff.
pub async fn run_fleet_idle_tracker(mut conn: ConnectionManager, idle_seconds: u64) -> Result<()> {
    let probe_interval = std::cmp::min(PROBE_INTERVAL_SECONDS, idle_seconds.max(1));
    tracing::info!(
        idle_seconds,
        probe_interval,
        stream = TRIGGERS_STREAM,
        "fleet_idle_tracker: starting"
    );

    let mut idle_since: Option<DateTime<Utc>> = None;
    let mut emitted_for_current_window: bool = false;
    let mut backoff_exp: u32 = 0;

    loop {
        tokio::time::sleep(Duration::from_secs(probe_interval)).await;

        let in_flight = match count_in_flight_briefs(&mut conn).await {
            Ok(n) => n,
            Err(e) => {
                tracing::warn!(error = %e, "fleet_idle_tracker: in-flight probe failed");
                apply_backoff(&mut backoff_exp).await;
                continue;
            }
        };
        backoff_exp = 0;

        if in_flight > 0 {
            if let Err(e) = conn.del::<_, ()>(PENDING_FLAG).await {
                tracing::warn!(
                    error = %e,
                    "fleet_idle_tracker: DEL pending flag failed on in-flight observation"
                );
            }
            idle_since = None;
            emitted_for_current_window = false;
            continue;
        }

        let now = Utc::now();
        let started = match idle_since {
            Some(t) => t,
            None => {
                idle_since = Some(now);
                continue;
            }
        };
        let elapsed_secs = u64::try_from((now - started).num_seconds()).unwrap_or(0);
        if elapsed_secs < idle_seconds || emitted_for_current_window {
            continue;
        }

        let ex_seconds = i64::try_from(idle_seconds).unwrap_or(i64::MAX);
        let claimed: Option<String> = match redis::cmd("SET")
            .arg(PENDING_FLAG)
            .arg("1")
            .arg("NX")
            .arg("EX")
            .arg(ex_seconds)
            .query_async(&mut conn)
            .await
        {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!(error = %e, "fleet_idle_tracker: SET NX pending flag failed");
                apply_backoff(&mut backoff_exp).await;
                continue;
            }
        };
        if claimed.is_none() {
            // Another instance already claimed the window. Mark our local
            // dedup so we do not retry until non-idle resets state.
            emitted_for_current_window = true;
            continue;
        }

        let trigger_value = serde_json::to_value(Trigger::FleetIdle)
            .expect("Trigger::FleetIdle is always serializable to a JSON string");
        let payload = serde_json::json!({
            "trigger": trigger_value,
            "at": now.to_rfc3339(),
            "idle_seconds_observed": elapsed_secs,
        });
        let body = match serde_json::to_string(&payload) {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!(error = %e, "fleet_idle_tracker: serialize payload failed");
                apply_backoff(&mut backoff_exp).await;
                continue;
            }
        };
        let xadd: std::result::Result<String, redis::RedisError> = redis::cmd("XADD")
            .arg(TRIGGERS_STREAM)
            .arg("MAXLEN")
            .arg("~")
            .arg(STREAM_MAXLEN)
            .arg("*")
            .arg(&[("trigger", body.as_str())])
            .query_async(&mut conn)
            .await;

        match xadd {
            Ok(stream_id) => {
                tracing::info!(
                    stream_id = %stream_id,
                    idle_seconds_observed = elapsed_secs,
                    "fleet_idle_tracker: pushed fleet_idle"
                );
                emitted_for_current_window = true;
            }
            Err(e) => {
                tracing::warn!(error = %e, "fleet_idle_tracker: XADD fleet_idle failed");
                if let Err(e2) = conn.del::<_, ()>(PENDING_FLAG).await {
                    tracing::warn!(
                        error = %e2,
                        "fleet_idle_tracker: DEL pending flag on XADD rollback failed"
                    );
                }
                apply_backoff(&mut backoff_exp).await;
            }
        }
    }
}

async fn count_in_flight_briefs(conn: &mut ConnectionManager) -> Result<usize> {
    let mut count: usize = 0;
    let mut cursor: u64 = 0;
    loop {
        let (next, batch): (u64, Vec<String>) = redis::cmd("SCAN")
            .arg(cursor)
            .arg("MATCH")
            .arg(BRIEF_STATE_KEY_PATTERN)
            .arg("COUNT")
            .arg(SCAN_COUNT)
            .query_async(conn)
            .await?;
        for key in batch {
            if !key.ends_with(":state") {
                continue;
            }
            let raw: Option<String> = match conn.get(&key).await {
                Ok(v) => v,
                Err(e) => {
                    tracing::warn!(key = %key, error = %e, "fleet_idle_tracker: GET state failed");
                    continue;
                }
            };
            let Some(raw) = raw else { continue };
            let record: BriefStateRecord = match serde_json::from_str(&raw) {
                Ok(r) => r,
                Err(e) => {
                    tracing::warn!(
                        key = %key,
                        error = %e,
                        "fleet_idle_tracker: malformed state record"
                    );
                    continue;
                }
            };
            if matches!(
                record.state,
                BriefState::Submitted | BriefState::Walking { .. }
            ) {
                count += 1;
            }
        }
        cursor = next;
        if cursor == 0 {
            break;
        }
    }
    Ok(count)
}

async fn apply_backoff(backoff_exp: &mut u32) {
    let secs = (1u64 << (*backoff_exp).min(6)).min(MAX_BACKOFF_SECONDS);
    tokio::time::sleep(Duration::from_secs(secs)).await;
    *backoff_exp = backoff_exp.saturating_add(1);
}
