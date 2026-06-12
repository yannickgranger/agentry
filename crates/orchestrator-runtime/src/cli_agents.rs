//! Agent-fleet inspection helpers backing `orchestrator agents` CLI subcommands.
//! Pure functions over `State` + Redis ConnectionManager — the binary glues clap to these.

use orchestrator_infra::redis_io::redis_value_as_str;
use orchestrator_infra::Result;
use orchestrator_observe::projector::STREAMS_SET_KEY;
use orchestrator_observe::state::State;
use orchestrator_types::BriefId;
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use serde_json::Value as JsonValue;

/// SQL filter: `status='running'` unless `all` is true.
pub async fn list(state: &State, all: bool) -> Result<Vec<JsonValue>> {
    let sql = if all {
        "SELECT agent_id, brief_id, role_name, project, started_at, last_event_at, status, verdict, exit_code FROM agents ORDER BY started_at DESC"
    } else {
        "SELECT agent_id, brief_id, role_name, project, started_at, last_event_at, status FROM agents WHERE status = 'running' ORDER BY started_at DESC"
    };
    let rows = state.query(sql).await?;
    Ok(rows
        .into_iter()
        .map(|m| serde_json::to_value(m).unwrap_or(JsonValue::Null))
        .collect())
}

/// Passthrough to State::query (SELECT/WITH guard rejects writes structurally).
pub async fn query(state: &State, sql: &str) -> Result<Vec<JsonValue>> {
    let rows = state.query(sql).await?;
    Ok(rows
        .into_iter()
        .map(|m| serde_json::to_value(m).unwrap_or(JsonValue::Null))
        .collect())
}

/// Recent trace events emitted under `agent_id`, oldest-first. Walks every
/// known brief stream from `agentry:projector:streams`, XREVRANGE each, filters
/// by `agent` field, and returns up to `last` matches across all streams.
pub async fn trace(
    conn: &mut ConnectionManager,
    agent_id: &str,
    last: usize,
) -> Result<Vec<JsonValue>> {
    let brief_ids: Vec<String> = conn.smembers(STREAMS_SET_KEY).await.unwrap_or_default();
    let mut acc: Vec<(String, String, String)> = Vec::new(); // (entry_id, brief_id, body)
    for bid in &brief_ids {
        let key = BriefId(bid.clone()).key_trace();
        let entries =
            orchestrator_infra::redis_io::xrevrange_count(conn, &key, "+", "-", last).await?;
        for entry in entries {
            let agent_field = entry.fields.get("agent").and_then(redis_value_as_str);
            if agent_field.as_deref() != Some(agent_id) {
                continue;
            }
            let body = entry
                .fields
                .get("event")
                .and_then(redis_value_as_str)
                .unwrap_or_default();
            acc.push((entry.id, bid.clone(), body));
        }
    }
    acc.sort_by(|a, b| a.0.cmp(&b.0));
    if acc.len() > last {
        let drop = acc.len() - last;
        acc.drain(0..drop);
    }
    Ok(acc
        .into_iter()
        .map(|(id, bid, body)| {
            serde_json::json!({
                "entry_id": id,
                "brief_id": bid,
                "event": serde_json::from_str::<JsonValue>(&body)
                    .unwrap_or(JsonValue::String(body)),
            })
        })
        .collect())
}

/// Recent Status events for an agent. Wraps `trace` and filters to events
/// whose body contains `"type":"status"` (the EventKind serde tag).
pub async fn recent_status(
    conn: &mut ConnectionManager,
    agent_id: &str,
    count: usize,
) -> Result<Vec<JsonValue>> {
    let all = trace(conn, agent_id, count.saturating_mul(8)).await?;
    let filtered: Vec<JsonValue> = all
        .into_iter()
        .filter(|v| {
            v.get("event")
                .and_then(|ev| ev.get("type"))
                .and_then(JsonValue::as_str)
                == Some("status")
        })
        .collect();
    let drop = filtered.len().saturating_sub(count);
    Ok(filtered.into_iter().skip(drop).collect())
}
