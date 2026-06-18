//! Redis operations: brief submission, stream reads, verdict appends, trace writes.

use crate::{Error, RedisConfig, Result};
use base64::Engine;
use orchestrator_types::lifecycle::MAXIMUM_ATTEMPT_CAP;
use orchestrator_types::{
    daemon_liveness_key, parse_profile_toml, pending_redeploy_key, pending_topology_apply_key,
    topology_parked_key, AgentRole, Brief, BriefId, DaemonLiveness, Event, PendingRedeploy,
    PendingTopologyApply, Profile, ProfileParseError, Project, ProjectSlug, ReviewFinding,
    RoleName, Severity, TargetRepo, TeamName, TeamTopology, ToolPack, Ts, Verdict, VersionedRef,
};
use redis::aio::{ConnectionManager, ConnectionManagerConfig};
use redis::AsyncCommands;
use serde::{Deserialize, Serialize};
use std::str::FromStr;
use std::time::Duration;

/// Stream names.
pub const STREAM_BRIEFS: &str = "agentry:briefs";
pub const STREAM_VERDICTS: &str = "agentry:verdicts";

/// Persisted intake cursor: the last `agentry:briefs` stream id consumed by
/// the daemon intake loop. Resolved at boot (GET) so a restart resumes after
/// the last consumed brief instead of from a bare unpersisted `"$"`, which
/// silently drops any brief XADDed in the daemon's boot/down window (#712).
/// Absent key ⇒ first-ever boot ⇒ default to `"$"` (only-new); never `"0-0"`.
pub const STREAM_INTAKE_CURSOR_KEY: &str = "agentry:cursor:intake";

/// Open a Redis connection manager from typed `RedisConfig`.
///
/// Uses `ConnectionManager::new_with_config` so the connect-phase and
/// per-operation response timeouts are explicit, not redis-rs defaults.
/// The defaults (1s connect / 500ms response) cause silent `Ok(None)`
/// returns from blocking `XREAD BLOCK 0` calls — the root cause of
/// brief orphaning per #580. Canonical defaults (5s / 10s) mirror
/// `qbot-core/crates/adapters/redis/src/connection.rs`; both knobs are
/// overridable via figment (`AGENTRY_REDIS__CONNECTION_TIMEOUT_MS`,
/// `AGENTRY_REDIS__RESPONSE_TIMEOUT_MS`).
pub async fn connect(redis_cfg: &RedisConfig) -> Result<ConnectionManager> {
    let client = redis::Client::open(redis_cfg.url.as_str())?;
    let config = ConnectionManagerConfig::new()
        .set_connection_timeout(Duration::from_millis(redis_cfg.connection_timeout_ms))
        .set_response_timeout(Duration::from_millis(redis_cfg.response_timeout_ms));
    let conn = ConnectionManager::new_with_config(client, config).await?;
    Ok(conn)
}

/// Submit a brief to the `agentry:briefs` stream. Returns the Redis stream id.
///
/// As a side effect:
/// * stashes the full brief body at `agentry:brief:<id>:body` so the DOL
///   composer (see `daemon::compose_meta_verdict`) can replay it without
///   scanning the stream.
/// * if the brief carries `parent_brief = Some(meta_id)`, registers it in the
///   meta-brief's `agentry:brief:<meta_id>:children_pending` set BEFORE the
///   XADD so the daemon can never observe the child reaching terminal verdict
///   while the set is missing the entry.
pub async fn submit_brief(conn: &mut ConnectionManager, brief: &Brief) -> Result<String> {
    let body = serde_json::to_string(brief)?;

    let body_key = brief.id.key_body();
    let _: () = conn.set(&body_key, body.as_str()).await?;

    if let Some(meta_id) = &brief.parent_brief {
        let pending_key = meta_id.key_children_pending();
        let _: () = conn.sadd(&pending_key, brief.id.0.as_str()).await?;
    }

    let id: String = redis::cmd("XADD")
        .arg(STREAM_BRIEFS)
        .arg("MAXLEN")
        .arg("~")
        .arg(10000)
        .arg("*")
        .arg(&[("brief", body.as_str())])
        .query_async(conn)
        .await?;
    Ok(id)
}

/// Fetch a previously-submitted brief by id. Reads the body stashed at
/// `agentry:brief:<id>:body` by `submit_brief`. Used by the DOL composer to
/// replay a meta-brief's payload (notably its `success_criteria`) when its
/// last child resolves.
pub async fn fetch_brief_body(conn: &mut ConnectionManager, brief_id: &str) -> Result<Brief> {
    let key = BriefId(brief_id.to_string()).key_body();
    let raw: Option<String> = conn.get(&key).await?;
    let raw = raw.ok_or_else(|| crate::Error::NotFound {
        kind: "brief",
        key: key.clone(),
    })?;
    Ok(serde_json::from_str(&raw)?)
}

/// Append an event to a brief's trace stream.
pub async fn append_trace(
    conn: &mut ConnectionManager,
    brief: &BriefId,
    agent_id: &str,
    event: &Event,
) -> Result<()> {
    let body = serde_json::to_string(event)?;
    let stream = brief.key_trace();
    let _: String = conn
        .xadd(
            &stream,
            "*",
            &[("agent", agent_id), ("event", body.as_str())],
        )
        .await?;
    Ok(())
}

/// Read up to `count` entries from a brief's trace stream
/// (`agentry:brief:{id}:trace`) via `XRANGE`, decode each entry's
/// `agent` + `event` fields, and return them as `(agent_id, Event)`
/// pairs. Entries whose `event` payload fails to deserialise as an
/// `orchestrator_types::Event` are silently skipped — preserving the
/// pre-extraction daemon-side policy (a malformed trace entry is a
/// poison pill, not a brief-fatal error).
///
/// Returns domain types only; the raw `redis::streams::StreamRangeReply`
/// stays inside this function so the orchestrator-infra → caller
/// boundary does not leak the `redis` crate's stream-reply shape. This
/// is the doctrine-correct shape per `RFC-orchestrator-runtime-cleavage.md`
/// §cfdb rules row `arch-ban-redis-streams-in-application.cypher`
/// (deferred ban — but new pub surfaces must not add to its violator
/// list).
///
/// RFC v4 step 4: extracted from `daemon::messages_by_role_from_trace`
/// so the raw `xrange_count` call + the decode loop live in the infra
/// layer where every other Redis I/O primitive lives. The transient
/// connection-error policy stays with the caller — the caller decides
/// whether a warn + empty fallback is acceptable (today: yes) or
/// whether a `?` propagation is the right shape (future: a per-call
/// decision).
pub async fn read_trace_range(
    conn: &mut ConnectionManager,
    brief: &BriefId,
    count: usize,
) -> Result<Vec<(String, Event)>> {
    let stream = brief.key_trace();
    let reply: redis::streams::StreamRangeReply =
        conn.xrange_count(&stream, "-", "+", count).await?;
    let mut entries: Vec<(String, Event)> = Vec::with_capacity(reply.ids.len());
    for entry in reply.ids {
        let agent_id = entry
            .map
            .get("agent")
            .and_then(redis_value_as_str)
            .unwrap_or_default();
        let body = entry
            .map
            .get("event")
            .and_then(redis_value_as_str)
            .unwrap_or_default();
        let Ok(ev) = serde_json::from_str::<Event>(&body) else {
            continue;
        };
        entries.push((agent_id, ev));
    }
    Ok(entries)
}

/// Read up to `count` entries from a brief's trace stream in **reverse
/// chronological order** (newest first) via `XREVRANGE`. Same decode-loop and
/// skip-malformed policy as [`read_trace_range`]: entries whose `event`
/// payload fails to deserialise are silently skipped.
///
/// Used by the compile-oracle footprint detector, which scans backwards from
/// the most recent event to locate the last coder write-pass spawn event and
/// then counts query-surface ToolCall events within that window.
pub async fn read_trace_range_rev(
    conn: &mut ConnectionManager,
    brief: &BriefId,
    count: usize,
) -> Result<Vec<(String, Event)>> {
    let stream = brief.key_trace();
    let reply: redis::streams::StreamRangeReply =
        conn.xrevrange_count(&stream, "+", "-", count).await?;
    let mut entries: Vec<(String, Event)> = Vec::with_capacity(reply.ids.len());
    for entry in reply.ids {
        let agent_id = entry
            .map
            .get("agent")
            .and_then(redis_value_as_str)
            .unwrap_or_default();
        let body = entry
            .map
            .get("event")
            .and_then(redis_value_as_str)
            .unwrap_or_default();
        let Ok(ev) = serde_json::from_str::<Event>(&body) else {
            continue;
        };
        entries.push((agent_id, ev));
    }
    Ok(entries)
}

/// Domain-shaped Redis stream entry. Carries the entry id + field map
/// (preserving `redis::Value` for fields whose decoding the caller
/// owns). Wraps `redis::streams::StreamId` so application-layer
/// callers never need to import `redis::streams::*` directly — the
/// `arch-ban-redis-streams-in-application.cypher` fence makes that a
/// hard rule, and the `xrange`/`xrevrange_count`/`xread_block`
/// helpers below all return `StreamEntry` for that reason.
#[derive(Debug, Clone)]
pub struct StreamEntry {
    /// Redis stream entry id (`<ms>-<seq>`).
    pub id: String,
    /// Field map of the entry; `redis_value_as_str` decodes the
    /// common string-typed fields.
    pub fields: std::collections::HashMap<String, redis::Value>,
}

fn stream_id_to_entry(entry: redis::streams::StreamId) -> StreamEntry {
    let mut fields = std::collections::HashMap::new();
    for (k, v) in entry.map {
        fields.insert(k, v);
    }
    StreamEntry {
        id: entry.id,
        fields,
    }
}

/// `XRANGE stream start end` returning domain-shaped [`StreamEntry`]
/// rows. Use this instead of touching `redis::streams::*` types
/// directly per the `arch-ban-redis-streams-in-application` fence.
pub async fn xrange(
    conn: &mut ConnectionManager,
    stream: &str,
    start: &str,
    end: &str,
) -> Result<Vec<StreamEntry>> {
    let reply: redis::streams::StreamRangeReply = conn.xrange(stream, start, end).await?;
    Ok(reply.ids.into_iter().map(stream_id_to_entry).collect())
}

/// `XREVRANGE stream max min COUNT count` returning domain-shaped
/// [`StreamEntry`] rows in reverse-chronological order.
pub async fn xrevrange_count(
    conn: &mut ConnectionManager,
    stream: &str,
    max: &str,
    min: &str,
    count: usize,
) -> Result<Vec<StreamEntry>> {
    let reply: redis::streams::StreamRangeReply =
        conn.xrevrange_count(stream, max, min, count).await?;
    Ok(reply.ids.into_iter().map(stream_id_to_entry).collect())
}

/// `XRANGE stream start end COUNT count` returning domain-shaped
/// [`StreamEntry`] rows.
pub async fn xrange_count(
    conn: &mut ConnectionManager,
    stream: &str,
    start: &str,
    end: &str,
    count: usize,
) -> Result<Vec<StreamEntry>> {
    let reply: redis::streams::StreamRangeReply =
        conn.xrange_count(stream, start, end, count).await?;
    Ok(reply.ids.into_iter().map(stream_id_to_entry).collect())
}

/// One per-stream group of entries returned by [`xread_block`].
#[derive(Debug, Clone)]
pub struct StreamRead {
    /// Stream key the entries came from.
    pub stream: String,
    /// Entries in arrival order.
    pub entries: Vec<StreamEntry>,
}

/// `XREAD BLOCK block_ms COUNT count STREAMS … …` returning domain-
/// shaped [`StreamRead`] groups. `cursors` aligns one-to-one with
/// `streams`. Returns `Ok(None)` when the block timed out with no new
/// entries (preserves the caller's "keep polling" loop semantics).
pub async fn xread_block(
    conn: &mut ConnectionManager,
    streams: &[&str],
    cursors: &[&str],
    block_ms: usize,
    count: usize,
) -> Result<Option<Vec<StreamRead>>> {
    let opts = redis::streams::StreamReadOptions::default()
        .block(block_ms)
        .count(count);
    let reply: Option<redis::streams::StreamReadReply> =
        conn.xread_options(streams, cursors, &opts).await?;
    let Some(reply) = reply else {
        return Ok(None);
    };
    let mut groups = Vec::with_capacity(reply.keys.len());
    for k in reply.keys {
        groups.push(StreamRead {
            stream: k.key,
            entries: k.ids.into_iter().map(stream_id_to_entry).collect(),
        });
    }
    Ok(Some(groups))
}

/// Atomic SETNX-with-EX claim. Returns `true` when the claim won
/// (the key was newly set with a `ttl_secs` TTL); `false` when the
/// key already existed. Wraps the `SET key val NX EX secs` pattern
/// so application-layer callers don't reach for `redis::cmd("SET")`
/// per the `arch-ban-raw-redis-cmd-outside-adapter` cfdb fence (#1037).
pub async fn set_nx_ex(
    conn: &mut ConnectionManager,
    key: &str,
    value: &str,
    ttl_secs: u64,
) -> Result<bool> {
    let reply: Option<String> = redis::cmd("SET")
        .arg(key)
        .arg(value)
        .arg("NX")
        .arg("EX")
        .arg(ttl_secs)
        .query_async(conn)
        .await?;
    Ok(reply.is_some())
}

/// Atomic compare-and-delete via Lua. Returns `true` when the key was
/// deleted (its stored value matched `expected`), `false` when the value
/// did not match or the key was absent. Use for releasing a SETNX claim
/// owned by `expected` without risk of deleting a different holder's key
/// in a TTL-expiry + reacquisition race.
pub async fn compare_and_delete(
    conn: &mut ConnectionManager,
    key: &str,
    expected: &str,
) -> Result<bool> {
    let script = r"
        if redis.call('GET', KEYS[1]) == ARGV[1] then
            return redis.call('DEL', KEYS[1])
        else
            return 0
        end
    ";
    let n: i64 = redis::Script::new(script)
        .key(key)
        .arg(expected)
        .invoke_async(conn)
        .await?;
    Ok(n > 0)
}

/// `XADD <stream> MAXLEN ~ <cap> * <field-pairs>` — appends one
/// entry with a soft-capped MAXLEN trim. Returns the new entry's
/// stream id (`<ms>-<seq>`). Use this when MAXLEN trimming is
/// needed (`AsyncCommands::xadd` has no MAXLEN form).
pub async fn xadd_capped(
    conn: &mut ConnectionManager,
    stream: &str,
    maxlen: i64,
    field_pairs: &[(&str, &str)],
) -> Result<String> {
    let mut cmd = redis::cmd("XADD");
    cmd.arg(stream).arg("MAXLEN").arg("~").arg(maxlen).arg("*");
    for (k, v) in field_pairs {
        cmd.arg(*k).arg(*v);
    }
    let id: String = cmd.query_async(conn).await?;
    Ok(id)
}

/// `XTRIM <stream> MAXLEN <cap>` — exact-cap trim (no `~`). Returns
/// the number of entries deleted. Use when the caller needs
/// guaranteed-exact trim semantics (e.g. `maxlen = 0` for full prune
/// in `cli_abort::prune_trace_streams`).
pub async fn xtrim_exact(conn: &mut ConnectionManager, stream: &str, maxlen: i64) -> Result<i64> {
    let deleted: i64 = redis::cmd("XTRIM")
        .arg(stream)
        .arg("MAXLEN")
        .arg(maxlen)
        .query_async(conn)
        .await?;
    Ok(deleted)
}

/// `SCAN cursor MATCH <pattern> COUNT <count>` — fully drains the
/// cursor and returns all matching keys. Wraps the cursor-iteration
/// loop so application-layer callers don't open their own
/// `redis::cmd("SCAN")` invocation. Order of returned keys is
/// Redis-defined (no stability guarantee). Per Redis SCAN
/// guarantees, the same key MAY appear in the returned vector more
/// than once during a concurrent rehash; callers that need
/// uniqueness should deduplicate (e.g. collect into `HashSet`).
pub async fn scan_match(
    conn: &mut ConnectionManager,
    pattern: &str,
    count: usize,
) -> Result<Vec<String>> {
    let mut keys = Vec::new();
    let mut cursor: u64 = 0;
    loop {
        let (next, batch): (u64, Vec<String>) = redis::cmd("SCAN")
            .arg(cursor)
            .arg("MATCH")
            .arg(pattern)
            .arg("COUNT")
            .arg(count)
            .query_async(conn)
            .await?;
        keys.extend(batch);
        if next == 0 {
            break;
        }
        cursor = next;
    }
    Ok(keys)
}

/// 30-day TTL for the failure-motive key, matching the terminal-brief TTL in
/// `lifecycle_driver::TERMINAL_BRIEF_TTL_SECONDS`. Single source for the
/// infra layer; callers in the runtime layer use the lifecycle_driver constant
/// for the cleanup sweep.
const MOTIVE_TTL_SECONDS: u64 = 30 * 24 * 60 * 60;

/// Wire payload for the failure-motive key. Private: callers read it back as
/// `serde_json::Value` (or a mirrored struct); the struct is the serialization
/// contract, not a public API surface.
///
/// Carries only Blocker-severity findings (Warns are filtered at write time);
/// the cause classification slug (from the verdict's `reason` field); and the
/// timestamp of the round's verdict.
#[derive(Serialize, Deserialize)]
struct FailureMotivePayload {
    findings: Vec<ReviewFinding>,
    cause: Option<String>,
    at: Ts,
}

/// Upsert the failure-motive record at `agentry:brief:{id}:motive`.
///
/// Filters `findings` to Blocker severity, pairs them with the cause
/// classification and round timestamp, serialises as JSON, and writes with a
/// 30-day TTL (SET then EXPIRE — latest-round-wins; no atomic LUA needed
/// because a concurrent overwrite by a later round is the correct outcome).
///
/// Returns `Result<()>`. The caller MUST log and swallow any `Err` — a
/// failed motive write must never block or fail any brief step.
pub async fn upsert_failure_motive(
    conn: &mut ConnectionManager,
    brief_id: &BriefId,
    findings: &[ReviewFinding],
    cause: Option<&str>,
    at: Ts,
) -> Result<()> {
    let blockers: Vec<ReviewFinding> = findings
        .iter()
        .filter(|f| f.severity == Severity::Blocker)
        .cloned()
        .collect();
    let payload = FailureMotivePayload {
        findings: blockers,
        cause: cause.map(String::from),
        at,
    };
    let body = serde_json::to_string(&payload)?;
    let key = brief_id.key_motive();
    let _: () = conn.set(&key, body.as_str()).await?;
    let _: i64 = conn.expire(&key, MOTIVE_TTL_SECONDS as i64).await?;
    Ok(())
}

/// Append a verdict to the verdicts stream.
pub async fn append_verdict(conn: &mut ConnectionManager, v: &Verdict) -> Result<String> {
    let body = serde_json::to_string(v)?;
    let id: String = conn
        .xadd(STREAM_VERDICTS, "*", &[("verdict", body.as_str())])
        .await?;
    Ok(id)
}

/// Fetch an agent role by versioned ref.
pub async fn fetch_role(
    conn: &mut ConnectionManager,
    name: &RoleName,
    version: u32,
) -> Result<AgentRole> {
    let key = format!("agentry:role:{}:v{}", name.0, version);
    let raw: Option<String> = conn.get(&key).await?;
    let raw = raw.ok_or_else(|| Error::NotFound {
        kind: "role",
        key: key.clone(),
    })?;
    Ok(serde_json::from_str(&raw)?)
}

/// Fetch a project record by slug. Project records are keyed
/// `agentry:project:<slug>` and are not versioned.
pub async fn fetch_project(conn: &mut ConnectionManager, slug: &str) -> Result<Project> {
    let key = format!("agentry:project:{slug}");
    let raw: Option<String> = conn.get(&key).await?;
    let raw = raw.ok_or_else(|| Error::NotFound {
        kind: "project",
        key: key.clone(),
    })?;
    Ok(serde_json::from_str(&raw)?)
}

/// Fetch a team topology by versioned ref.
pub async fn fetch_team(conn: &mut ConnectionManager, r: &VersionedRef) -> Result<TeamTopology> {
    let key = r.redis_key("team");
    let raw: Option<String> = conn.get(&key).await?;
    let raw = raw.ok_or_else(|| Error::NotFound {
        kind: "team",
        key: key.clone(),
    })?;
    Ok(serde_json::from_str(&raw)?)
}

/// Save a role.
pub async fn save_role(conn: &mut ConnectionManager, r: &AgentRole) -> Result<()> {
    let key = format!("agentry:role:{}:v{}", r.name.0, r.version);
    let body = serde_json::to_string(r)?;
    let _: () = conn.set(&key, body).await?;
    Ok(())
}

/// Reject a topology whose `max_retries` exceeds [`MAXIMUM_ATTEMPT_CAP`]
/// before any Redis write. Shared by the overwriting [`save_team`] (the seed
/// path) and the NX [`register_team_strict`] (the interactive CLI path) so an
/// over-budget topology can never land in the catalog by either route.
fn check_team_retry_cap(t: &TeamTopology) -> Result<()> {
    if t.max_retries > MAXIMUM_ATTEMPT_CAP {
        return Err(Error::Config(format!(
            "team {}:v{} declares max_retries={} which exceeds MAXIMUM_ATTEMPT_CAP={}",
            t.name.0, t.version, t.max_retries, MAXIMUM_ATTEMPT_CAP
        )));
    }
    Ok(())
}

/// Seed-time topology upsert: enforce the retry-cap fence, then OVERWRITE the
/// record at `agentry:team:<name>:v<version>` so the JSON source-of-truth is
/// applied on every seed/redeploy — exactly how role records are seeded via
/// [`save_role`]. This is the seed path; the interactive CLI uses the NX
/// [`register_team_strict`] instead, which leaves an existing body untouched.
pub async fn save_team(conn: &mut ConnectionManager, t: &TeamTopology) -> Result<()> {
    check_team_retry_cap(t)?;
    let key = format!("agentry:team:{}:v{}", t.name.0, t.version);
    let body = serde_json::to_string(t)?;
    let _: () = conn.set(&key, body).await?;
    Ok(())
}

/// Outcome of an atomic team register: a first-writer-wins write that does
/// NOT overwrite an existing key at the same `(name, version)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegisterOutcome {
    Registered,
    AlreadyExists,
}

/// Atomically register a team topology under `agentry:team:<name>:v<version>`
/// using `SET ... NX` semantics. Returns `Registered` if this call wrote the
/// key, `AlreadyExists` if the key was already present (the existing body is
/// untouched). Coexists with [`save_team`], which is overwriting and intended
/// for seed-time use.
///
/// Dispatch-time fence: rejects topologies whose `max_retries` exceeds
/// [`MAXIMUM_ATTEMPT_CAP`] BEFORE any Redis write, so an over-budget
/// topology never lands in the catalog.
pub async fn register_team_strict(
    conn: &mut ConnectionManager,
    t: &TeamTopology,
) -> Result<RegisterOutcome> {
    check_team_retry_cap(t)?;
    let key = format!("agentry:team:{}:v{}", t.name.0, t.version);
    let body = serde_json::to_string(t)?;
    let acquired: bool = redis::cmd("SET")
        .arg(&key)
        .arg(body)
        .arg("NX")
        .query_async(conn)
        .await?;
    if acquired {
        Ok(RegisterOutcome::Registered)
    } else {
        Ok(RegisterOutcome::AlreadyExists)
    }
}

/// Scan the team catalog and return every `(name, version)` pair currently
/// registered, sorted by name then version ascending.
pub async fn list_teams(conn: &mut ConnectionManager) -> Result<Vec<(TeamName, u32)>> {
    let mut out: Vec<(TeamName, u32)> = Vec::new();
    let mut cursor: u64 = 0;
    loop {
        let (next, batch): (u64, Vec<String>) = redis::cmd("SCAN")
            .arg(cursor)
            .arg("MATCH")
            .arg("agentry:team:*:v*")
            .arg("COUNT")
            .arg(100)
            .query_async(conn)
            .await?;
        for key in batch {
            if let Some((name, version)) = parse_versioned_key(&key, "team") {
                out.push((TeamName(name), version));
            }
        }
        cursor = next;
        if cursor == 0 {
            break;
        }
    }
    out.sort_by(|a, b| a.0 .0.cmp(&b.0 .0).then_with(|| a.1.cmp(&b.1)));
    Ok(out)
}

/// Save a tool pack under `agentry:tool_pack:<name>:v<version>`. Mirrors
/// [`save_role`] / [`save_team`]: overwrites any pre-existing key so seed
/// passes are idempotent.
pub async fn seed_pack(conn: &mut ConnectionManager, pack: &ToolPack) -> Result<()> {
    let key = format!("agentry:tool_pack:{}:v{}", pack.name, pack.version);
    let body = serde_json::to_string(pack)?;
    let _: () = conn.set(&key, body).await?;
    Ok(())
}

/// Fetch a previously-seeded tool pack by `(name, version)`. Returns
/// [`Error::NotFound`] when the key is absent.
pub async fn fetch_pack(
    conn: &mut ConnectionManager,
    name: &str,
    version: u32,
) -> Result<ToolPack> {
    let key = format!("agentry:tool_pack:{name}:v{version}");
    let raw: Option<String> = conn.get(&key).await?;
    let raw = raw.ok_or_else(|| Error::NotFound {
        kind: "tool_pack",
        key: key.clone(),
    })?;
    Ok(serde_json::from_str(&raw)?)
}

/// Scan the tool-pack catalog and return every `(name, version)` pair
/// currently registered, sorted by name then version ascending. Mirrors
/// [`list_roles`] / [`list_teams`].
pub async fn list_packs(conn: &mut ConnectionManager) -> Result<Vec<(String, u32)>> {
    let mut out: Vec<(String, u32)> = Vec::new();
    let mut cursor: u64 = 0;
    loop {
        let (next, batch): (u64, Vec<String>) = redis::cmd("SCAN")
            .arg(cursor)
            .arg("MATCH")
            .arg("agentry:tool_pack:*:v*")
            .arg("COUNT")
            .arg(100)
            .query_async(conn)
            .await?;
        for key in batch {
            if let Some((name, version)) = parse_versioned_key(&key, "tool_pack") {
                out.push((name, version));
            }
        }
        cursor = next;
        if cursor == 0 {
            break;
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    Ok(out)
}

/// Scan the role catalog and return every `(name, version)` pair currently
/// registered, sorted by name then version ascending.
pub async fn list_roles(conn: &mut ConnectionManager) -> Result<Vec<(RoleName, u32)>> {
    let mut out: Vec<(RoleName, u32)> = Vec::new();
    let mut cursor: u64 = 0;
    loop {
        let (next, batch): (u64, Vec<String>) = redis::cmd("SCAN")
            .arg(cursor)
            .arg("MATCH")
            .arg("agentry:role:*:v*")
            .arg("COUNT")
            .arg(100)
            .query_async(conn)
            .await?;
        for key in batch {
            if let Some((name, version)) = parse_versioned_key(&key, "role") {
                out.push((RoleName(name), version));
            }
        }
        cursor = next;
        if cursor == 0 {
            break;
        }
    }
    out.sort_by(|a, b| a.0 .0.cmp(&b.0 .0).then_with(|| a.1.cmp(&b.1)));
    Ok(out)
}

/// Parse `agentry:<kind>:<name>:v<version>`. Returns `None` if the key shape
/// does not match (extra colons in `<name>` are tolerated by treating the
/// final `:v<digits>` as the version suffix).
fn parse_versioned_key(key: &str, kind: &str) -> Option<(String, u32)> {
    let prefix = format!("agentry:{kind}:");
    let rest = key.strip_prefix(&prefix)?;
    let (name, vsuffix) = rest.rsplit_once(":v")?;
    let version: u32 = vsuffix.parse().ok()?;
    if name.is_empty() {
        return None;
    }
    Some((name.to_string(), version))
}

/// A Redis connection DEDICATED to the continuous blocking-`XREAD` intake
/// reader. The inner [`ConnectionManager`] is private and the ONLY
/// constructor is [`IntakeConn::connect`], which opens a FRESH connection —
/// so an `IntakeConn` can never be a clone of the dispatch/command
/// connection. This makes `monitoring.md`'s connection-ownership invariant
/// ("no command-issuer shares the single multiplexed socket that carries a
/// continuous blocking `XREAD`") **compiler-enforced**: [`read_next_brief`]
/// takes `&mut IntakeConn`, so the shared dispatch `ConnectionManager` cannot
/// be passed to it, and the dispatch connection therefore never stalls behind
/// the intake block (the 2026-05-29 ~5s/step dispatch latency).
/// (per monitoring.md ## IntakeConn)
pub struct IntakeConn(ConnectionManager);

impl IntakeConn {
    /// Open a fresh, dedicated connection for the blocking intake reader.
    /// There is deliberately NO constructor from an existing
    /// `ConnectionManager` — dedication is guaranteed by construction.
    pub async fn connect(cfg: &RedisConfig) -> Result<Self> {
        Ok(Self(connect(cfg).await?))
    }
}

/// Block-read the next brief from `agentry:briefs`, starting after `last_id`.
/// Returns `(stream_id, brief)`. Takes a dedicated [`IntakeConn`] — never the
/// dispatch connection — so the 5s block does not serialize dispatch reads.
pub async fn read_next_brief(
    conn: &mut IntakeConn,
    last_id: &str,
    block_ms: u64,
) -> Result<Option<(String, Brief)>> {
    let opts = redis::streams::StreamReadOptions::default()
        .block(usize::try_from(block_ms).unwrap_or(usize::MAX))
        .count(1);
    let reply: Option<redis::streams::StreamReadReply> = conn
        .0
        .xread_options(&[STREAM_BRIEFS], &[last_id], &opts)
        .await?;

    let Some(r) = reply else {
        return Ok(None);
    };

    for k in r.keys {
        for entry in k.ids {
            let sid = entry.id;
            let body: Option<String> = entry.map.get("brief").and_then(redis_value_as_str);
            if let Some(b) = body {
                let brief: Brief = serde_json::from_str(&b)?;
                return Ok(Some((sid, brief)));
            }
        }
    }
    Ok(None)
}

/// Decode a redis::Value into Option<String>. Handles BulkString and
/// SimpleString; everything else maps to None. Pre-existing private
/// copies in lifecycle_redis.rs / projector.rs / watchdog.rs /
/// cli_agents.rs (orchestrator-runtime) and store.rs (orchestrator-
/// dashboard) all delegate here.
pub fn redis_value_as_str(v: &redis::Value) -> Option<String> {
    match v {
        redis::Value::BulkString(b) => std::str::from_utf8(b).ok().map(String::from),
        redis::Value::SimpleString(s) => Some(s.clone()),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Pending-redeploy marker operations.
//
// All three functions use `pending_redeploy_key()` from orchestrator-types
// as the single canonical accessor — no hand-formatted literals here.
// ---------------------------------------------------------------------------

/// Persist the pending-redeploy marker at the well-known state-redis key.
///
/// Overwrites any existing marker: the captain CLI owns the REQUEST and
/// CANCEL lifecycle; concurrent requests are last-writer-wins at the
/// captain-operator level.
pub async fn write_pending_redeploy(
    conn: &mut ConnectionManager,
    marker: &PendingRedeploy,
) -> Result<()> {
    let key = pending_redeploy_key();
    let body = serde_json::to_string(marker)?;
    let _: () = conn.set(key, body).await?;
    Ok(())
}

/// Read the pending-redeploy marker from state redis.
///
/// Returns `Ok(None)` when no marker is present (key absent or empty).
pub async fn read_pending_redeploy(
    conn: &mut ConnectionManager,
) -> Result<Option<PendingRedeploy>> {
    let key = pending_redeploy_key();
    let raw: Option<String> = conn.get(key).await?;
    match raw {
        None => Ok(None),
        Some(s) => {
            let marker = serde_json::from_str(&s)?;
            Ok(Some(marker))
        }
    }
}

/// Remove the pending-redeploy marker from state redis.
///
/// Idempotent: deleting an already-absent key is not an error.
pub async fn clear_pending_redeploy(conn: &mut ConnectionManager) -> Result<()> {
    let key = pending_redeploy_key();
    let _: u64 = conn.del(key).await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Pending-topology-apply (per-project quiescence hold).
//
// Sibling to the pending-redeploy operations above, but keyed per-project via
// `pending_topology_apply_key(&marker.project)` — each project carries an
// independent hold. No hand-formatted key literals here.
// ---------------------------------------------------------------------------

/// Persist the pending-topology-apply marker at its per-project state-redis key.
///
/// Overwrites any existing marker for the same project: the `provisioning
/// quiesce` CLI owns the raise/release lifecycle; concurrent requests are
/// last-writer-wins at the captain-operator level.
pub async fn write_pending_topology_apply(
    conn: &mut ConnectionManager,
    marker: &PendingTopologyApply,
) -> Result<()> {
    let key = pending_topology_apply_key(&marker.project);
    let body = serde_json::to_string(marker)?;
    let _: () = conn.set(key, body).await?;
    Ok(())
}

/// Read the pending-topology-apply marker for `project` from state redis.
///
/// Returns `Ok(None)` when no marker is present (key absent or empty).
pub async fn read_pending_topology_apply(
    conn: &mut ConnectionManager,
    project: &ProjectSlug,
) -> Result<Option<PendingTopologyApply>> {
    let key = pending_topology_apply_key(project);
    let raw: Option<String> = conn.get(key).await?;
    match raw {
        None => Ok(None),
        Some(s) => {
            let marker = serde_json::from_str(&s)?;
            Ok(Some(marker))
        }
    }
}

/// Remove the pending-topology-apply marker for `project` from state redis.
///
/// Idempotent: deleting an already-absent key is not an error.
pub async fn clear_pending_topology_apply(
    conn: &mut ConnectionManager,
    project: &ProjectSlug,
) -> Result<()> {
    let key = pending_topology_apply_key(project);
    let _: u64 = conn.del(key).await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Topology-apply parked-brief list (per-project intake parking lot).
//
// While a `PendingTopologyApply` hold is set for a project, the sequencer
// RPUSHes that project's briefs here instead of admitting them, so they
// survive the intake cursor advance and are drained back on hold release.
// Keyed per-project via `topology_parked_key(project)` — no hand-formatted
// key literals here.
// ---------------------------------------------------------------------------

/// Append a brief to its project's topology-apply parked list (FIFO).
///
/// The full `Brief` body is stored so the drain on hold release can re-admit
/// it unchanged; ordering is preserved by `RPUSH` (drain reads head-first).
pub async fn push_topology_parked(
    conn: &mut ConnectionManager,
    project: &ProjectSlug,
    brief: &Brief,
) -> Result<()> {
    let key = topology_parked_key(project);
    let body = serde_json::to_string(brief)?;
    let _: () = conn.rpush(key, body).await?;
    Ok(())
}

/// Read all briefs parked for `project`, head-first (FIFO order).
///
/// Returns an empty vec when no briefs are parked. A parked entry that fails
/// to deserialize is skipped (a poison entry must not wedge the drain), the
/// same skip-malformed policy the trace reads use.
pub async fn read_topology_parked(
    conn: &mut ConnectionManager,
    project: &ProjectSlug,
) -> Result<Vec<Brief>> {
    let key = topology_parked_key(project);
    let bodies: Vec<String> = conn.lrange(key, 0, -1).await?;
    Ok(bodies
        .iter()
        .filter_map(|b| serde_json::from_str(b).ok())
        .collect())
}

/// Remove the topology-apply parked list for `project`.
///
/// Idempotent: deleting an already-absent key is not an error. Called by the
/// drain on hold release after the parked briefs have been re-admitted.
pub async fn clear_topology_parked(
    conn: &mut ConnectionManager,
    project: &ProjectSlug,
) -> Result<()> {
    let key = topology_parked_key(project);
    let _: u64 = conn.del(key).await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Daemon-liveness heartbeat operations (#1968).
//
// The intake loop writes the heartbeat on every poll tick so a watcher can
// tell a healthy idle daemon from a wedged one. Both functions delegate to
// `daemon_liveness_key()` — no hand-formatted literals here.
// ---------------------------------------------------------------------------

/// Persist the daemon-liveness heartbeat at the well-known state-redis key.
///
/// Overwrites any prior heartbeat (cardinality-1 per daemon process). The
/// caller treats this as **best-effort**: it must swallow the `Err` so a redis
/// hiccup never blocks or fails the intake loop (#1968 — the heartbeat exists
/// to observe the loop, not to add a new way for it to die).
pub async fn write_daemon_liveness(
    conn: &mut ConnectionManager,
    liveness: &DaemonLiveness,
) -> Result<()> {
    let key = daemon_liveness_key();
    let body = serde_json::to_string(liveness)?;
    let _: () = conn.set(key, body).await?;
    Ok(())
}

/// Read the daemon-liveness heartbeat from state redis.
///
/// Returns `Ok(None)` when no heartbeat is present (key absent or empty) —
/// e.g. a daemon that has not yet completed its first intake tick.
pub async fn read_daemon_liveness(conn: &mut ConnectionManager) -> Result<Option<DaemonLiveness>> {
    let key = daemon_liveness_key();
    let raw: Option<String> = conn.get(key).await?;
    match raw {
        None => Ok(None),
        Some(s) => {
            let liveness = serde_json::from_str(&s)?;
            Ok(Some(liveness))
        }
    }
}

// ---------------------------------------------------------------------------
// Profile fetcher (slice I/2b).
//
// At brief dispatch the daemon issues a forge contents API GET for
// `.agentry/profile.toml` from the target_repo at the brief's base_branch.
// 404 means "no profile, use defaults"; 200 + valid TOML produces a
// `Profile`; other statuses are surfaced as `ProfileFetchError::Http` so the
// caller can log and proceed with defaults. Composing the resolved profile
// with role.tool_packs at spawn time is slice I/2c.
// ---------------------------------------------------------------------------

/// Errors returned by [`fetch_profile`].
#[derive(Debug, thiserror::Error)]
pub enum ProfileFetchError {
    #[error("forge http {status}: {body}")]
    Http { status: u16, body: String },
    #[error("profile toml parse: {0}")]
    Parse(toml::de::Error),
    #[error("profile content base64 decode: {0}")]
    Base64(#[from] base64::DecodeError),
    #[error("forge network: {0}")]
    Network(#[from] reqwest::Error),
    #[error("malformed target_repo (expected `<owner>/<repo>`): {0}")]
    MalformedTargetRepo(String),
}

/// Fetch `.agentry/profile.toml` from the target_repo via the forge contents
/// API. 404 → `Ok(None)` (profile is optional). 200 → base64-decode the
/// response's `content` field and parse it as a [`Profile`]. Other statuses
/// surface as [`ProfileFetchError::Http`].
///
/// `forge_host` is the bare host[:port] without scheme — the URL is built as
/// `https://<forge_host>/api/v1/repos/<owner>/<repo>/contents/.agentry/profile.toml?ref=<base_branch>`.
///
/// The caller owns the `client` lifecycle; TLS configuration (insecure cert
/// acceptance, timeout) is a property of the client, not of this fetch verb.
pub async fn fetch_profile(
    client: &reqwest::Client,
    target_repo: &str,
    base_branch: &str,
    forge_host: &str,
    forge_token: &str,
) -> std::result::Result<Option<Profile>, ProfileFetchError> {
    let parsed_target = TargetRepo::from_str(target_repo)
        .map_err(|_| ProfileFetchError::MalformedTargetRepo(target_repo.to_string()))?;
    let owner = parsed_target.owner();
    let repo = parsed_target.repo();
    let url = format!(
        "https://{forge_host}/api/v1/repos/{owner}/{repo}/contents/.agentry/profile.toml?ref={base_branch}"
    );
    fetch_profile_url(client, &url, forge_token).await
}

/// Fetch a profile from an explicit URL. Production callers use
/// [`fetch_profile`] which constructs the canonical `https://...` URL; this
/// lower-level entry point exists so integration tests can point at a mock
/// HTTP server (where the hardcoded `https://` of [`fetch_profile`] would
/// require self-signed-cert plumbing on top of `wiremock`).
///
/// The caller owns the `client` lifecycle; TLS configuration and timeout are
/// properties of the client, not of this fetch verb.
pub async fn fetch_profile_url(
    client: &reqwest::Client,
    url: &str,
    forge_token: &str,
) -> std::result::Result<Option<Profile>, ProfileFetchError> {
    let resp = client
        .get(url)
        .header("Authorization", format!("token {forge_token}"))
        .send()
        .await?;

    let status = resp.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !status.is_success() {
        let code = status.as_u16();
        let body = resp.text().await.unwrap_or_default();
        return Err(ProfileFetchError::Http { status: code, body });
    }

    let body: serde_json::Value = resp.json().await?;
    let content_b64 = body
        .get("content")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    // Forge content fields commonly arrive line-wrapped (60-char chunks);
    // strip whitespace before decode.
    let cleaned: String = content_b64.chars().filter(|c| !c.is_whitespace()).collect();
    let decoded = base64::engine::general_purpose::STANDARD.decode(cleaned.as_bytes())?;
    let text = String::from_utf8_lossy(&decoded);
    let profile = parse_profile_toml(&text)
        .map_err(|ProfileParseError::Toml(e)| ProfileFetchError::Parse(e))?;
    Ok(Some(profile))
}
