//! Projector — long-running task that materializes brief-trace events into
//! the agent-state SQLite store. Reads every known brief trace stream
//! (`agentry:brief:*:trace`) and projects `agent_event` payloads into the
//! `agents` + `cohort_labels` tables.
//!
//! Stream discovery: pattern XREAD isn't supported, so the spawner sadds the
//! brief id to `agentry:projector:streams` on first spawn-event. The projector
//! iterates that set every loop, so newly-spawned briefs are picked up on the
//! next poll cycle.
//!
//! Cursor durability: per-stream cursors persist in a Redis hash at
//! `agentry:projector:cursor` so the projector resumes mid-stream after a
//! restart instead of replaying or losing events.
//!
//! Failure model: any per-event failure (state-store error, malformed event,
//! non-utf8 bytes) is logged and skipped. The projector is a best-effort
//! shadow of the trace stream and must never tear down the daemon.

use crate::state::{AgentRow, State};
use chrono::{DateTime, Utc};
use orchestrator_infra::redis_io::{self, redis_value_as_str, StreamEntry, StreamRead};
use orchestrator_types::lifecycle::{BriefState, BriefStateRecord};
use orchestrator_types::{BriefId, Event, EventKind};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use serde_json::Value as JsonValue;
use std::sync::Arc;
use std::time::Duration;

/// Redis set of brief ids whose `:trace` stream the projector polls. The
/// spawner `sadd`s on first spawn-event (`spawner::announce_spawn`), the
/// projector `smembers` it every tick, and the FSM `srem`s a brief on its
/// terminal `:state` write (`lifecycle_redis::RedisStateProjector::write`) so
/// the set stays bounded by active briefs, not all-briefs-ever (#1393). Single
/// source of the key string — `cli_agents` and `spawner` reference this const.
pub const STREAMS_SET_KEY: &str = "agentry:projector:streams";
const CURSOR_HASH_KEY: &str = "agentry:projector:cursor";

/// Derive the per-repo in-flight index key for a `TargetRepo` slug.
///
/// Key form: `agentry:repo:{slug}:inflight` where `slug` is the value
/// returned by `TargetRepo::slug()` (e.g. `yg/agentry` → `yg_agentry`).
/// Single key-derivation source for the sadd-on-spawn / srem-on-terminal
/// mirror (`INV-brief_state_stream-repo-inflight-index`).
///
/// `pub` because the S2b `MissionState.in_flight` reader needs the identical
/// derivation (per `RFC-captain-mission-and-valuation-seam` §4).
pub fn repo_inflight_key(slug: &str) -> String {
    format!("agentry:repo:{slug}:inflight")
}

/// One-time startup backlog prune (#1393). The write-side `srem` in
/// `RedisStateProjector::write` keeps [`STREAMS_SET_KEY`] bounded in steady
/// state, but briefs that reached a terminal `:state` BEFORE that prune
/// shipped are already in the set and never re-write `:state`, so they would
/// linger forever. This sheds that accumulated backlog once at startup: SREM
/// every member whose `:state` is present AND terminal (`Shipped`/`Failed`).
/// Returns the number pruned.
///
/// Conservative on the absent-`:state` case: a brief that is in the set but
/// has no `:state` yet is most likely *just-spawned* (the spawner `sadd`s
/// before the FSM's first state write), so it is KEPT — evicting it would
/// drop a live brief from the projector. A rare pre-fix terminal-then-gc'd
/// ghost lingering is a negligible stale residue, far better than racing a
/// fresh spawn.
///
/// This is a ONE-TIME O(set-size) sweep at startup — NOT the per-tick O(N)
/// `:state` scan that 8c6f60d (#1340, self-review-disagreed) wrongly put on
/// the hot path. The per-tick path stays O(active) via `smembers` over the
/// already-pruned set.
pub async fn prune_terminal_streams(
    conn: &mut ConnectionManager,
) -> orchestrator_infra::Result<usize> {
    let brief_ids: Vec<String> = conn.smembers(STREAMS_SET_KEY).await?;
    let mut pruned = 0usize;
    for bid in brief_ids {
        let state_key = BriefId(bid.clone()).key_state();
        let raw: Option<String> = conn.get(&state_key).await?;
        let prune = match raw {
            // No `:state` yet — most likely a just-spawned brief (sadd lands
            // before the first state write). KEEP it; never evict a brief we
            // cannot confirm terminal.
            None => false,
            Some(s) => match serde_json::from_str::<BriefStateRecord>(&s) {
                Ok(record) => {
                    matches!(
                        record.state,
                        BriefState::Shipped | BriefState::Failed { .. }
                    )
                }
                // Malformed state — leave it (conservative: do not prune a
                // brief we cannot classify; a later valid write will resolve).
                Err(_) => false,
            },
        };
        if prune {
            let _: redis::RedisResult<i64> = conn.srem(STREAMS_SET_KEY, &bid).await;
            pruned += 1;
        }
    }
    Ok(pruned)
}

/// Run the projector forever. Never returns under normal operation;
/// transient errors are logged and retried.
pub async fn run(state: Arc<State>, mut conn: ConnectionManager) -> ! {
    tracing::info!("projector: starting");
    // Shed the pre-fix terminal-brief backlog once before entering the poll
    // loop, so the per-tick `smembers` is bounded by active briefs (#1393).
    match prune_terminal_streams(&mut conn).await {
        Ok(n) => {
            tracing::info!(
                pruned = n,
                "projector: startup backlog prune of terminal briefs"
            )
        }
        Err(e) => {
            tracing::warn!(error = %e, "projector: startup backlog prune failed; continuing")
        }
    }
    loop {
        if let Err(e) = tick(&state, &mut conn).await {
            tracing::warn!(error = %e, "projector: tick failed");
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }
}

async fn tick(state: &Arc<State>, conn: &mut ConnectionManager) -> orchestrator_infra::Result<()> {
    let brief_ids: Vec<String> = conn.smembers(STREAMS_SET_KEY).await?;
    if brief_ids.is_empty() {
        tokio::time::sleep(Duration::from_millis(500)).await;
        return Ok(());
    }

    let streams: Vec<String> = brief_ids
        .iter()
        .map(|b| BriefId(b.clone()).key_trace())
        .collect();

    let mut cursors: Vec<String> = Vec::with_capacity(streams.len());
    for s in &streams {
        let cur: Option<String> = conn.hget(CURSOR_HASH_KEY, s).await?;
        cursors.push(cur.unwrap_or_else(|| "0-0".into()));
    }

    let stream_refs: Vec<&str> = streams.iter().map(String::as_str).collect();
    let cursor_refs: Vec<&str> = cursors.iter().map(String::as_str).collect();

    let groups = redis_io::xread_block(conn, &stream_refs, &cursor_refs, 2_000, 64).await?;

    let Some(groups) = groups else {
        return Ok(());
    };

    process_stream_groups(state, conn, groups).await
}

/// Dispatch each entry in `groups` to [`handle_entry`] and advance the
/// per-stream cursor hash once the batch is consumed.
async fn process_stream_groups(
    state: &Arc<State>,
    conn: &mut ConnectionManager,
    groups: Vec<StreamRead>,
) -> orchestrator_infra::Result<()> {
    for group in groups {
        let stream_name = group.stream.clone();
        let mut last_id_in_batch: Option<String> = None;
        for entry in group.entries {
            last_id_in_batch = Some(entry.id.clone());
            handle_entry(state, &entry).await;
        }
        if let Some(last) = last_id_in_batch {
            let _: () = conn.hset(CURSOR_HASH_KEY, &stream_name, last).await?;
        }
    }
    Ok(())
}

async fn handle_entry(state: &Arc<State>, entry: &StreamEntry) {
    let agent_id = match entry.fields.get("agent").and_then(redis_value_as_str) {
        Some(s) => s,
        None => return,
    };
    let body = match entry.fields.get("event").and_then(redis_value_as_str) {
        Some(b) => b,
        None => return,
    };
    let event: Event = match serde_json::from_str(&body) {
        Ok(e) => e,
        Err(e) => {
            tracing::warn!(error = %e, "projector: malformed event");
            return;
        }
    };

    match &event.kind {
        EventKind::Event { payload } => {
            project_payload(state, &agent_id, &event.at, payload).await;
        }
        _ => {
            // All non-`event` event kinds advance the watermark only.
            if let Err(e) = state.update_last_event_at(&agent_id, event.at).await {
                tracing::warn!(error = %e, agent = %agent_id, "projector: update_last_event_at failed");
            }
        }
    }
}

async fn project_payload(
    state: &Arc<State>,
    agent_id: &str,
    event_at: &DateTime<Utc>,
    payload: &JsonValue,
) {
    let agent_event = payload.get("agent_event").and_then(JsonValue::as_str);

    match agent_event {
        Some("spawned") => handle_spawned_event(state, agent_id, event_at, payload).await,
        Some("terminated") => {
            let verdict = payload
                .get("verdict")
                .and_then(JsonValue::as_str)
                .unwrap_or("unknown");
            let exit_code = payload
                .get("exit_code")
                .and_then(JsonValue::as_i64)
                .and_then(|i| i32::try_from(i).ok());
            if let Err(e) = state.mark_terminated(agent_id, verdict, exit_code).await {
                tracing::warn!(error = %e, agent = %agent_id, "projector: mark_terminated failed");
            }
        }
        _ => {
            if let Err(e) = state.update_last_event_at(agent_id, *event_at).await {
                tracing::warn!(error = %e, agent = %agent_id, "projector: update_last_event_at failed");
            }
        }
    }
}

/// Handle a `spawned` agent event: build the agent row, upsert it, and
/// insert every declared cohort label. Extracted from [`project_payload`]
/// so that function stays below the complexity wall.
async fn handle_spawned_event(
    state: &Arc<State>,
    agent_id: &str,
    event_at: &DateTime<Utc>,
    payload: &JsonValue,
) {
    let row = match build_agent_row(agent_id, event_at, payload) {
        Some(r) => r,
        None => {
            tracing::warn!(agent = %agent_id, "projector: spawn payload missing required fields");
            return;
        }
    };
    let labels = row.cohort_labels.clone();
    if let Err(e) = state.upsert_agent(&row).await {
        tracing::warn!(error = %e, agent = %agent_id, "projector: upsert_agent failed");
        return;
    }
    for label in &labels {
        if let Err(e) = state.add_cohort_label(agent_id, label).await {
            tracing::warn!(error = %e, agent = %agent_id, label = %label, "projector: add_cohort_label failed");
        }
    }
}

fn build_agent_row(
    agent_id: &str,
    event_at: &DateTime<Utc>,
    payload: &JsonValue,
) -> Option<AgentRow> {
    let brief_id = payload.get("brief_id").and_then(JsonValue::as_str)?;
    let role_name = payload.get("role_name").and_then(JsonValue::as_str)?;
    let project = payload
        .get("project")
        .and_then(|v| v.as_str().map(str::to_string));
    let started_at = payload
        .get("started_at")
        .and_then(JsonValue::as_str)
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or(*event_at);
    let cohort_labels: Vec<String> = payload
        .get("cohort_labels")
        .and_then(JsonValue::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();

    Some(AgentRow {
        agent_id: agent_id.to_string(),
        brief_id: brief_id.to_string(),
        role_name: role_name.to_string(),
        project,
        started_at,
        last_event_at: *event_at,
        status: "running".into(),
        verdict: None,
        exit_code: None,
        cohort_labels,
    })
}
