//! Reads from `agentry:dreaming:triggers` and routes each `Trigger`
//! variant to a crew composition. v1 is empty-crew for `FleetIdle` /
//! `RoutineTick` / `GateViolation` (no actual session spawn; trigger is
//! logged for audit and a follow-up brief will register crew members
//! against specific trigger variants). `BriefFailed` routing lives in
//! `dream_listener.rs` and is not handled here — if it ever arrives on
//! this stream it is logged and skipped.
//!
//! The cursor + block-window pattern mirrors `dream_listener::run_dream_listener`.

use crate::Result;
use ed25519_dalek::SigningKey;
use orchestrator_infra::redis_io::redis_value_as_str;
use orchestrator_types::Trigger;
use redis::aio::ConnectionManager;
use redis::streams::{StreamReadOptions, StreamReadReply};
use redis::AsyncCommands;
use std::time::Duration;

const TRIGGERS_STREAM: &str = "agentry:dreaming:triggers";
const CURSOR_KEY: &str = "agentry:dreaming:triggers:cursor";
const DISPATCHER_LOG_STREAM: &str = "agentry:dreaming:dispatcher:log";
/// Bounded block window. The brief's design intent is "wait indefinitely
/// for the next trigger event", but XREAD BLOCK 0 outlives the connection
/// manager's `response_timeout_ms` (default 10s) and surfaces as a silent
/// `Ok(None)`. A 2s bounded block matches `dream_listener` and lets the
/// loop re-issue cleanly on every response-timeout boundary.
const XREAD_BLOCK_MS: usize = 2_000;
const XREAD_COUNT: usize = 1;
const MAX_BACKOFF_SECONDS: u64 = 60;

/// Subscribe to `agentry:dreaming:triggers`, deserialize each event's
/// `trigger` payload to [`Trigger`], and route per the v1 hardcoded
/// routing table. The loop is infinite and self-healing: any Redis or
/// deserialization error is logged at WARN and the loop continues after
/// a bounded exponential backoff (1s → 2s → … → 60s cap).
///
/// `signing_key` is reserved for future synthetic-brief signing (council
/// promotion + crew-dispatch slices, #606-#609); v1 holds it via
/// `let _ = &signing_key` so the field exists for type-stability across
/// future slices that will sign meta-captain briefs at dispatch time.
pub async fn run_meta_captain_dispatcher(
    mut conn: ConnectionManager,
    signing_key: SigningKey,
) -> Result<()> {
    let _ = &signing_key;
    tracing::info!(
        stream = TRIGGERS_STREAM,
        "meta_captain_dispatcher: starting"
    );

    let mut backoff_exp: u32 = 0;
    loop {
        let cursor = match conn.get::<_, Option<String>>(CURSOR_KEY).await {
            Ok(Some(c)) => c,
            Ok(None) => "0-0".to_string(),
            Err(e) => {
                tracing::warn!(error = %e, "meta_captain_dispatcher: GET cursor failed");
                apply_backoff(&mut backoff_exp).await;
                continue;
            }
        };

        let opts = StreamReadOptions::default()
            .block(XREAD_BLOCK_MS)
            .count(XREAD_COUNT);
        let reply: Option<StreamReadReply> = match conn
            .xread_options(&[TRIGGERS_STREAM], &[cursor.as_str()], &opts)
            .await
        {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!(error = %e, "meta_captain_dispatcher: XREAD failed");
                apply_backoff(&mut backoff_exp).await;
                continue;
            }
        };
        backoff_exp = 0;

        let Some(reply) = reply else { continue };

        for k in reply.keys {
            for entry in k.ids {
                let stream_id = entry.id.clone();
                let Some(trigger_body) = entry.map.get("trigger").and_then(redis_value_as_str)
                else {
                    tracing::warn!(
                        stream_id = %stream_id,
                        "meta_captain_dispatcher: entry missing 'trigger' field"
                    );
                    persist_cursor(&mut conn, &stream_id).await;
                    continue;
                };

                let trigger = match parse_trigger(&trigger_body) {
                    Ok(t) => t,
                    Err(e) => {
                        tracing::warn!(
                            error = %e,
                            stream_id = %stream_id,
                            body = %trigger_body,
                            "meta_captain_dispatcher: trigger payload deserialize failed"
                        );
                        persist_cursor(&mut conn, &stream_id).await;
                        continue;
                    }
                };

                route_trigger(&mut conn, &trigger, &stream_id).await;
                persist_cursor(&mut conn, &stream_id).await;
            }
        }
    }
}

/// Deserialize the entry's `trigger` field. The payload shape produced by
/// [`crate::routine_tick_scheduler`] and [`crate::fleet_idle_tracker`] is
/// `{"trigger":"<variant>","at":"...","..."}`; extract the inner `trigger`
/// field and parse it as a [`Trigger`] string variant.
///
/// `#[doc(hidden)] pub` so peer integration tests can drive the parser
/// without spawning the full dispatcher loop. Inline `#[cfg(test)]` under
/// `src/` is banned by `arch-ban-inline-cfg-test-in-src`.
#[doc(hidden)]
pub fn parse_trigger(body: &str) -> std::result::Result<Trigger, String> {
    let value: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("payload not JSON: {e}"))?;
    let inner = value
        .get("trigger")
        .ok_or_else(|| "missing 'trigger' field in payload".to_string())?
        .clone();
    serde_json::from_value::<Trigger>(inner)
        .map_err(|e| format!("trigger variant deserialize failed: {e}"))
}

/// Apply the v1 routing table. Returns nothing — the dispatcher is
/// fire-and-forget at the per-event level; future crew-dispatch slices
/// will wrap the empty-crew log with the actual spawn.
///
/// `#[doc(hidden)] pub` for peer-test access; same hatch as `parse_trigger`.
#[doc(hidden)]
pub async fn route_trigger(conn: &mut ConnectionManager, trigger: &Trigger, stream_id: &str) {
    match trigger {
        Trigger::BriefFailed => {
            tracing::info!(
                stream_id = %stream_id,
                "meta_captain_dispatcher: BriefFailed observed on triggers stream — \
                 routing owned by dream_listener::run_dream_listener via agentry:verdicts; skipping"
            );
        }
        Trigger::FleetIdle | Trigger::RoutineTick | Trigger::GateViolation => {
            let variant = trigger_variant_name(trigger);
            let payload = serde_json::json!({
                "trigger": variant,
                "at": chrono::Utc::now().to_rfc3339(),
                "crew": Vec::<String>::new(),
            });
            let body = match serde_json::to_string(&payload) {
                Ok(s) => s,
                Err(e) => {
                    tracing::warn!(
                        error = %e,
                        "meta_captain_dispatcher: dispatcher-log payload serialize failed"
                    );
                    return;
                }
            };
            let xadd: std::result::Result<String, redis::RedisError> = redis::cmd("XADD")
                .arg(DISPATCHER_LOG_STREAM)
                .arg("*")
                .arg(&[("entry", body.as_str())])
                .query_async(conn)
                .await;
            match xadd {
                Ok(log_id) => {
                    tracing::info!(
                        stream_id = %stream_id,
                        log_id = %log_id,
                        trigger = %variant,
                        "meta_captain_dispatcher: empty-crew route, logged dispatcher event"
                    );
                }
                Err(e) => {
                    tracing::warn!(
                        error = %e,
                        trigger = %variant,
                        "meta_captain_dispatcher: XADD dispatcher log failed"
                    );
                }
            }
        }
    }
}

fn trigger_variant_name(trigger: &Trigger) -> &'static str {
    match trigger {
        Trigger::BriefFailed => "brief_failed",
        Trigger::FleetIdle => "fleet_idle",
        Trigger::RoutineTick => "routine_tick",
        Trigger::GateViolation => "gate_violation",
    }
}

async fn persist_cursor(conn: &mut ConnectionManager, stream_id: &str) {
    if let Err(e) = conn.set::<_, _, ()>(CURSOR_KEY, stream_id).await {
        tracing::warn!(
            error = %e,
            stream_id = %stream_id,
            "meta_captain_dispatcher: persist cursor failed"
        );
    }
}

async fn apply_backoff(backoff_exp: &mut u32) {
    let secs = (1u64 << (*backoff_exp).min(6)).min(MAX_BACKOFF_SECONDS);
    tokio::time::sleep(Duration::from_secs(secs)).await;
    *backoff_exp = backoff_exp.saturating_add(1);
}
