//! Redis adapter implementations for the lifecycle ports. See
//! [`crate::lifecycle_ports`] for the trait surface; this module holds
//! the production [`RedisEventSource`] / [`RedisStateProjector`] and
//! their `redis::*` dependencies.

use crate::delivery;
use crate::lifecycle_ports::{
    translate_trace_entry, EventSource, EventSourceError, ShipperMsg, StateProjector,
    StateProjectorError, TraceReader, TraceWriter,
};
use crate::orchestration_ports::{DolEmitPort, DolError, DolRecordPort, EmitGuardOutcome};
use async_trait::async_trait;
use orchestrator_infra::redis_io::redis_value_as_str;
use orchestrator_types::lifecycle::{BriefEvent, BriefState, BriefStateRecord};
use orchestrator_types::{Brief, BriefId, Event, Verdict};
use redis::aio::ConnectionManager;
use redis::streams::{StreamReadOptions, StreamReadReply};
use redis::AsyncCommands;
use std::collections::HashMap;

/// Production [`EventSource`] adapter. Subscribes to
/// `agentry:brief:{id}:trace` via blocking `XREAD` and translates each
/// [`EventKind`]+role-name pair into the matching [`BriefEvent`].
///
/// The cursor starts at `"0-0"` per the spec invariant — the trace
/// stream is empty at brief dispatch and every event arrives after the
/// `XREAD` returns, so starting at `"0-0"` (rather than `"$"`) is
/// race-free.
pub struct RedisEventSource {
    conn: ConnectionManager,
    brief_id: BriefId,
    cursor: String,
    role_by_agent: HashMap<String, String>,
    last_shipper_msg: Option<ShipperMsg>,
    /// Per-agent `EventKind::Finding` accumulation between an agent's
    /// spawn and its `Done`, drained by `translate_trace_entry` so the
    /// `RoleDone` carries the agent's findings (the
    /// INV-ConvergingRoundNoBump comparison substrate).
    findings_by_agent: HashMap<String, Vec<orchestrator_types::ReviewFinding>>,
    /// Topology entry-node role name threaded from the driver layer (S2).
    /// Passed to `translate_trace_entry` so spawn-side lifecycle events key
    /// on node identity rather than the `role_kind` catalog.
    entry_node: String,
}

impl RedisEventSource {
    /// Construct a fresh source whose cursor begins at `"0-0"`.
    ///
    /// `entry_node` is the topology's unique root role name, derived by
    /// `lifecycle_driver::derive_entry_node` and threaded from the
    /// `projector_task` caller (S2).
    #[must_use]
    pub fn new(conn: ConnectionManager, brief_id: BriefId, entry_node: String) -> Self {
        Self {
            conn,
            brief_id,
            cursor: "0-0".to_string(),
            role_by_agent: HashMap::new(),
            last_shipper_msg: None,
            findings_by_agent: HashMap::new(),
            entry_node,
        }
    }

    /// Construct from a persisted cursor — used on daemon restart so the
    /// projector resumes from the last entry it processed before crash.
    ///
    /// `entry_node` is the topology's unique root role name (same as for
    /// [`Self::new`]).
    #[must_use]
    pub fn resume_from(
        conn: ConnectionManager,
        brief_id: BriefId,
        cursor: String,
        entry_node: String,
    ) -> Self {
        Self {
            conn,
            brief_id,
            cursor,
            role_by_agent: HashMap::new(),
            last_shipper_msg: None,
            findings_by_agent: HashMap::new(),
            entry_node,
        }
    }
}

/// Bounded XREAD block window per iteration. MUST be strictly less than
/// `RedisConfig.response_timeout_ms` — otherwise the multiplexed
/// connection's response watchdog fires before the server returns "no
/// new entries", surfacing as a spurious `backend error: timed out` and
/// killing the projector_task (root cause of #580). 2_000 ms is well
/// under the 10_000 ms canonical response timeout and is the same order
/// of magnitude qbot-core uses in
/// `adapters/redis/src/redis_event_subscriber.rs:234-236`.
const XREAD_BLOCK_MS: usize = 2_000;

#[async_trait]
impl EventSource for RedisEventSource {
    async fn next(&mut self) -> Result<Option<BriefEvent>, EventSourceError> {
        let stream = self.brief_id.key_trace();
        loop {
            if let Some(event) = self.poll_once(&stream).await? {
                return Ok(Some(event));
            }
            // poll_once returns None on a BLOCK timeout (no new entries in
            // the window) — keep looping until an event arrives.
        }
    }
}

impl RedisEventSource {
    /// Issue one bounded XREAD and return the first translatable
    /// `BriefEvent`, or `None` when the block window expired with no new
    /// entries. Extracted from `<RedisEventSource as EventSource>::next`
    /// so the outer retry loop stays flat.
    async fn poll_once(&mut self, stream: &str) -> Result<Option<BriefEvent>, EventSourceError> {
        let opts = StreamReadOptions::default().block(XREAD_BLOCK_MS).count(16);
        let reply: Option<StreamReadReply> = self
            .conn
            .xread_options(&[stream], &[self.cursor.as_str()], &opts)
            .await
            .map_err(|e| EventSourceError::Backend {
                detail: e.to_string(),
            })?;
        let Some(reply) = reply else {
            return Ok(None);
        };
        for k in reply.keys {
            for entry in k.ids {
                self.cursor = entry.id.clone();
                if let Some(brief_event) = self.try_translate_entry(&entry)? {
                    return Ok(Some(brief_event));
                }
            }
        }
        Ok(None)
    }

    /// Parse one XREAD entry and translate it into an optional
    /// `BriefEvent`. Returns `Ok(None)` for trace entries that don't
    /// surface a `BriefEvent` (e.g. internal-only events translated
    /// away by `translate_trace_entry`); `Err` for missing or
    /// malformed `agent` / `event` redis-fields. Extracted from
    /// `<RedisEventSource as EventSource>::next` so the outer
    /// `loop { for k { for entry { ... } } }` stays under the
    /// cognitive-complexity budget per issue #1035.
    fn try_translate_entry(
        &mut self,
        entry: &redis::streams::StreamId,
    ) -> Result<Option<BriefEvent>, EventSourceError> {
        let agent_id = entry
            .map
            .get("agent")
            .and_then(redis_value_as_str)
            .ok_or_else(|| EventSourceError::Parse {
                detail: format!("trace entry {} missing 'agent' field", entry.id),
            })?;
        let body = entry
            .map
            .get("event")
            .and_then(redis_value_as_str)
            .ok_or_else(|| EventSourceError::Parse {
                detail: format!("trace entry {} missing 'event' field", entry.id),
            })?;
        let event: Event = serde_json::from_str(&body).map_err(|e| EventSourceError::Parse {
            detail: e.to_string(),
        })?;
        translate_trace_entry(
            &mut self.role_by_agent,
            &mut self.last_shipper_msg,
            &mut self.findings_by_agent,
            agent_id,
            event,
            self.entry_node.as_str(),
        )
    }
}

/// Production [`StateProjector`] adapter. Executes
/// [`LUA_PROJECTOR_WRITE`] for the atomic three-key write — state log
/// XADD, state key SET, cursor key SET — under a single
/// `EVALSHA`/`SCRIPT LOAD` round-trip per brief.
#[derive(Clone)]
pub struct RedisStateProjector {
    conn: ConnectionManager,
    brief_id: BriefId,
    lua_sha: Option<String>,
}

/// Lua script body for the atomic projector write. Loaded into Redis via
/// `SCRIPT LOAD` on first use and invoked via `EVALSHA` thereafter.
///
/// `KEYS`:
///   1. `state_log` stream key (`agentry:brief:{id}:state_log`)
///   2. latest-state key (`agentry:brief:{id}:state`)
///   3. projector-cursor key (`agentry:brief:{id}:state_projector_cursor`)
///
/// `ARGV`:
///   1. JSON-serialised [`BriefStateRecord`]
///   2. trace-stream entry ID just consumed (the new cursor value)
///
/// Returns `1` on success. Aborts atomically on Redis OOM — the three
/// writes either all land or none do. Returns a TERMINAL_GUARD error reply
/// when the existing :state is already shipped/failed -- the caller maps this
/// to StateProjectorError::TerminalGuardRejected to
/// surface the race cleanly.
pub const LUA_PROJECTOR_WRITE: &str = r#"
local existing = redis.call('GET', KEYS[2])
if existing then
  local existing_ok, existing_decoded = pcall(cjson.decode, existing)
  local incoming_ok, incoming_decoded = pcall(cjson.decode, ARGV[1])
  if existing_ok and incoming_ok then
    local existing_kind = existing_decoded.state and existing_decoded.state.kind or ''
    local incoming_kind = incoming_decoded.state and incoming_decoded.state.kind or ''
    local existing_terminal = (existing_kind == 'shipped') or (existing_kind == 'failed')
    if existing_terminal then
      return redis.error_reply('TERMINAL_GUARD ' .. existing_kind .. ' ' .. incoming_kind)
    end
  end
end
redis.call('XADD', KEYS[1], '*', 'record', ARGV[1])
redis.call('SET', KEYS[2], ARGV[1])
redis.call('SET', KEYS[3], ARGV[2])
return 1
"#;

impl RedisStateProjector {
    /// Construct a projector that will lazy-load [`LUA_PROJECTOR_WRITE`]
    /// into Redis on first [`StateProjector::write`] call.
    #[must_use]
    pub fn new(conn: ConnectionManager, brief_id: BriefId) -> Self {
        Self {
            conn,
            brief_id,
            lua_sha: None,
        }
    }

    /// Lazy-load [`LUA_PROJECTOR_WRITE`] into Redis via `SCRIPT LOAD` on
    /// the first call; return the cached SHA on subsequent calls.
    async fn ensure_lua_sha(&mut self) -> Result<String, StateProjectorError> {
        if let Some(s) = &self.lua_sha {
            return Ok(s.clone());
        }
        let loaded: String = redis::cmd("SCRIPT")
            .arg("LOAD")
            .arg(LUA_PROJECTOR_WRITE)
            .query_async(&mut self.conn)
            .await
            .map_err(|e| StateProjectorError::Backend {
                detail: e.to_string(),
            })?;
        self.lua_sha = Some(loaded.clone());
        Ok(loaded)
    }

    /// Handle the `Ok` path of an EVALSHA write: emit the debug log and,
    /// on a terminal state, best-effort prune the brief from the projector
    /// streams-discovery set per #1393 and from the per-repo in-flight index.
    async fn handle_write_ok(
        &mut self,
        record: &BriefStateRecord,
        last_trace_id: &str,
    ) -> Result<(), StateProjectorError> {
        tracing::debug!(brief = %self.brief_id.0, last_trace_id = %last_trace_id, "projector write committed");
        // Best-effort prunes on terminal state — the atomic three-key write
        // already committed; srem misses leave stale entries that are tolerated.
        if matches!(
            record.state,
            BriefState::Shipped | BriefState::Failed { .. }
        ) {
            // #1393: projector streams-set srem (symmetric to spawner sadd).
            let pruned: redis::RedisResult<i64> = self
                .conn
                .srem(
                    orchestrator_observe::projector::STREAMS_SET_KEY,
                    self.brief_id.0.as_str(),
                )
                .await;
            if let Err(e) = pruned {
                tracing::warn!(brief = %self.brief_id.0, error = %e, "projector streams-set prune (srem) failed; stale set entry left — projector tolerates it");
            }
            // INV-brief_state_stream-repo-inflight-index: repo in-flight srem.
            self.srem_repo_inflight().await;
        }
        Ok(())
    }

    /// Best-effort srem of this brief from the per-repo in-flight index on
    /// terminal state. Re-reads the brief body to recover the target_repo slug;
    /// a GET/parse miss logs at warn and leaves a stale entry (the S2b reader
    /// tolerates slightly-stale `in_flight` — RFC §4).
    async fn srem_repo_inflight(&mut self) {
        let body_raw: Option<String> = match self.conn.get(self.brief_id.key_body()).await {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!(brief = %self.brief_id.0, error = %e, "repo inflight srem: body GET failed; stale entry left — reader tolerates it");
                return;
            }
        };
        let Some(raw) = body_raw else {
            tracing::warn!(brief = %self.brief_id.0, "repo inflight srem: body key absent; stale entry left — reader tolerates it");
            return;
        };
        let brief: Brief = match serde_json::from_str(&raw) {
            Ok(b) => b,
            Err(e) => {
                tracing::warn!(brief = %self.brief_id.0, error = %e, "repo inflight srem: body parse failed; stale entry left — reader tolerates it");
                return;
            }
        };
        let Some(repo) = brief.target_repo() else {
            return;
        };
        let key = orchestrator_observe::projector::repo_inflight_key(&repo.slug());
        if let Err(e) = self
            .conn
            .srem::<_, _, i64>(&key, self.brief_id.0.as_str())
            .await
        {
            tracing::warn!(brief = %self.brief_id.0, error = %e, "repo inflight srem failed; stale entry left — reader tolerates it");
        }
    }
}

#[async_trait]
impl StateProjector for RedisStateProjector {
    async fn write(
        &mut self,
        record: &BriefStateRecord,
        last_trace_id: &str,
    ) -> Result<(), StateProjectorError> {
        let json = serde_json::to_string(record).map_err(|e| StateProjectorError::LuaFailed {
            detail: e.to_string(),
        })?;
        let state_log_key = self.brief_id.key_state_log();
        let state_key = self.brief_id.key_state();
        let cursor_key = self.brief_id.key_state_projector_cursor();
        let sha = self.ensure_lua_sha().await?;
        let result: redis::RedisResult<i64> = redis::cmd("EVALSHA")
            .arg(&sha)
            .arg(3)
            .arg(&state_log_key)
            .arg(&state_key)
            .arg(&cursor_key)
            .arg(json)
            .arg(last_trace_id)
            .query_async(&mut self.conn)
            .await;
        match result {
            Ok(_) => self.handle_write_ok(record, last_trace_id).await,
            Err(e) => Err(parse_terminal_guard_rejection(
                self.brief_id.0.as_str(),
                &e.to_string(),
            )),
        }
    }
}

/// Parse a Redis error reply from EVALSHA into the appropriate
/// [`StateProjectorError`] variant. The Lua `redis.error_reply('TERMINAL_GUARD
/// ' .. existing .. ' ' .. incoming)` surfaces through redis-rs as
/// `TERMINAL_GUARD: <existing> <incoming>` — the driver formats `-ERR` reply
/// categories with a colon separator between the first word and the rest.
/// Both `TERMINAL_GUARD ...` and `TERMINAL_GUARD: ...` shapes route into the
/// structured rejection variant; anything else is a backend error.
fn parse_terminal_guard_rejection(brief_id: &str, detail: &str) -> StateProjectorError {
    if let Some((_, suffix)) = detail.split_once("TERMINAL_GUARD") {
        let cleaned = suffix.trim_start_matches([':', ' ']);
        let mut tokens = cleaned.split_whitespace();
        StateProjectorError::TerminalGuardRejected {
            existing_state_kind: tokens.next().unwrap_or("").to_string(),
            attempted_state_kind: tokens.next().unwrap_or("").to_string(),
        }
    } else {
        tracing::warn!(brief = %brief_id, error = %detail, "projector write failed at EVALSHA — transient retry expected");
        StateProjectorError::Backend {
            detail: detail.to_string(),
        }
    }
}

/// Read the latest `BriefStateRecord` for a brief from Redis.
///
/// The FSM writes records through [`RedisStateProjector`] to the
/// `agentry:brief:{id}:state` key (atomic three-key write at
/// [`LUA_PROJECTOR_WRITE`]). This function is the symmetric reader —
/// returns `Ok(None)` when the key is missing (brief dispatched but no
/// state transition has fired yet, or the brief never existed), and
/// `Ok(Some(record))` when the projector has written.
///
/// Required by the v2-finale daemon-collapse work (#539): the team-
/// orchestration loop in `daemon::handle_brief` must observe FSM state
/// each iteration instead of carrying parallel in-process accumulators
/// (`shipped_roles`, `reworks_used`). The synthesis pure-projection
/// invariant — "a brief's progression at any moment is fully derivable
/// from `(BriefState, TeamTopology, trace stream)`" — depends on this
/// read path being available outside the daemon-resume boot scan.
///
/// Malformed JSON returns `Err(StateProjectorError::LuaFailed)` — the
/// error variant is reused for any payload-shape failure since this
/// signals projector-side corruption (the writer is the only producer
/// of this key).
pub async fn read_brief_state(
    conn: &mut ConnectionManager,
    brief_id: &BriefId,
) -> Result<Option<BriefStateRecord>, StateProjectorError> {
    let state_key = brief_id.key_state();
    let raw: Option<String> =
        conn.get(&state_key)
            .await
            .map_err(|e| StateProjectorError::Backend {
                detail: e.to_string(),
            })?;
    let Some(raw) = raw else {
        return Ok(None);
    };
    let record: BriefStateRecord =
        serde_json::from_str(&raw).map_err(|e| StateProjectorError::LuaFailed {
            detail: format!("malformed state record at {state_key}: {e}"),
        })?;
    Ok(Some(record))
}

/// Production [`TraceWriter`] adapter. Wraps a Redis
/// [`ConnectionManager`] and fires the compound trace + delivery write
/// on every call.
///
/// `#[derive(Clone)]` is the load-bearing shape per RFC v4 council
/// CP-8: `ConnectionManager` is itself `Clone` (its internals are
/// `Arc`-multiplexed), so a per-call clone is cheap and removes the
/// need for `Arc<Mutex<TraceWriter>>` anywhere in the codebase.
#[derive(Clone)]
pub struct RedisTraceWriter {
    conn: ConnectionManager,
}

impl RedisTraceWriter {
    /// Construct from a `ConnectionManager`. The manager is moved in;
    /// the writer owns its clone for the lifetime of the instance.
    #[must_use]
    pub fn new(conn: ConnectionManager) -> Self {
        Self { conn }
    }
}

#[async_trait]
impl TraceWriter for RedisTraceWriter {
    async fn append(
        &mut self,
        brief: &BriefId,
        agent_id: &str,
        event: &Event,
    ) -> Result<(), EventSourceError> {
        // Load-bearing first: trace stream is the authoritative event
        // log. Failure short-circuits via `?` and surfaces to the
        // caller as `EventSourceError::Backend`.
        orchestrator_infra::redis_io::append_trace(&mut self.conn, brief, agent_id, event)
            .await
            .map_err(|e| EventSourceError::Backend {
                detail: e.to_string(),
            })?;
        // Best-effort projection: delivery::record only mutates state
        // for a handful of payload shapes; every other event is a
        // no-op. A transient failure here is logged and swallowed so
        // a brief never crashes on a projection write.
        if let Err(e) = delivery::record(&mut self.conn, brief, agent_id, event).await {
            tracing::warn!(
                brief = %brief,
                error = %e,
                "RedisTraceWriter::append: delivery::record failed (best-effort, swallowed)"
            );
        }
        Ok(())
    }
}

/// Production [`TraceReader`] adapter. Wraps a Redis
/// [`ConnectionManager`] and delegates each `read_range` call to
/// [`orchestrator_infra::redis_io::read_trace_range`], which returns
/// already-decoded `(agent_id, Event)` pairs.
///
/// `#[derive(Clone)]` mirrors `RedisTraceWriter`: per-call clone of
/// the Arc-multiplexed `ConnectionManager` is cheap and removes any
/// need for `Arc<Mutex<TraceReader>>` workspace-wide.
#[derive(Clone)]
pub struct RedisTraceReader {
    conn: ConnectionManager,
}

impl RedisTraceReader {
    /// Construct from a `ConnectionManager`.
    #[must_use]
    pub fn new(conn: ConnectionManager) -> Self {
        Self { conn }
    }
}

#[async_trait]
impl TraceReader for RedisTraceReader {
    async fn read_range(
        &mut self,
        brief: &BriefId,
        count: usize,
    ) -> Result<Vec<(String, Event)>, EventSourceError> {
        orchestrator_infra::redis_io::read_trace_range(&mut self.conn, brief, count)
            .await
            .map_err(|e| EventSourceError::Backend {
                detail: e.to_string(),
            })
    }
}

/// Production adapter that satisfies both [`DolEmitPort`] and
/// [`DolRecordPort`] over a single Redis [`ConnectionManager`]. RFC v4
/// step 7 — the dispatch-on-landing reducer's emit-side + record-side
/// surfaces both back onto the same Redis instance; one adapter type
/// implementing both traits avoids two connections / two clones for a
/// pair that always run together. `#[derive(Clone)]` mirrors
/// `RedisTraceWriter` so per-brief callers can hold a cheap refcount-
/// bump clone.
#[derive(Clone)]
pub struct RedisDolAdapter {
    conn: ConnectionManager,
    /// Cached SHA from `SCRIPT LOAD` of [`LUA_DOL_EMIT_ATOMIC`].
    /// `None` until the first `try_emit_meta_verdict` call. Each
    /// `Clone` carries its own `Option<String>`; the underlying
    /// Redis-side script cache is keyed by sha and shared, so the
    /// redundant `SCRIPT LOAD` across clones is a cheap no-op.
    lua_emit_sha: Option<String>,
}

impl RedisDolAdapter {
    /// Construct from a `ConnectionManager`.
    #[must_use]
    pub fn new(conn: ConnectionManager) -> Self {
        Self {
            conn,
            lua_emit_sha: None,
        }
    }

    /// Execute [`LUA_DOL_EMIT_ATOMIC`] via EVALSHA, lazy-loading the
    /// SHA on first call. Surfaces the raw `redis::Value` so the
    /// caller can match on Int(0) / BulkString without losing
    /// reply-shape discrimination. NOSCRIPT recovery is handled at
    /// the caller via a single retry after clearing the cached SHA.
    async fn eval_atomic_emit(
        &mut self,
        claim_key: &str,
        stream_key: &str,
        body: &str,
    ) -> std::result::Result<redis::Value, redis::RedisError> {
        let sha = match &self.lua_emit_sha {
            Some(s) => s.clone(),
            None => {
                let loaded: String = redis::cmd("SCRIPT")
                    .arg("LOAD")
                    .arg(LUA_DOL_EMIT_ATOMIC)
                    .query_async(&mut self.conn)
                    .await?;
                self.lua_emit_sha = Some(loaded.clone());
                loaded
            }
        };
        redis::cmd("EVALSHA")
            .arg(&sha)
            .arg(2)
            .arg(claim_key)
            .arg(stream_key)
            .arg(body)
            .query_async(&mut self.conn)
            .await
    }
}

/// True when `e` is the `NOSCRIPT` reply Redis returns from EVALSHA
/// when the script cache has been flushed (`SCRIPT FLUSH`, restart,
/// or replication failover) since our last SCRIPT LOAD. The caller
/// recovers by clearing the cached SHA and retrying with a fresh
/// SCRIPT LOAD; a second NOSCRIPT after a fresh load is structural
/// and surfaces as a backend error.
fn is_noscript_error(e: &redis::RedisError) -> bool {
    e.kind() == redis::ErrorKind::NoScriptError
}

/// Lua script body for the atomic DOL meta-verdict emission. Loaded
/// into Redis via `SCRIPT LOAD` on first use and invoked via `EVALSHA`
/// thereafter.
///
/// `KEYS`:
///   1. claim-marker key (`agentry:meta_verdict:emitted:<meta_id>`)
///   2. verdict stream key (`agentry:verdicts`)
///
/// `ARGV`:
///   1. JSON-serialised `Verdict` body
///
/// Returns the XADD entry id (string `<ms>-<seq>`) on `FirstClaim`,
/// or the integer `0` on `AlreadyClaimed`. The `SET NX EX` and the
/// `XADD` execute under Redis EVAL atomicity — either both land or
/// neither does. Closes the SETNX-then-XADD race window tracked by
/// #1038.
pub const LUA_DOL_EMIT_ATOMIC: &str = r#"
local claimed = redis.call('SET', KEYS[1], '1', 'NX', 'EX', 86400)
if not claimed then
  return 0
end
local id = redis.call('XADD', KEYS[2], '*', 'verdict', ARGV[1])
return id
"#;

#[async_trait]
impl DolEmitPort for RedisDolAdapter {
    async fn try_emit_meta_verdict(
        &mut self,
        meta_id: &str,
        verdict: &Verdict,
    ) -> Result<EmitGuardOutcome, DolError> {
        let claim_key = format!("agentry:meta_verdict:emitted:{meta_id}");
        let stream_key = orchestrator_infra::redis_io::STREAM_VERDICTS;
        let body = serde_json::to_string(verdict)?;

        // First attempt: lazy-load the SHA if absent, then EVALSHA. On
        // NOSCRIPT (Redis script cache flushed by SCRIPT FLUSH, restart,
        // or replication failover between our last load and now), clear
        // the cached SHA and retry once. A second NOSCRIPT after a fresh
        // SCRIPT LOAD is structural and surfaces as Backend.
        let reply = match self.eval_atomic_emit(&claim_key, stream_key, &body).await {
            Ok(v) => v,
            Err(e) if is_noscript_error(&e) => {
                self.lua_emit_sha = None;
                self.eval_atomic_emit(&claim_key, stream_key, &body).await?
            }
            Err(e) => return Err(e.into()),
        };

        // EVALSHA returns the XADD entry id (bulk string) on FirstClaim
        // or the integer 0 on AlreadyClaimed. Match the redis::Value
        // shape rather than collapsing through an intermediate enum so
        // the discrimination stays at the EVAL boundary.
        match reply {
            redis::Value::Int(0) => Ok(EmitGuardOutcome::AlreadyClaimed),
            redis::Value::BulkString(bytes) => {
                let verdict_stream_id = String::from_utf8(bytes)
                    .map_err(|e| DolError::Backend(format!("XADD id not UTF-8: {e}")))?;
                Ok(EmitGuardOutcome::FirstClaim { verdict_stream_id })
            }
            other => Err(DolError::Backend(format!(
                "unexpected EVALSHA reply shape for LUA_DOL_EMIT_ATOMIC: {other:?}"
            ))),
        }
    }

    async fn cleanup_meta_keys(&mut self, meta_id: &str) -> Result<(), DolError> {
        let bid = BriefId(meta_id.to_string());
        let verdicts_key = bid.key_children_verdicts();
        let pending_key = bid.key_children_pending();
        let verifier_pending_key = bid.key_verifier_pending();
        let verifier_verdict_key = bid.key_verifier_verdict();
        let _: () = self.conn.del(&verdicts_key).await?;
        let _: () = self.conn.del(&pending_key).await?;
        let _: () = self.conn.del(&verifier_pending_key).await?;
        let _: () = self.conn.del(&verifier_verdict_key).await?;
        Ok(())
    }
}

#[async_trait]
impl DolRecordPort for RedisDolAdapter {
    async fn record_child_verdict(
        &mut self,
        meta_id: &str,
        brief_id: &BriefId,
        verdict: &Verdict,
    ) -> Result<Option<i64>, DolError> {
        let meta_bid = BriefId(meta_id.to_string());
        let pending_key = meta_bid.key_children_pending();
        let verdicts_key = meta_bid.key_children_verdicts();
        let verdict_json = serde_json::to_string(verdict)?;
        let removed: i64 = self.conn.srem(&pending_key, brief_id.0.as_str()).await?;
        if removed == 0 {
            return Ok(None);
        }
        let _: () = self
            .conn
            .rpush(&verdicts_key, verdict_json.as_str())
            .await?;
        let pending: i64 = self.conn.scard(&pending_key).await?;
        Ok(Some(pending))
    }

    async fn record_verifier_verdict(
        &mut self,
        meta_id: &str,
        verdict: &Verdict,
    ) -> Result<(), DolError> {
        let meta_bid = BriefId(meta_id.to_string());
        let verdict_key = meta_bid.key_verifier_verdict();
        let pending_key = meta_bid.key_verifier_pending();
        let verdict_json = serde_json::to_string(verdict)?;
        let _: () = self.conn.set(&verdict_key, verdict_json.as_str()).await?;
        let _: () = self.conn.del(&pending_key).await?;
        Ok(())
    }
}
