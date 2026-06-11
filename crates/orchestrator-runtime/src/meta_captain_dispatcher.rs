//! Reads from `agentry:dreaming:triggers` and routes each `Trigger`
//! variant to a crew composition. `BriefFailed` composes a synthetic
//! meta-captain brief (via [`synthesize_meta_brief`]) from the trigger
//! envelope and XADDs it onto `agentry:briefs`. `FleetIdle` composes an
//! ops-dispatcher brief (via [`synthesize_ops_dispatcher_brief`]) and
//! XADDs it onto `agentry:briefs` — the single authorised path from a
//! `fleet.idle` event to an operational backlog brief (#692 Slice A).
//! `CaptainTick` composes a captain-mission brief (via
//! [`synthesize_captain_mission_brief`]) and XADDs it onto `agentry:briefs`
//! — the wake signal for the per-`(captain_instance, target_repo)`
//! mission-driven loop (#475 B3a).
//! `RoutineTick` and `GateViolation` remain empty-crew (logged for audit).
//! Post the S2b-2 cutover: `dream_listener` is a pure relay that emits a
//! `brief_failed` `Trigger` onto `agentry:dreaming:triggers`; there is no
//! longer any `dream_listener` -> `agentry:briefs` flow.
//!
//! The cursor + block-window pattern mirrors `dream_listener::run_dream_listener`.

use ed25519_dalek::SigningKey;
use orchestrator_infra::redis_io::{self, redis_value_as_str};
use orchestrator_infra::Result;
use orchestrator_types::dreaming::{
    CAPTAIN_MISSION_TOPOLOGY, OPS_DISPATCHER_TOPOLOGY, SELF_DREAM_TOPOLOGY,
};
use orchestrator_types::{
    now, Brief, BriefId, Budget, EscalationMode, TaskShape, Trigger, VersionedRef,
};
use redis::aio::ConnectionManager;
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
/// Canonical default branch used by this daemon class when a brief payload
/// carries no explicit `base_branch`. Mirrors the same constant in
/// `captain.rs` and `reviewer_mechanical_runner.rs` — one value, three
/// declaration sites rather than a shared lib export, consistent with the
/// crate-local pattern already in use.
const DEFAULT_BASE_BRANCH: &str = "develop";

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

        let groups = match redis_io::xread_block(
            &mut conn,
            &[TRIGGERS_STREAM],
            &[cursor.as_str()],
            XREAD_BLOCK_MS,
            XREAD_COUNT,
        )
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

        let Some(groups) = groups else { continue };

        for group in groups {
            for entry in group.entries {
                let stream_id = entry.id.clone();
                let Some(trigger_body) = entry.fields.get("trigger").and_then(redis_value_as_str)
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

                // The body is the full trigger envelope; `parse_trigger`
                // already pulled the inner `trigger` tag out of it. Parse it
                // once more here as a JSON value so `route_trigger` can read
                // the sibling envelope fields (`failed_brief_id`,
                // `target_repo`). `parse_trigger` succeeded above, so the
                // body is valid JSON and the fallback is unreachable.
                let envelope: serde_json::Value =
                    serde_json::from_str(&trigger_body).unwrap_or_default();

                route_trigger(&mut conn, &trigger, &envelope, &stream_id).await;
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
pub async fn route_trigger(
    conn: &mut ConnectionManager,
    trigger: &Trigger,
    envelope: &serde_json::Value,
    stream_id: &str,
) {
    match trigger {
        Trigger::BriefFailed => {
            // `failed_brief_id` / `target_repo` ride in the envelope JSON
            // alongside the `trigger` tag (the unit `Trigger` variant carries
            // no fields), so they are read here, never off the enum. This arm
            // is live: `dream_listener` emits `brief_failed` onto the triggers
            // stream and this arm composes the meta-brief + dispatches it.
            let Some(failed_brief_id) = envelope.get("failed_brief_id").and_then(|v| v.as_str())
            else {
                tracing::warn!(
                    stream_id = %stream_id,
                    "meta_captain_dispatcher: BriefFailed envelope missing 'failed_brief_id'; skipping"
                );
                return;
            };
            let target_repo = envelope.get("target_repo").cloned();
            let synthetic = synthesize_meta_brief(failed_brief_id, target_repo);
            let body_json = match serde_json::to_string(&synthetic) {
                Ok(s) => s,
                Err(e) => {
                    tracing::warn!(
                        error = %e,
                        failed_brief = %failed_brief_id,
                        "meta_captain_dispatcher: synthetic brief serialize failed"
                    );
                    return;
                }
            };
            match conn
                .xadd::<_, _, _, _, String>(
                    redis_io::STREAM_BRIEFS,
                    "*",
                    &[("brief", body_json.as_str())],
                )
                .await
            {
                Ok(new_id) => {
                    tracing::info!(
                        synthetic_brief = %synthetic.id.0,
                        failed_brief = %failed_brief_id,
                        stream_id = %new_id,
                        "meta_captain_dispatcher: BriefFailed routed; dispatched meta-brief"
                    );
                }
                Err(e) => {
                    tracing::warn!(
                        error = %e,
                        "meta_captain_dispatcher: XADD synthetic brief failed"
                    );
                }
            }
        }
        Trigger::FleetIdle => {
            // FleetIdle gains its own arm now that ops-dispatcher is its crew
            // member (per `specs/concepts/dreaming.md ## MetaCaptain` —
            // "A Trigger variant gets its own arm once it gains a crew member").
            let idle_seconds = envelope
                .get("idle_seconds_observed")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let ops_brief = synthesize_ops_dispatcher_brief(idle_seconds);
            let body_json = match serde_json::to_string(&ops_brief) {
                Ok(s) => s,
                Err(e) => {
                    tracing::warn!(
                        error = %e,
                        stream_id = %stream_id,
                        "meta_captain_dispatcher: ops-dispatcher brief serialize failed"
                    );
                    return;
                }
            };
            match conn
                .xadd::<_, _, _, _, String>(
                    redis_io::STREAM_BRIEFS,
                    "*",
                    &[("brief", body_json.as_str())],
                )
                .await
            {
                Ok(new_id) => {
                    tracing::info!(
                        ops_brief_id = %ops_brief.id.0,
                        stream_id = %new_id,
                        idle_seconds_observed = idle_seconds,
                        "meta_captain_dispatcher: FleetIdle routed; dispatched ops-dispatcher brief"
                    );
                }
                Err(e) => {
                    tracing::warn!(
                        error = %e,
                        "meta_captain_dispatcher: XADD ops-dispatcher brief failed"
                    );
                }
            }
        }
        Trigger::CaptainTick => {
            // `captain_instance` / `target_repo` ride in the envelope JSON
            // alongside the `trigger` tag (the unit `Trigger` variant carries
            // no fields). Both are copied into the composed brief payload so
            // the spawned Captain session knows which instance and repo to
            // advance. Per `specs/drafts/mission.md ## The loop WAKE`.
            let Some(captain_instance) = envelope.get("captain_instance").and_then(|v| v.as_str())
            else {
                tracing::warn!(
                    stream_id = %stream_id,
                    "meta_captain_dispatcher: CaptainTick envelope missing 'captain_instance'; skipping"
                );
                return;
            };
            let target_repo = envelope.get("target_repo").cloned();
            let base_branch = envelope.get("base_branch").and_then(|v| v.as_str());
            let mission_brief =
                synthesize_captain_mission_brief(captain_instance, target_repo, base_branch);
            let body_json = match serde_json::to_string(&mission_brief) {
                Ok(s) => s,
                Err(e) => {
                    tracing::warn!(
                        error = %e,
                        captain_instance = %captain_instance,
                        "meta_captain_dispatcher: captain-mission brief serialize failed"
                    );
                    return;
                }
            };
            match conn
                .xadd::<_, _, _, _, String>(
                    redis_io::STREAM_BRIEFS,
                    "*",
                    &[("brief", body_json.as_str())],
                )
                .await
            {
                Ok(new_id) => {
                    tracing::info!(
                        mission_brief_id = %mission_brief.id.0,
                        captain_instance = %captain_instance,
                        stream_id = %new_id,
                        "meta_captain_dispatcher: CaptainTick routed; dispatched captain-mission brief"
                    );
                }
                Err(e) => {
                    tracing::warn!(
                        error = %e,
                        "meta_captain_dispatcher: XADD captain-mission brief failed"
                    );
                }
            }
        }
        Trigger::RoutineTick | Trigger::GateViolation => {
            let variant = trigger_variant_name(trigger);
            let payload = serde_json::json!({
                "trigger": variant.as_str(),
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
            let xadd: redis::RedisResult<String> = conn
                .xadd(DISPATCHER_LOG_STREAM, "*", &[("entry", body.as_str())])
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

/// Compose the synthetic meta-captain brief for a failed brief. Pure: no
/// Redis, no `ConnectionManager` — id is minted from a uuidv7 and the
/// topology name comes from the canonical [`SELF_DREAM_TOPOLOGY`] const.
///
/// `#[doc(hidden)] pub` so the peer integration test can assert the composed
/// brief shape without Redis; inline `#[cfg(test)]` under `src/` is banned by
/// `arch-ban-inline-cfg-test-in-src`. `dream_listener` consumes it crate-locally.
#[doc(hidden)]
pub fn synthesize_meta_brief(
    failed_brief_id: &str,
    target_repo: Option<serde_json::Value>,
) -> Brief {
    let mut payload_obj = serde_json::Map::new();
    if let Some(tr) = target_repo {
        payload_obj.insert("target_repo".into(), tr);
    }
    payload_obj.insert(
        "evidence".into(),
        serde_json::json!({ "failed_brief_id": failed_brief_id }),
    );
    Brief {
        id: BriefId(format!("brf_dream_{}", uuid::Uuid::now_v7())),
        project: None,
        topology: VersionedRef {
            name: SELF_DREAM_TOPOLOGY.into(),
            version: 1,
        },
        payload: serde_json::Value::Object(payload_obj),
        kind: Some(TaskShape::Feature),
        contract: None,
        budget: Budget::default(),
        escalation: EscalationMode::Autonomous,
        parent_brief: None,
        cohort_labels: Vec::new(),
        redeploy_required: Vec::new(),
        submitted_by: "meta-captain-dispatcher".into(),
        submitted_at: now(),
    }
}

/// Compose the ops-dispatcher brief for a FleetIdle event. Pure: no Redis,
/// no `ConnectionManager` — id is minted from a uuidv7 and the topology
/// name comes from the canonical [`OPS_DISPATCHER_TOPOLOGY`] const.
///
/// `idle_seconds_observed` rides in the payload so the runner can compute the
/// SETNX TTL (`idle_seconds_observed * 2`, min 120 s) without re-reading Redis.
/// Per `specs/concepts/dreaming.md ## OpsDispatcher`.
///
/// `#[doc(hidden)] pub` so peer integration tests can assert the composed
/// brief shape without Redis; inline `#[cfg(test)]` under `src/` is banned by
/// `arch-ban-inline-cfg-test-in-src`.
#[doc(hidden)]
pub fn synthesize_ops_dispatcher_brief(idle_seconds_observed: u64) -> Brief {
    Brief {
        id: BriefId(format!("brf_ops_disp_{}", uuid::Uuid::now_v7())),
        project: None,
        topology: VersionedRef {
            name: OPS_DISPATCHER_TOPOLOGY.into(),
            version: 1,
        },
        payload: serde_json::json!({
            "idle_seconds_observed": idle_seconds_observed,
        }),
        kind: Some(TaskShape::Feature),
        contract: None,
        budget: Budget::default(),
        escalation: EscalationMode::Autonomous,
        parent_brief: None,
        cohort_labels: Vec::new(),
        redeploy_required: Vec::new(),
        submitted_by: "meta-captain-dispatcher".into(),
        submitted_at: now(),
    }
}

/// Compose the captain-mission brief for a CaptainTick event. Pure: no
/// Redis, no `ConnectionManager` — id is minted from a uuidv7 and the
/// topology name comes from the canonical [`CAPTAIN_MISSION_TOPOLOGY`] const.
///
/// `captain_instance` and `target_repo` are copied from the trigger envelope
/// into the brief payload so the spawned Captain session knows which instance
/// and repo it is advancing. Per `specs/drafts/mission.md ## The loop WAKE`
/// and `specs/concepts/dreaming.md ## MetaCaptain, Brief Composition Boundary`.
///
/// `#[doc(hidden)] pub` so peer integration tests can assert the composed
/// brief shape without Redis; inline `#[cfg(test)]` under `src/` is banned by
/// `arch-ban-inline-cfg-test-in-src`.
#[doc(hidden)]
pub fn synthesize_captain_mission_brief(
    captain_instance: &str,
    target_repo: Option<serde_json::Value>,
    base_branch: Option<&str>,
) -> Brief {
    let mut payload_obj = serde_json::Map::new();
    payload_obj.insert(
        "captain_instance".into(),
        serde_json::Value::String(captain_instance.into()),
    );
    if let Some(tr) = target_repo {
        payload_obj.insert("target_repo".into(), tr);
    }
    payload_obj.insert(
        "base_branch".into(),
        serde_json::Value::String(base_branch.unwrap_or(DEFAULT_BASE_BRANCH).to_string()),
    );
    Brief {
        id: BriefId(format!("brf_captain_mission_{}", uuid::Uuid::now_v7())),
        project: None,
        topology: VersionedRef {
            name: CAPTAIN_MISSION_TOPOLOGY.into(),
            version: 1,
        },
        payload: serde_json::Value::Object(payload_obj),
        kind: Some(TaskShape::Feature),
        contract: None,
        budget: Budget::default(),
        escalation: EscalationMode::Autonomous,
        parent_brief: None,
        cohort_labels: Vec::new(),
        redeploy_required: Vec::new(),
        submitted_by: "meta-captain-dispatcher".into(),
        submitted_at: now(),
    }
}

/// Returns the boot-gate label when the meta-captain dispatcher should be
/// spawned at daemon start, and `None` when neither gate is active.
///
/// - `Some("dreaming")` — only `dreaming.enabled` is `true`.
/// - `Some("mission")` — only `mission.enabled` is `true`.
/// - `Some("dreaming+mission")` — both are `true`; exactly ONE dispatcher
///   instance must still be spawned — the `Option` return makes the
///   single-spawn invariant structurally sound: the caller spawns iff
///   the function returns `Some`.
/// - `None` — neither gate is active; the dispatcher must not be spawned.
///
/// Pure function; no I/O. `#[doc(hidden)] pub` for peer-test access only.
/// No inline `#[cfg(test)]` under `src/`; tests live in the peer `tests/`
/// crate per the test-separation convention.
#[doc(hidden)]
pub fn dispatcher_boot_gate(dreaming_enabled: bool, mission_enabled: bool) -> Option<&'static str> {
    match (dreaming_enabled, mission_enabled) {
        (true, true) => Some("dreaming+mission"),
        (true, false) => Some("dreaming"),
        (false, true) => Some("mission"),
        (false, false) => None,
    }
}

fn trigger_variant_name(trigger: &Trigger) -> String {
    // Derive the wire name from the enum's own `#[serde(rename_all =
    // "snake_case")]` representation rather than a parallel alias map, so a
    // variant rename surfaces in one place. Mirrors `fleet_idle_tracker` /
    // `routine_tick_scheduler`, which serialize the `Trigger` through
    // serde_json and read the resulting `Value::String`.
    serde_json::to_value(trigger)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "unknown".to_string())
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
