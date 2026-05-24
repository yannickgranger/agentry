//! Redis adapter implementations for the reaper ports. See
//! [`crate::reaper_ports`] for the trait surface; this module holds
//! the production [`RedisInventory`] / [`RedisReaperSink`] and
//! their `redis::*` dependencies.

use crate::lifecycle_ports::EventSourceError;
use crate::reaper_ports::{BriefInventory, ReaperSink, REAPER_AGENT_ID};
use async_trait::async_trait;
use orchestrator_types::lifecycle::{BriefEvent, BriefStateRecord};
use orchestrator_types::{BriefId, Event, EventKind, Ts};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use serde_json::Value as JsonValue;

/// Production [`BriefInventory`] adapter. SCAN-pages
/// `agentry:brief:*:state`, GETs each match, and parses the JSON
/// `BriefStateRecord`. Body lookups GET `agentry:brief:{id}:body`
/// and walk the JSON to `payload.budget.max_wall_seconds` — bypassing
/// `serde_json::from_str::<Brief>` keeps the reaper insensitive to
/// future Brief-shape changes outside the budget field.
pub struct RedisInventory {
    conn: ConnectionManager,
}

impl RedisInventory {
    #[must_use]
    pub fn new(conn: ConnectionManager) -> Self {
        Self { conn }
    }
}

#[async_trait]
impl BriefInventory for RedisInventory {
    async fn list_state_records(&mut self) -> Result<Vec<BriefStateRecord>, EventSourceError> {
        let mut keys: Vec<String> = Vec::new();
        let mut cursor: u64 = 0;
        loop {
            let (next, batch): (u64, Vec<String>) = redis::cmd("SCAN")
                .arg(cursor)
                .arg("MATCH")
                .arg("agentry:brief:*:state")
                .arg("COUNT")
                .arg(100)
                .query_async(&mut self.conn)
                .await
                .map_err(|e| EventSourceError::Backend {
                    detail: e.to_string(),
                })?;
            for key in batch {
                if key.ends_with(":state") && !key.ends_with(":state_log") {
                    keys.push(key);
                }
            }
            cursor = next;
            if cursor == 0 {
                break;
            }
        }
        let mut out = Vec::with_capacity(keys.len());
        for key in keys {
            let raw: Option<String> =
                self.conn
                    .get(&key)
                    .await
                    .map_err(|e| EventSourceError::Backend {
                        detail: e.to_string(),
                    })?;
            let Some(s) = raw else { continue };
            match serde_json::from_str::<BriefStateRecord>(&s) {
                Ok(r) => out.push(r),
                Err(e) => {
                    tracing::warn!(key = %key, error = %e, "reaper: skip malformed state record");
                }
            }
        }
        Ok(out)
    }

    async fn read_max_wall_seconds(
        &mut self,
        brief_id: &BriefId,
    ) -> Result<Option<u64>, EventSourceError> {
        let key = format!("agentry:brief:{}:body", brief_id.0);
        let raw: Option<String> =
            self.conn
                .get(&key)
                .await
                .map_err(|e| EventSourceError::Backend {
                    detail: e.to_string(),
                })?;
        let Some(raw) = raw else { return Ok(None) };
        let value: JsonValue = match serde_json::from_str(&raw) {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!(brief = %brief_id.0, error = %e, "reaper: malformed body json");
                return Ok(None);
            }
        };
        Ok(value
            .get("budget")
            .and_then(|b| b.get("max_wall_seconds"))
            .and_then(JsonValue::as_u64))
    }

    async fn last_trace_event_age(
        &mut self,
        brief_id: &BriefId,
        now: Ts,
    ) -> Result<Option<u64>, EventSourceError> {
        let stream = format!("agentry:brief:{}:trace", brief_id.0);
        let reply = match fetch_xinfo_stream(&mut self.conn, &stream).await? {
            Some(v) => v,
            None => return Ok(None),
        };
        let (length, last_id) = parse_xinfo_length_and_last_id(reply);
        if matches!(length, Some(0)) {
            return Ok(None);
        }
        let Some(id) = last_id else { return Ok(None) };
        let Some(ms) = parse_xid_ms(brief_id, &id) else {
            return Ok(None);
        };
        if ms == 0 {
            return Ok(None);
        }
        let delta = now.timestamp() - (ms / 1000);
        if delta < 0 {
            return Ok(None);
        }
        Ok(Some(delta as u64))
    }

    async fn body_age_seconds(
        &mut self,
        brief_id: &BriefId,
        now: Ts,
    ) -> Result<Option<u64>, EventSourceError> {
        let key = format!("agentry:brief:{}:body", brief_id.0);
        let raw: Option<String> =
            self.conn
                .get(&key)
                .await
                .map_err(|e| EventSourceError::Backend {
                    detail: e.to_string(),
                })?;
        let Some(raw) = raw else { return Ok(None) };
        let value: JsonValue = match serde_json::from_str(&raw) {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!(brief = %brief_id.0, error = %e, "reaper: malformed body json");
                return Ok(None);
            }
        };
        let Some(submitted) = value
            .get("submitted_at")
            .cloned()
            .and_then(|v| serde_json::from_value::<Ts>(v).ok())
        else {
            return Ok(None);
        };
        let delta = now.signed_duration_since(submitted).num_seconds();
        if delta < 0 {
            return Ok(None);
        }
        Ok(Some(delta as u64))
    }

    async fn verdict_emitted(&mut self, brief_id: &BriefId) -> Result<bool, EventSourceError> {
        let key = format!("agentry:brief:{}:verdict_emitted", brief_id.0);
        let exists: bool = self
            .conn
            .exists(&key)
            .await
            .map_err(|e| EventSourceError::Backend {
                detail: e.to_string(),
            })?;
        Ok(exists)
    }

    async fn list_no_state_orphan_ids(&mut self) -> Result<Vec<BriefId>, EventSourceError> {
        let mut body_keys: Vec<String> = Vec::new();
        let mut cursor: u64 = 0;
        loop {
            let (next, batch): (u64, Vec<String>) = redis::cmd("SCAN")
                .arg(cursor)
                .arg("MATCH")
                .arg("agentry:brief:*:body")
                .arg("COUNT")
                .arg(100)
                .query_async(&mut self.conn)
                .await
                .map_err(|e| EventSourceError::Backend {
                    detail: e.to_string(),
                })?;
            for key in batch {
                if key.ends_with(":body") {
                    body_keys.push(key);
                }
            }
            cursor = next;
            if cursor == 0 {
                break;
            }
        }
        let mut out = Vec::new();
        for key in body_keys {
            let Some(id) = key
                .strip_prefix("agentry:brief:")
                .and_then(|s| s.strip_suffix(":body"))
            else {
                continue;
            };
            let state_key = format!("agentry:brief:{id}:state");
            let state: Option<String> =
                self.conn
                    .get(&state_key)
                    .await
                    .map_err(|e| EventSourceError::Backend {
                        detail: e.to_string(),
                    })?;
            if state.as_deref().is_none_or(str::is_empty) {
                out.push(BriefId(id.to_string()));
            }
        }
        Ok(out)
    }
}

/// Issues `XINFO STREAM <key>` and folds the "stream missing" error
/// path into `Ok(None)`. Preserves the #748 fix: matches on the error
/// message text because redis 0.27 surfaces server `ERR no such key`
/// as `ErrorKind::ExtensionError`, not `ResponseError`.
async fn fetch_xinfo_stream(
    conn: &mut ConnectionManager,
    stream: &str,
) -> Result<Option<redis::Value>, EventSourceError> {
    match redis::cmd("XINFO")
        .arg("STREAM")
        .arg(stream)
        .query_async(conn)
        .await
    {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.to_string().to_lowercase().contains("no such key") => Ok(None),
        Err(e) => Err(EventSourceError::Backend {
            detail: e.to_string(),
        }),
    }
}

/// Walks an `XINFO STREAM` reply array as a flat key/value sequence and
/// extracts `length` and `last-generated-id`. Unknown keys are ignored.
/// Non-array replies yield `(None, None)`.
fn parse_xinfo_length_and_last_id(reply: redis::Value) -> (Option<i64>, Option<String>) {
    let redis::Value::Array(items) = reply else {
        return (None, None);
    };
    let mut length: Option<i64> = None;
    let mut last_id: Option<String> = None;
    let mut iter = items.into_iter();
    while let (Some(k), Some(v)) = (iter.next(), iter.next()) {
        let key = match k {
            redis::Value::BulkString(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            redis::Value::SimpleString(s) => s,
            _ => continue,
        };
        match key.as_str() {
            "length" => {
                if let redis::Value::Int(n) = v {
                    length = Some(n);
                }
            }
            "last-generated-id" => {
                if let Some(s) = redis_value_into_string(v) {
                    last_id = Some(s);
                }
            }
            _ => {}
        }
    }
    (length, last_id)
}

/// Coerces a Redis bulk/simple string into an owned `String`, dropping
/// any other variant. Used to read the `last-generated-id` field which
/// the server may emit as either shape.
fn redis_value_into_string(v: redis::Value) -> Option<String> {
    match v {
        redis::Value::BulkString(bytes) => Some(String::from_utf8_lossy(&bytes).into_owned()),
        redis::Value::SimpleString(s) => Some(s),
        _ => None,
    }
}

/// Parses the millisecond prefix of a Redis stream entry ID
/// (`<ms>-<seq>`). Returns `None` and logs a warn-level event on either
/// missing `-` separator or unparseable `ms`.
fn parse_xid_ms(brief_id: &BriefId, id: &str) -> Option<i64> {
    let Some((ms_str, _)) = id.split_once('-') else {
        tracing::warn!(brief = %brief_id.0, last_id = %id, "reaper: malformed XID");
        return None;
    };
    match ms_str.parse::<i64>() {
        Ok(ms) => Some(ms),
        Err(_) => {
            tracing::warn!(brief = %brief_id.0, last_id = %id, "reaper: unparsable XID ms prefix");
            None
        }
    }
}

/// Production [`ReaperSink`] adapter. Pushes lifecycle events to the
/// trace stream as `EventKind::Event { payload: <BriefEvent JSON> }`
/// — the [`crate::lifecycle_redis::RedisEventSource`] translator
/// recognises this shape and yields the carried [`BriefEvent`] to the
/// per-brief FSM driver. `podman kill` shells out via
/// `tokio::process::Command`.
pub struct RedisReaperSink {
    conn: ConnectionManager,
}

impl RedisReaperSink {
    #[must_use]
    pub fn new(conn: ConnectionManager) -> Self {
        Self { conn }
    }
}

#[async_trait]
impl ReaperSink for RedisReaperSink {
    async fn push_event(
        &mut self,
        brief_id: &BriefId,
        event: &BriefEvent,
    ) -> Result<(), EventSourceError> {
        let payload = serde_json::to_value(event).map_err(|e| EventSourceError::Parse {
            detail: format!("reaper push serialize: {e}"),
        })?;
        let trace_event = Event::new(EventKind::Event { payload });
        let body = serde_json::to_string(&trace_event).map_err(|e| EventSourceError::Parse {
            detail: format!("reaper push wrap: {e}"),
        })?;
        let stream = format!("agentry:brief:{}:trace", brief_id.0);
        let _: String = self
            .conn
            .xadd(
                &stream,
                "*",
                &[("agent", REAPER_AGENT_ID), ("event", body.as_str())],
            )
            .await
            .map_err(|e| EventSourceError::Backend {
                detail: e.to_string(),
            })?;
        Ok(())
    }

    async fn kill_containers(&mut self, brief_id: &BriefId) {
        let label_filter = format!("label=agentry.brief={}", brief_id.0);
        let output = tokio::process::Command::new("podman")
            .args([
                "ps",
                "--filter",
                label_filter.as_str(),
                "--format",
                "{{.Names}}",
            ])
            .output()
            .await;
        let names = match output {
            Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).into_owned(),
            Ok(o) => {
                tracing::warn!(
                    brief = %brief_id.0,
                    status = ?o.status,
                    stderr = %String::from_utf8_lossy(&o.stderr),
                    "podman ps failed"
                );
                return;
            }
            Err(e) => {
                tracing::warn!(brief = %brief_id.0, error = %e, "podman ps spawn failed");
                return;
            }
        };
        for name in names.split_whitespace() {
            match tokio::process::Command::new("podman")
                .args(["kill", name])
                .output()
                .await
            {
                Ok(o) if o.status.success() => {
                    tracing::info!(
                        brief = %brief_id.0,
                        container = %name,
                        "reaper killed orphan container"
                    );
                }
                Ok(o) => {
                    tracing::warn!(
                        brief = %brief_id.0,
                        container = %name,
                        status = ?o.status,
                        "podman kill failed"
                    );
                }
                Err(e) => {
                    tracing::warn!(
                        brief = %brief_id.0,
                        container = %name,
                        error = %e,
                        "podman kill spawn failed"
                    );
                }
            }
        }
    }

    async fn delete_orphan_keys(&mut self, brief_id: &BriefId) {
        let body = format!("agentry:brief:{}:body", brief_id.0);
        let trace = format!("agentry:brief:{}:trace", brief_id.0);
        let state_log = format!("agentry:brief:{}:state_log", brief_id.0);
        let res: Result<i64, _> = redis::cmd("DEL")
            .arg(&body)
            .arg(&trace)
            .arg(&state_log)
            .query_async(&mut self.conn)
            .await;
        if let Err(e) = res {
            tracing::warn!(brief = %brief_id.0, error = %e, "reaper: DEL of orphan keys failed");
        }
    }
}
