//! Redis adapter implementations for the reaper ports. See
//! [`crate::reaper_ports`] for the trait surface; this module holds
//! the production [`RedisInventory`] / [`RedisReaperSink`] and
//! their `redis::*` dependencies.

use crate::lifecycle_driver::emit_terminal_verdict;
use crate::lifecycle_ports::{EventSourceError, StateProjector};
use crate::lifecycle_redis::RedisStateProjector;
use crate::reaper_ports::{BriefInventory, ContainerLiveness, ReaperSink, REAPER_AGENT_ID};
use async_trait::async_trait;
use orchestrator_types::lifecycle::{BriefEvent, BriefState, BriefStateRecord, Reason};
use orchestrator_types::{now as ts_now, BriefId, Event, EventKind, Ts};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use serde_json::Value as JsonValue;

/// The residual Redis keys of a brief — `:body`, `:trace`, `:state_log`,
/// in that fixed order. The single canonical definition of a brief's
/// persisted footprint, shared by the reaper's no-state-orphan GC
/// ([`RedisReaperSink::delete_orphan_keys`]) and the manual
/// `orchestrator abort` no-state path (`cli_abort::abort_no_state_orphan`,
/// #1425) so the two never drift on which keys constitute the residue.
/// Index 0 is `:body` (the dashboard orphan-scan marker); 1 is `:trace`;
/// 2 is `:state_log`.
#[must_use]
pub(crate) fn brief_residual_keys(brief_id: &str) -> [String; 3] {
    [
        format!("agentry:brief:{brief_id}:body"),
        format!("agentry:brief:{brief_id}:trace"),
        format!("agentry:brief:{brief_id}:state_log"),
    ]
}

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

    /// SCAN-page all `agentry:brief:*:state` keys, excluding `*:state_log`.
    /// Extracted from [`BriefInventory::list_state_records`] to keep that
    /// method below the complexity wall.
    async fn scan_state_key_pages(&mut self) -> Result<Vec<String>, EventSourceError> {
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
            keys.extend(
                batch
                    .into_iter()
                    .filter(|k| k.ends_with(":state") && !k.ends_with(":state_log")),
            );
            cursor = next;
            if cursor == 0 {
                break;
            }
        }
        Ok(keys)
    }

    /// GET and parse each state key into a [`BriefStateRecord`]. Skips keys
    /// that are missing or carry malformed JSON. Extracted from
    /// [`BriefInventory::list_state_records`] to keep that method below the
    /// complexity wall.
    async fn fetch_state_records(
        &mut self,
        keys: Vec<String>,
    ) -> Result<Vec<BriefStateRecord>, EventSourceError> {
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

    /// SCAN-page all `agentry:brief:*:body` keys. Returns only keys that
    /// strictly end with `:body` (guards against SCAN returning unexpected
    /// matches). Extracted from [`BriefInventory::list_no_state_orphan_ids`]
    /// to keep that method below the complexity wall.
    async fn scan_body_key_pages(&mut self) -> Result<Vec<String>, EventSourceError> {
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
            body_keys.extend(batch.into_iter().filter(|k| k.ends_with(":body")));
            cursor = next;
            if cursor == 0 {
                break;
            }
        }
        Ok(body_keys)
    }
}

#[async_trait]
impl BriefInventory for RedisInventory {
    async fn list_state_records(&mut self) -> Result<Vec<BriefStateRecord>, EventSourceError> {
        let keys = self.scan_state_key_pages().await?;
        self.fetch_state_records(keys).await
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

    async fn container_liveness(
        &mut self,
        agent_id: &str,
    ) -> Result<ContainerLiveness, EventSourceError> {
        // The reaper SIGKILLs on `Gone`, so — unlike the boot reattach probe
        // (`daemon_resume::container_alive`, which fails open to dead so it
        // never re-spawns a maybe-live container) — this probe must fail
        // CLOSED: a `podman ps` that could not be launched or exited non-zero
        // is `Uncertain`, not `Gone`, and the reaper leaves it alone (#1559).
        let name = crate::spawner::container_name(agent_id);
        let liveness = match tokio::process::Command::new("podman")
            .args([
                "ps",
                "--filter",
                &format!("name={name}"),
                "--format",
                "{{.Names}}",
            ])
            .output()
            .await
        {
            Ok(o) => ContainerLiveness::from_ps_probe(
                true,
                o.status.success(),
                !String::from_utf8_lossy(&o.stdout).trim().is_empty(),
            ),
            Err(e) => {
                tracing::warn!(
                    agent = %agent_id,
                    error = %e,
                    "reaper: `podman ps` spawn failed — liveness Uncertain, not reaping",
                );
                ContainerLiveness::from_ps_probe(false, false, false)
            }
        };
        Ok(liveness)
    }

    async fn list_no_state_orphan_ids(&mut self) -> Result<Vec<BriefId>, EventSourceError> {
        let body_keys = self.scan_body_key_pages().await?;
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
        let keys = brief_residual_keys(&brief_id.0);
        let res: Result<i64, _> = redis::cmd("DEL")
            .arg(&keys[..])
            .query_async(&mut self.conn)
            .await;
        if let Err(e) = res {
            tracing::warn!(brief = %brief_id.0, error = %e, "reaper: DEL of orphan keys failed");
        }
    }

    async fn terminate_orphan(&mut self, brief_id: &BriefId, reason: Reason) {
        let failed_state = BriefState::Failed {
            reason: reason.clone(),
        };
        let record = BriefStateRecord {
            brief_id: brief_id.clone(),
            state: failed_state.clone(),
            parent_brief_id: None,
            composition_role: None,
            at: ts_now(),
        };
        // Per-call projector clone — `RedisStateProjector` is cheap to
        // construct (lazy `SCRIPT LOAD` on first write); a fresh one per
        // orphan keeps the per-brief Lua SHA cache scoped and avoids
        // long-lived state on the reaper sink.
        let mut projector = RedisStateProjector::new(self.conn.clone(), brief_id.clone());
        let cursor = format!("{}-{}", REAPER_AGENT_ID, ts_now().timestamp_millis());
        match projector.write(&record, &cursor).await {
            Ok(()) => tracing::info!(
                brief = %brief_id.0,
                reason = ?reason,
                cursor = %cursor,
                "reaper: terminal :state written directly (projector_task decoupling)",
            ),
            Err(crate::lifecycle_ports::StateProjectorError::TerminalGuardRejected {
                existing_state_kind,
                attempted_state_kind,
            }) => tracing::info!(
                brief = %brief_id.0,
                existing_state_kind = %existing_state_kind,
                attempted_state_kind = %attempted_state_kind,
                "reaper: terminal :state already set by another writer — TERMINAL_GUARD rejected (expected race; idempotent)",
            ),
            Err(e) => tracing::warn!(
                brief = %brief_id.0,
                error = %e,
                "reaper: terminal :state direct write failed — trace XADD remains as legacy signaling channel",
            ),
        }
        // Emit verdict via the SETNX-gated helper. Errors swallowed —
        // verdict emission is observability; the :state write above is
        // the load-bearing terminal record.
        if let Err(e) = emit_terminal_verdict(&mut self.conn, brief_id, &failed_state, None).await {
            tracing::warn!(
                brief = %brief_id.0,
                error = %e,
                "reaper: emit_terminal_verdict failed — :state already terminal, verdict stream may be silent on this brief",
            );
        }
    }
}
