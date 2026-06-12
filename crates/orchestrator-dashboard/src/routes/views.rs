//! HTML view + SSE stream handlers for the dashboard. Extracted from
//! `main.rs` so the binary's main module is a thin composition root.

use axum::extract::{Form, Path, Query, State};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{Html, Redirect};
use futures::stream::{self, Stream, StreamExt};
use orchestrator_infra::redis_io;
use orchestrator_infra::redis_io::redis_value_as_str;
use orchestrator_types::lifecycle::{BriefState, BriefStateRecord, Reason};
use orchestrator_types::run_data::RunData;
use orchestrator_types::{
    brief::{brief_body_scan_pattern, brief_state_scan_pattern, BriefId, EscalationMode},
    role::McpServer,
    AgentRole, MessageEdge, PackageManager, PermitScope, Project, ProjectSlug, RoleName, RoleRef,
    StandingOrders, SubstrateClass, TeamName, TeamTopology, ToolAllowlist,
};
use redis::AsyncCommands;
use serde::Deserialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::convert::Infallible;
use std::time::Duration;
use tokio_stream::wrappers::BroadcastStream;

use crate::metrics;
use crate::store::DashboardStore;
use crate::{AppError, AppState};

/// Derive the set of briefs in flight from the FSM state-key projection
/// (`agentry:brief:*:state`) and materialise their bodies. Returns the
/// same shape `active_briefs` previously produced (a Vec of brief-body
/// JSON values) so the index template's field reads keep working.
///
/// Each returned body has two synthetic fields merged in for the index
/// renderer: `_dashboard_state` (the state.kind discriminator string)
/// and, when the state is `AwaitingCaptainDecision`, `_dashboard_disagreements`
/// (the disagreements vec from the state). The synthetic `_dashboard_*`
/// names sit outside `Brief`'s schema so deserialising a body back to
/// `Brief` would fail — the dashboard never round-trips bodies, only
/// reads fields by name from `Value`.
pub(crate) async fn derive_active_briefs(store: &DashboardStore) -> anyhow::Result<Vec<Value>> {
    let mut conn = redis_io::connect(store.redis_cfg())
        .await
        .map_err(|e| anyhow::anyhow!("redis connect: {e}"))?;

    let state_keys = scan_state_keys(&mut conn).await?;
    let (active, all_state_brief_ids) =
        partition_active_state_records(&mut conn, &state_keys).await?;
    let mut out = materialize_active_bodies(&mut conn, active).await?;

    // Brief 592 wedge fix: surface bodies whose `:state` key has been
    // wiped or never written (the cfdb#379 v3 / agentry#588 v2 pattern).
    // Without this scan, a brief whose state projection was rolled back
    // disappears from the dashboard even though work may still be live.
    out.extend(scan_orphan_bodies(&mut conn, &all_state_brief_ids).await?);

    Ok(out)
}

/// SCAN every `agentry:brief:*:state` key into memory. Shared between
/// `derive_active_briefs` and `derive_recent_briefs`.
async fn scan_state_keys(conn: &mut redis::aio::ConnectionManager) -> anyhow::Result<Vec<String>> {
    let mut state_keys: Vec<String> = Vec::new();
    let mut iter = conn
        .scan_match::<_, String>(brief_state_scan_pattern())
        .await?;
    while let Some(k) = iter.next_item().await {
        state_keys.push(k);
    }
    Ok(state_keys)
}

/// Read each state key, split into (non-terminal records, all-observed-ids).
/// `all_state_brief_ids` includes terminal ids so the orphan scan can
/// subtract the full state-key universe from the body-key universe.
async fn partition_active_state_records(
    conn: &mut redis::aio::ConnectionManager,
    state_keys: &[String],
) -> anyhow::Result<(Vec<BriefStateRecord>, HashSet<String>)> {
    let mut active: Vec<BriefStateRecord> = Vec::new();
    let mut all_state_brief_ids: HashSet<String> = HashSet::new();
    for key in state_keys {
        let raw: Option<String> = conn.get(key).await?;
        let Some(s) = raw else { continue };
        let Ok(record) = serde_json::from_str::<BriefStateRecord>(&s) else {
            continue;
        };
        let is_terminal = matches!(
            record.state,
            BriefState::Shipped | BriefState::Failed { .. }
        );
        if is_terminal {
            all_state_brief_ids.insert(record.brief_id.0);
        } else {
            all_state_brief_ids.insert(record.brief_id.0.clone());
            active.push(record);
        }
    }
    Ok((active, all_state_brief_ids))
}

/// MGET each active brief's body, decorate with `_dashboard_state` and
/// (when applicable) `_dashboard_disagreements`.
async fn materialize_active_bodies(
    conn: &mut redis::aio::ConnectionManager,
    active: Vec<BriefStateRecord>,
) -> anyhow::Result<Vec<Value>> {
    if active.is_empty() {
        return Ok(Vec::new());
    }
    let body_keys: Vec<String> = active
        .iter()
        .map(|record| record.brief_id.key_body())
        .collect();
    let bodies: Vec<Option<String>> = conn.mget(&body_keys).await?;
    let mut out: Vec<Value> = Vec::with_capacity(active.len());
    for (record, body) in active.into_iter().zip(bodies) {
        let Some(body) = body else { continue };
        let Ok(v) = serde_json::from_str::<Value>(&body) else {
            continue;
        };
        out.push(decorate_active_body(v, &record));
    }
    Ok(out)
}

/// Inject `_dashboard_state` and (for OperatorDecision sub-state)
/// `_dashboard_disagreements` into a brief body Value. Non-object bodies
/// pass through unchanged.
fn decorate_active_body(mut v: Value, record: &BriefStateRecord) -> Value {
    let Value::Object(map) = &mut v else {
        return v;
    };
    map.insert(
        "_dashboard_state".into(),
        Value::String(state_kind(&record.state)),
    );
    // Post-#495b: AwaitingCaptainDecision collapsed into
    // `Walking { run_data: RunData::OperatorDecision { disagreements } }`.
    // Surface the disagreements payload so the index renderer
    // can emit the amber "awaiting captain decision" affordance
    // and the disagreements detail block.
    if let BriefState::Walking {
        run_data: orchestrator_types::run_data::RunData::OperatorDecision { disagreements },
        ..
    } = &record.state
    {
        if let Ok(d) = serde_json::to_value(disagreements) {
            map.insert("_dashboard_disagreements".into(), d);
        }
    }
    v
}

/// Hard cap on the number of `agentry:brief:*:body` keys examined per
/// index render in the orphan-detection path. SCAN-cursor caps the
/// per-render Redis cost; a populated dev Redis with thousands of
/// historical bodies still renders fast.
const ORPHAN_SCAN_CANDIDATE_CAP: usize = 200;

/// Hard cap on synthetic orphan rows surfaced per index render. Keeps
/// the "Briefs in flight" panel from being flooded if the wedge ever
/// reaches pathological scale; operator must page back to see further
/// orphans.
const ORPHAN_RESULT_CAP: usize = 10;

/// Tail-window depth on the per-brief trace stream for the "did this
/// brief ship externally?" check — small so 200 candidates × tail
/// XREVRANGE stays bounded.
const ORPHAN_TRACE_TAIL_LIMIT: usize = 32;

/// Trailing window for the rolling shipped-rate metric — last N terminal work briefs.
/// Matches `scripts/shipped_rate.py`: one definition, two rendering surfaces.
const SHIPPED_RATE_WINDOW: usize = 10;

/// Scan `agentry:brief:*:body` keys for bodies whose corresponding
/// `:state` key is NOT in `seen_state_ids`. For each, build a synthetic
/// brief record tagged `_dashboard_state = "orphaned"` and return it.
///
/// Filter rules (skip an orphan candidate when):
/// - its `:trace` stream is empty (XLEN == 0) — never started any work;
/// - its trace tail contains a `type:done verdict:shipped` event emitted
///   by the topology's terminal role — the brief actually shipped, the
///   state-key wipe is just bookkeeping.
///
/// Examines at most `ORPHAN_SCAN_CANDIDATE_CAP` body keys per call and
/// returns at most `ORPHAN_RESULT_CAP` rows.
async fn scan_orphan_bodies(
    conn: &mut redis::aio::ConnectionManager,
    seen_state_ids: &HashSet<String>,
) -> anyhow::Result<Vec<Value>> {
    let candidates = scan_body_key_candidates(conn).await?;

    // Cache topology terminal-role lookups across candidates within
    // this single render — many orphans typically share a topology
    // (e.g. agentry-self-host-v0), and the lookup is a Redis GET +
    // JSON parse per (name, version) tuple.
    let mut terminal_role_cache: HashMap<(String, u32), Option<String>> = HashMap::new();
    let mut out: Vec<Value> = Vec::new();

    for body_key in &candidates {
        if out.len() >= ORPHAN_RESULT_CAP {
            break;
        }
        if let Some(row) =
            try_build_orphan_row(conn, body_key, seen_state_ids, &mut terminal_role_cache).await
        {
            out.push(row);
        }
    }

    Ok(out)
}

/// SCAN `agentry:brief:*:body` keys up to the per-render candidate cap.
async fn scan_body_key_candidates(
    conn: &mut redis::aio::ConnectionManager,
) -> anyhow::Result<Vec<String>> {
    let mut candidates: Vec<String> = Vec::new();
    let mut iter = conn
        .scan_match::<_, String>(brief_body_scan_pattern())
        .await?;
    while let Some(k) = iter.next_item().await {
        candidates.push(k);
        if candidates.len() >= ORPHAN_SCAN_CANDIDATE_CAP {
            break;
        }
    }
    Ok(candidates)
}

/// Per-candidate orphan check. Returns `Some(row)` only when the body
/// is genuinely orphaned (state-key absent, trace non-empty, terminal
/// role did not emit a `done shipped` in the tail window).
async fn try_build_orphan_row(
    conn: &mut redis::aio::ConnectionManager,
    body_key: &str,
    seen_state_ids: &HashSet<String>,
    terminal_role_cache: &mut HashMap<(String, u32), Option<String>>,
) -> Option<Value> {
    let brief_id = BriefId::from_body_key(body_key)?;
    if seen_state_ids.contains(brief_id.0.as_str()) {
        return None;
    }

    let trace_key = brief_id.key_trace();
    let xlen: i64 = conn.xlen(&trace_key).await.unwrap_or(0);
    if xlen == 0 {
        return None;
    }

    let body_str: String = conn.get(body_key).await.unwrap_or(None)?;
    let body_v = serde_json::from_str::<Value>(&body_str).ok()?;

    let terminal_role = resolve_terminal_role_cached(conn, terminal_role_cache, &body_v).await;
    if trace_tail_shows_terminal_shipped(conn, &trace_key, terminal_role.as_deref()).await {
        return None;
    }

    Some(build_orphan_row(brief_id.0, &body_v))
}

/// Read `(topology.name, topology.version)` from a brief body and
/// resolve the topology's terminal-role name, caching the lookup
/// across the current render. Returns `None` when topology metadata
/// is missing/malformed (treated conservatively as "unknown terminal").
async fn resolve_terminal_role_cached(
    conn: &mut redis::aio::ConnectionManager,
    cache: &mut HashMap<(String, u32), Option<String>>,
    body_v: &Value,
) -> Option<String> {
    let topology = body_v.get("topology")?;
    let name = topology.get("name").and_then(Value::as_str)?;
    let version = topology
        .get("version")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())?;
    let key = (name.to_string(), version);
    if let Some(cached) = cache.get(&key) {
        return cached.clone();
    }
    let resolved = fetch_terminal_role(conn, name, version).await;
    cache.insert(key, resolved.clone());
    resolved
}

/// Build the synthetic orphan row (`_dashboard_state = "orphaned"`)
/// surfaced in the index template. Pulls topology / submitted_at /
/// payload.target_repo / payload.pr_title from the brief body when
/// present.
fn build_orphan_row(brief_id: String, body_v: &Value) -> Value {
    let mut map = serde_json::Map::new();
    map.insert("id".into(), Value::String(brief_id));
    if let Some(t) = body_v.get("topology") {
        map.insert("topology".into(), t.clone());
    }
    if let Some(sa) = body_v.get("submitted_at") {
        map.insert("submitted_at".into(), sa.clone());
    }
    if let Some(t) = body_v
        .get("payload")
        .and_then(|p| p.get("target_repo"))
        .cloned()
    {
        map.insert("target_repo".into(), t);
    }
    if let Some(p) = body_v
        .get("payload")
        .and_then(|p| p.get("pr_title"))
        .cloned()
    {
        map.insert("pr_title".into(), p);
    }
    // Surface issue_number / issue_title for the "what" blurb on orphan rows.
    if let Some(payload) = body_v.get("payload") {
        let mut orphan_payload = serde_json::Map::new();
        if let Some(n) = payload.get("issue_number").cloned() {
            orphan_payload.insert("issue_number".into(), n);
        }
        if let Some(t) = payload.get("issue_title").cloned() {
            orphan_payload.insert("issue_title".into(), t);
        }
        if !orphan_payload.is_empty() {
            map.insert("payload".into(), Value::Object(orphan_payload));
        }
    }
    map.insert(
        "_dashboard_state".into(),
        Value::String("orphaned".to_string()),
    );
    Value::Object(map)
}

/// Read `agentry:team:<name>:v<version>` and return the topology's
/// `terminal_role.name` string. Any Redis miss / parse failure resolves
/// to `None`; the caller treats the unknown-terminal case as
/// conservatively shipped (skip surfacing).
async fn fetch_terminal_role(
    conn: &mut redis::aio::ConnectionManager,
    name: &str,
    version: u32,
) -> Option<String> {
    let key = format!("agentry:team:{name}:v{version}");
    let raw: String = conn.get::<_, Option<String>>(&key).await.ok().flatten()?;
    let topo: TeamTopology = serde_json::from_str(&raw).ok()?;
    Some(topo.terminal_role.name.0)
}

/// XREVRANGE the trace stream's tail and inspect at most
/// `ORPHAN_TRACE_TAIL_LIMIT` recent events. If any is a `done`/`shipped`
/// emitted by the topology's terminal role, return true — the brief
/// already shipped and should not be surfaced as orphan.
///
/// Resolution rules:
/// - `terminal_role == None` (topology missing or malformed): conservatively
///   treat ANY `done shipped` in the tail as terminal — better to under-
///   surface a shipped brief than over-surface as orphan.
/// - Otherwise the event's `agent` redis-field is matched two ways: by
///   direct equality (daemon-attributed events written with a role-name
///   stamp) or by mapping the agent UUID through `spawned` events also
///   present in the same tail window.
async fn trace_tail_shows_terminal_shipped(
    conn: &mut redis::aio::ConnectionManager,
    trace_key: &str,
    terminal_role: Option<&str>,
) -> bool {
    let entries =
        match redis_io::xrevrange_count(conn, trace_key, "+", "-", ORPHAN_TRACE_TAIL_LIMIT).await {
            Ok(r) => r,
            Err(_) => return false,
        };

    let mut role_by_agent: HashMap<String, String> = HashMap::new();
    let mut done_shipped_agents: Vec<String> = Vec::new();
    for entry in &entries {
        scan_terminal_entry(entry, &mut role_by_agent, &mut done_shipped_agents);
    }

    if done_shipped_agents.is_empty() {
        return false;
    }
    let Some(want) = terminal_role else {
        return true;
    };
    done_shipped_agents.iter().any(|aid| {
        aid == want
            || role_by_agent
                .get(aid)
                .map(|r| r.as_str() == want)
                .unwrap_or(false)
    })
}

/// Walk one trace tail entry: record `agent -> role_name` for
/// `agent_event=spawned` payloads, and push the agent id onto
/// `done_shipped_agents` for `type=done verdict=shipped` events.
/// Malformed JSON bodies and missing fields are silently skipped
/// (partition-and-aggregate semantics — one corrupt entry must not
/// hide a valid terminal-shipped signal elsewhere in the tail).
/// Extracted from `trace_tail_shows_terminal_shipped` so the outer
/// loop stays under the cognitive-complexity budget per #1035.
fn scan_terminal_entry(
    entry: &redis_io::StreamEntry,
    role_by_agent: &mut HashMap<String, String>,
    done_shipped_agents: &mut Vec<String>,
) {
    let agent = entry
        .fields
        .get("agent")
        .and_then(redis_value_as_str)
        .unwrap_or_default();
    let body = entry
        .fields
        .get("event")
        .and_then(redis_value_as_str)
        .unwrap_or_default();
    let Ok(ev) = serde_json::from_str::<Value>(&body) else {
        return;
    };
    record_spawned_role(&ev, &agent, role_by_agent);
    if is_done_shipped(&ev) {
        done_shipped_agents.push(agent);
    }
}

/// Record `agent -> role_name` mapping for `agent_event=spawned`
/// payloads. Used by `trace_tail_shows_terminal_shipped` to map a
/// done event's agent UUID back to its role name when the daemon-
/// attributed events were stamped with the UUID rather than the role.
fn record_spawned_role(ev: &Value, agent: &str, role_by_agent: &mut HashMap<String, String>) {
    let Some(payload) = ev.get("payload") else {
        return;
    };
    if payload.get("agent_event").and_then(Value::as_str) != Some("spawned") {
        return;
    }
    if let Some(rn) = payload.get("role_name").and_then(Value::as_str) {
        role_by_agent.insert(agent.to_string(), rn.to_string());
    }
}

/// True iff the event carries `type=done` AND `verdict=shipped` at
/// the top level. Used by `trace_tail_shows_terminal_shipped` to
/// detect the terminal-shipped signal in the trace tail.
fn is_done_shipped(ev: &Value) -> bool {
    ev.get("type").and_then(Value::as_str) == Some("done")
        && ev.get("verdict").and_then(Value::as_str) == Some("shipped")
}

/// Recent briefs for the index history panel — the last `limit`
/// `agentry:brief:*:state` records by timestamp, terminal **included**.
///
/// `derive_active_briefs` filters terminal records out, so when the
/// system is idle the index shows only "No briefs in flight" + raw
/// verdict one-liners — no persistent, clickable per-brief state
/// history. This fills that gap: a lightweight (no body mget, no
/// metric badges) `(brief_id, state_kind, at_rfc3339)` list, each row
/// linking to the brief's `/brief/{id}` trace view. Records that fail
/// to deserialise are skipped (same tolerance as
/// `derive_active_briefs` — a malformed key must not blank the page).
pub(crate) async fn derive_recent_briefs(
    store: &DashboardStore,
    limit: usize,
    client: &reqwest::Client,
    forge_host: Option<String>,
) -> anyhow::Result<Vec<RecentBriefRow>> {
    let mut conn = redis_io::connect(store.redis_cfg())
        .await
        .map_err(|e| anyhow::anyhow!("redis connect: {e}"))?;

    let state_keys = scan_state_keys(&mut conn).await?;
    let mut paired = load_recent_state_records(&mut conn, &state_keys).await?;

    // Sort by recency, keeping body_meta in lockstep. Zip into a single
    // Vec so the sort moves pairs as a unit — no parallel index list,
    // no per-element clones. The truncation drops both tails together.
    paired.sort_by_key(|a| std::cmp::Reverse(a.0.at));
    paired.truncate(limit);

    let forge_token = std::env::var("GITEA_TOKEN").ok();

    let mut out: Vec<RecentBriefRow> = Vec::with_capacity(paired.len());
    for (r, (target_repo_opt, _pr_title_opt)) in paired {
        let pr_landed = check_pr_landed(
            &r,
            target_repo_opt.as_deref(),
            forge_host.as_deref(),
            forge_token.as_deref(),
            client,
            &mut conn,
        )
        .await;
        out.push(build_recent_row(r, pr_landed));
    }
    Ok(out)
}

/// `(target_repo, pr_title)` pair extracted from a brief body. Both
/// fields are best-effort — Redis miss / parse error / missing field
/// surfaces as `None`.
type RecentBodyMeta = (Option<String>, Option<String>);

/// State record + best-effort body meta, kept positional so the caller
/// can sort + truncate atomically.
type RecentStatePair = (BriefStateRecord, RecentBodyMeta);

/// Read each state key, parse the record, and extract the
/// `(target_repo, pr_title)` pair from the matching brief body. Pairs
/// stay positional so the caller can sort + truncate atomically.
async fn load_recent_state_records(
    conn: &mut redis::aio::ConnectionManager,
    state_keys: &[String],
) -> anyhow::Result<Vec<RecentStatePair>> {
    let mut out: Vec<RecentStatePair> = Vec::new();
    for key in state_keys {
        let raw: Option<String> = conn.get(key).await?;
        let Some(s) = raw else { continue };
        let Ok(record) = serde_json::from_str::<BriefStateRecord>(&s) else {
            continue;
        };
        let meta = fetch_recent_body_meta(conn, &record.brief_id.0).await;
        out.push((record, meta));
    }
    Ok(out)
}

/// Best-effort `(target_repo, pr_title)` extraction from the brief
/// body. Any Redis miss / parse error / missing field → `(None, None)`.
async fn fetch_recent_body_meta(
    conn: &mut redis::aio::ConnectionManager,
    brief_id: &str,
) -> RecentBodyMeta {
    let body_key = BriefId(brief_id.to_string()).key_body();
    let body_raw: Option<String> = conn.get(&body_key).await.unwrap_or(None);
    body_raw
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.get("payload").cloned())
        .map(|p| {
            (
                p.get("target_repo")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                p.get("pr_title")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            )
        })
        .unwrap_or((None, None))
}

/// Brief 592 annotation: terminal Failed rows whose `auto/<id>` branch
/// landed as a merged forge PR get a softer label. Best-effort: any
/// missing arg / forge error leaves the result `false`.
async fn check_pr_landed(
    record: &BriefStateRecord,
    target_repo: Option<&str>,
    forge_host: Option<&str>,
    forge_token: Option<&str>,
    client: &reqwest::Client,
    conn: &mut redis::aio::ConnectionManager,
) -> bool {
    if !matches!(record.state, BriefState::Failed { .. }) {
        return false;
    }
    let (Some(target_repo), Some(host), Some(token)) = (target_repo, forge_host, forge_token)
    else {
        return false;
    };
    pr_landed_externally(&record.brief_id.0, target_repo, host, token, client, conn).await
}

/// Stable lowercase tag for a `Failed` `Reason` variant. Used for
/// inline reason annotation on the recent-briefs list.
fn reason_tag(reason: &Reason) -> &'static str {
    match reason {
        Reason::BudgetExhausted => "budget_exhausted",
        Reason::RetryExhausted => "retry_exhausted",
        Reason::AbortRequested { .. } => "abort_requested",
        Reason::AcceptanceFailed { .. } => "acceptance_failed",
        Reason::PreflightSmell => "preflight_smell",
        Reason::DaemonError { .. } => "daemon_error",
        Reason::IntakeRejected { .. } => "intake_rejected",
        Reason::DaemonRestartedDuringExecution => "daemon_restarted_during_execution",
        Reason::ContainerSHAStaleness { .. } => "container_sha_staleness",
        Reason::CaptainRejectedDisagreement { .. } => "captain_rejected_disagreement",
        Reason::TopologyInvalid { .. } => "topology_invalid",
    }
}

/// Build a `RecentBriefRow` from a state record + already-resolved
/// `pr_landed` flag. Pure-data transform; no I/O.
fn build_recent_row(record: BriefStateRecord, pr_landed: bool) -> RecentBriefRow {
    let kind = state_kind(&record.state);
    let reason = if let BriefState::Failed { reason, .. } = &record.state {
        Some(reason_tag(reason).to_owned())
    } else {
        None
    };
    let at = record.at.to_rfc3339();
    let bookkeeping = record.brief_id.is_bookkeeping();
    RecentBriefRow {
        brief_id: record.brief_id.0,
        kind,
        at,
        pr_landed,
        reason,
        bookkeeping,
    }
}

/// One row of the index page's "Recent briefs" panel. Carries the
/// brief-id link target, the lifecycle discriminator string used for
/// badge styling, the human-readable timestamp, and the
/// `_dashboard_pr_landed` annotation surfaced for terminal Failed rows
/// whose `auto/<id>` branch landed as a merged forge PR (brief 592).
pub(crate) struct RecentBriefRow {
    pub brief_id: String,
    pub kind: String,
    pub at: String,
    pub pr_landed: bool,
    pub reason: Option<String>,
    /// True when the brief id is an orchestrator-synthesised bookkeeping
    /// brief (e.g. intent-indexer companion with `brf_idx_` prefix).
    /// Bookkeeping rows are displayed but excluded from shipped/failed tallies.
    pub bookkeeping: bool,
}

/// Walk `agentry:brief:{id}:state_log` backwards for the most recent
/// `Walking { run_data: PrTracking { pr_number } }` event; if absent
/// return `false` without any HTTP call (brief never reached ci-watcher,
/// no PR exists). If found, GET the exact `/pulls/{pr_number}` endpoint
/// (no `head=` filter that Gitea silently ignores) and return
/// `body["merged"]`. NEVER propagates errors — the index render must
/// never block on the forge.
pub async fn pr_landed_externally(
    brief_id: &str,
    target_repo: &str,
    forge_host: &str,
    token: &str,
    client: &reqwest::Client,
    conn: &mut redis::aio::ConnectionManager,
) -> bool {
    let state_log_key = BriefId(brief_id.to_string()).key_state_log();
    let entries = match redis_io::xrevrange_count(conn, &state_log_key, "+", "-", 512).await {
        Ok(e) => e,
        Err(_) => return false,
    };
    let mut pr_number_opt: Option<u32> = None;
    for entry in &entries {
        let Some(raw) = entry.fields.get("record").and_then(redis_value_as_str) else {
            continue;
        };
        let Ok(record) = serde_json::from_str::<BriefStateRecord>(&raw) else {
            continue;
        };
        if let BriefState::Walking {
            run_data: RunData::PrTracking { pr_number, .. },
            ..
        } = record.state
        {
            pr_number_opt = Some(pr_number);
            break;
        }
    }
    let Some(pr_number) = pr_number_opt else {
        return false;
    };
    let url = format!("https://{forge_host}/api/v1/repos/{target_repo}/pulls/{pr_number}");
    let req = client
        .get(&url)
        .header("Authorization", format!("token {token}"))
        .timeout(Duration::from_secs(3));
    let Ok(resp) = req.send().await else {
        return false;
    };
    if !resp.status().is_success() {
        return false;
    }
    let Ok(body) = resp.json::<Value>().await else {
        return false;
    };
    body["merged"].as_bool().unwrap_or(false)
}

/// Render the disagreements block for a parked brief — one row per
/// `DisagreementSummary` plus a one-line resolution hint pointing at
/// the `captain decide` CLI. Coder-supplied strings are html-escaped
/// because they're free-text input from upstream and the rest of the
/// row is unstyled markup.
fn render_disagreements(brief_id: &str, items: &[Value]) -> String {
    let mut rows = String::new();
    for item in items {
        let verb = item.get("verb").and_then(Value::as_str).unwrap_or("");
        let applied_form = item
            .get("applied_form")
            .and_then(Value::as_str)
            .unwrap_or("");
        let rationale = item.get("rationale").and_then(Value::as_str).unwrap_or("");
        rows.push_str(&format!(
            r#"<tr class="align-top">
  <td class="px-2 py-1 font-mono text-xs text-slate-200">{verb}</td>
  <td class="px-2 py-1 font-mono text-xs text-slate-400">{applied}</td>
  <td class="px-2 py-1 text-xs text-slate-300">{rationale}</td>
</tr>"#,
            verb = html_escape(verb),
            applied = html_escape(applied_form),
            rationale = html_escape(rationale),
        ));
    }
    let id_safe = html_escape(brief_id);
    format!(
        r#"<div class="mt-2 ml-4 p-3 rounded bg-slate-900 border border-slate-800">
  <table class="w-full text-left">
    <thead><tr class="text-slate-500 text-xs uppercase tracking-wider">
      <th class="px-2 py-1">verb</th>
      <th class="px-2 py-1">applied form</th>
      <th class="px-2 py-1">rationale</th>
    </tr></thead>
    <tbody>{rows}</tbody>
  </table>
  <p class="mt-2 text-xs text-slate-400">Resolve via one of three decide verbs:</p>
  <ul class="mt-1 ml-2 text-xs list-none">
    <li class="text-slate-400 mt-1"><code class="font-mono text-slate-200">captain decide accept {id_safe}</code> — ship the coder's applied form, proceed through the post-coder chain</li>
    <li class="text-slate-400 mt-1"><code class="font-mono text-slate-200">captain decide rework {id_safe} --directive '...'</code> — re-run the coder with corrective guidance (budget-neutral, does not consume retry budget)</li>
    <li class="text-slate-400 mt-1"><code class="font-mono text-slate-200">captain decide reject {id_safe} --reason '...'</code> — TERMINAL: transitions to Failed{{CaptainRejectedDisagreement}}, converged work is orphaned</li>
  </ul>
</div>"#
    )
}

fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// Discriminator string for a `BriefState` — post-#495b collapse, the
/// 11-variant lifecycle reduces to 4: `Submitted | Walking | Shipped |
/// Failed`. For `Walking` the operator-useful label is the current
/// node's role name (`node_id.0`) — the topology declares the role
/// names so the badge stays meaningful as roles evolve. The terminal
/// dispositions use their lowercase tag name.
fn state_kind(state: &BriefState) -> String {
    match state {
        BriefState::Submitted => "submitted".to_owned(),
        BriefState::Walking { node_id, .. } => node_id.0.clone(),
        BriefState::Shipped => "shipped".to_owned(),
        BriefState::Failed { .. } => "failed".to_owned(),
    }
}

// ---------- index ----------

/// Returns `cfg.forge.tls_insecure` from the already-loaded AppState config.
fn forge_tls_insecure_from_state(state: &AppState) -> bool {
    state.cfg.forge.tls_insecure
}

/// Scoped auto-refresh interval for the dashboard index ONLY. Other
/// routes (trace views, captain-decide forms, etc.) must NOT carry
/// this meta tag — auto-refresh would interrupt in-progress operator
/// input. Brief 592 deliberately keeps the helper scoped via
/// [`page_with_head_extras`] rather than touching the global [`page`].
const INDEX_REFRESH_SECONDS: u32 = 15;

pub async fn index(State(state): State<AppState>) -> Result<Html<String>, AppError> {
    let active = derive_active_briefs(&state.store).await?;
    let forge_client = build_forge_client(&state)?;
    let badges = fetch_active_badges(&active, state.store.redis_url()).await;

    let active_items = render_active_items(&active, &badges);

    // Recent briefs (terminal included) — persistent clickable history
    // so the page is useful when idle. Best-effort: a scan error
    // collapses to an empty list rather than failing the whole index.
    let recent = derive_recent_briefs(&state.store, 50, &forge_client, state.forge_host.clone())
        .await
        .unwrap_or_default();
    let recent_counts = render_recent_counts(&recent);
    let recent_items = render_recent_items(&recent);

    let rate_rows: Vec<(bool, &str, &str)> = recent
        .iter()
        .map(|r| (r.bookkeeping, r.kind.as_str(), r.at.as_str()))
        .collect();
    let shipped_rate_series = compute_shipped_rate_series(&rate_rows);
    let shipped_rate_chart = render_shipped_rate_chart(shipped_rate_series.as_ref());

    let head_extras = format!(r#"<meta http-equiv="refresh" content="{INDEX_REFRESH_SECONDS}">"#);
    Ok(Html(page_with_head_extras(
        "agentry — dashboard",
        &head_extras,
        &format!(
            r#"
<section class="mb-8">
  <h2 class="text-lg font-semibold text-slate-200 mb-2">Briefs in flight</h2>
  <ul id="active-briefs">{active_items}</ul>
</section>

<section class="mb-8">
  <h2 class="text-lg font-semibold text-slate-200 mb-2">Shipped-rate trend</h2>
  {shipped_rate_chart}
</section>

<section class="mb-8">
  <h2 class="text-lg font-semibold text-slate-200 mb-2">History</h2>
  {recent_counts}
  <ul id="recent-briefs">{recent_items}</ul>
</section>
"#
        ),
    )))
}

/// Build ONE reqwest client for the whole render. TLS verification ON
/// by default; opt-out only via cfg.forge.tls_insecure. A misconfigured
/// builder propagates the error so the caller returns 5xx — the correct
/// signal for an operator, not a silent degraded client.
fn build_forge_client(state: &AppState) -> Result<reqwest::Client, reqwest::Error> {
    reqwest::Client::builder()
        .danger_accept_invalid_certs(forge_tls_insecure_from_state(state))
        .timeout(Duration::from_secs(3))
        .build()
}

/// Best-effort per-brief metric badges. Aggregation is sync (blocks on
/// a fresh redis connection inside spawn_blocking); `join_all` fans
/// them out so a slow brief doesn't serialise the page render. Errors
/// collapse to an empty badge so the listing still renders.
async fn fetch_active_badges(active: &[Value], redis_url: &str) -> Vec<String> {
    let badge_futs = active.iter().map(|b| {
        let brief_id = b
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let url = redis_url.to_string();
        async move {
            if brief_id.is_empty() {
                String::new()
            } else {
                metrics::try_badge(&url, &brief_id).await
            }
        }
    });
    futures::future::join_all(badge_futs).await
}

/// Render the "Briefs in flight" `<li>` list. Falls back to a single
/// "No briefs in flight." placeholder when empty.
fn render_active_items(active: &[Value], badges: &[String]) -> String {
    let mut out = String::new();
    for (b, badge) in active.iter().zip(badges.iter()) {
        let brief_id = b.get("id").and_then(Value::as_str).unwrap_or("?");
        let topology = b
            .get("topology")
            .and_then(|t| t.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("?");
        let at = b.get("submitted_at").and_then(Value::as_str).unwrap_or("");
        let kind = b
            .get("_dashboard_state")
            .and_then(Value::as_str)
            .unwrap_or("");
        // Post-#495b: the OperatorDecision sub-state of `Walking` is
        // surfaced via the presence of `_dashboard_disagreements`
        // rather than a distinguished `kind` string. The amber badge
        // fires off that signal directly so a topology rename of the
        // captain-decide node can't desync this affordance.
        let disagreements_value = b.get("_dashboard_disagreements").and_then(Value::as_array);
        let state_badge = render_active_state_badge(kind, disagreements_value.is_some());
        let disagreements_section = disagreements_value
            .map(|items| render_disagreements(brief_id, items))
            .unwrap_or_default();

        let issue_num = b
            .get("payload")
            .and_then(|p| p.get("issue_number"))
            .and_then(Value::as_u64)
            .filter(|&n| n != 0);
        let issue_title = b
            .get("payload")
            .and_then(|p| p.get("issue_title"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let issue_blurb = build_issue_blurb(issue_num, issue_title);

        out.push_str(&format!(
            r#"<li class="py-1 border-b border-slate-800 last:border-0">
  <a class="text-indigo-300 hover:text-indigo-200 font-mono text-sm" href="/brief/{brief_id}">{brief_id}</a>
  <span class="text-slate-400 text-xs mx-2">{topology}</span>
  <span class="text-slate-500 text-xs">{at}</span>
  {state_badge}
  {badge}
  {issue_blurb}
  {disagreements_section}
</li>"#
        ));
    }
    if out.is_empty() {
        out.push_str(r#"<li class="text-slate-500 italic text-sm">No briefs in flight.</li>"#);
    }
    out
}

/// Render a compact "what" blurb — `#<n> <title>` — for the Briefs in
/// flight list. Returns an empty string when neither field is available.
fn build_issue_blurb(issue_num: Option<u64>, title: &str) -> String {
    let title_safe = html_escape(title);
    match (issue_num, title.is_empty()) {
        (Some(n), false) => format!(
            r#"<span class="ml-2 text-slate-400 text-xs"><span class="text-slate-500">#{n}</span> {title_safe}</span>"#
        ),
        (Some(n), true) => format!(r#"<span class="ml-2 text-slate-500 text-xs">#{n}</span>"#),
        (None, false) => {
            format!(r#"<span class="ml-2 text-slate-400 text-xs">{title_safe}</span>"#)
        }
        (None, true) => String::new(),
    }
}

/// Pick the state-badge variant for an active brief — red "ORPHANED"
/// wedge, amber "AWAITING CAPTAIN DECISION" when disagreements are
/// surfaced, neutral slate badge otherwise. Empty kind → no badge.
fn render_active_state_badge(kind: &str, has_disagreements: bool) -> String {
    if kind == "orphaned" {
        // Brief 592 wedge surface: a body whose `:state` key is
        // wiped or missing. Render a distinct red badge with a
        // tooltip pointing the operator at the `auto/<id>` branch
        // so they can recover any work that may have landed
        // externally without an FSM update (cfdb#379 v3 /
        // agentry#588 v2 pattern).
        return r#"<span class="ml-2 px-2 py-0.5 rounded text-xs font-semibold bg-rose-700 text-rose-50" title="FSM state wiped; check for PR matching auto/&lt;brief_id&gt; branch — may have landed externally (agentry#594)">⚠ ORPHANED</span>"#
            .to_string();
    }
    if has_disagreements {
        return r#"<span class="ml-2 px-2 py-0.5 rounded text-xs font-semibold bg-amber-300 text-amber-950">⚠ AWAITING CAPTAIN DECISION</span>"#
            .to_string();
    }
    if kind.is_empty() {
        return String::new();
    }
    format!(
        r#"<span class="ml-2 px-2 py-0.5 rounded text-xs bg-slate-800 text-slate-300">{kind}</span>"#
    )
}

/// Render the "History" `<li>` list. Falls back to a single "No briefs
/// yet." placeholder when empty.
fn render_recent_items(recent: &[RecentBriefRow]) -> String {
    let mut out = String::new();
    for row in recent {
        out.push_str(&render_recent_item(row));
    }
    if out.is_empty() {
        out.push_str(r#"<li class="text-slate-500 italic text-sm">No briefs yet.</li>"#);
    }
    out
}

/// Render a single `<li>` for the recent-briefs history list.
///
/// Bookkeeping briefs (`brf_idx_*`, synthesised by the orchestrator) are
/// rendered with a muted "bookkeeping" badge and reduced opacity so they
/// are visually distinct from work briefs at a glance, suppressing the
/// operator-misread where a shipped companion looks like work shipped.
fn render_recent_item(row: &RecentBriefRow) -> String {
    if row.bookkeeping {
        let RecentBriefRow { brief_id, at, .. } = row;
        let at_short = format_at_short(at);
        return format!(
            r#"<li class="py-1 border-b border-slate-800 last:border-0 opacity-50">
  <a class="text-slate-400 hover:text-slate-300 font-mono text-sm" href="/brief/{brief_id}">{brief_id}</a>
  <span class="mx-2 px-2 py-0.5 rounded text-xs bg-slate-900 text-slate-500">bookkeeping</span>
  <span class="text-slate-600 text-xs">{at_short}</span>
</li>"#
        );
    }
    let (badge, label): (&str, &str) = if row.kind == "failed" && row.pr_landed {
        // Brief 592: "FSM Failed but PR landed" — less alarming
        // orange-yellow tone since the work did ship even though
        // the lifecycle treated it as a failure.
        ("bg-amber-700 text-amber-50", "Failed (PR merged)")
    } else if row.kind == "shipped" {
        ("bg-emerald-900 text-emerald-200", row.kind.as_str())
    } else if row.kind == "failed" {
        ("bg-rose-900 text-rose-200", row.kind.as_str())
    } else if row.kind == "submitted" {
        ("bg-slate-800 text-slate-300", row.kind.as_str())
    } else {
        // Walking: kind is the current node's role name.
        ("bg-indigo-900 text-indigo-200", row.kind.as_str())
    };
    let RecentBriefRow {
        brief_id,
        at,
        reason,
        ..
    } = row;
    let at_short = format_at_short(at);
    let reason_span = match reason {
        Some(r) => format!(r#"<span class="text-slate-500 text-xs ml-2">{r}</span>"#),
        None => String::new(),
    };
    format!(
        r#"<li class="py-1 border-b border-slate-800 last:border-0">
  <a class="text-indigo-300 hover:text-indigo-200 font-mono text-sm" href="/brief/{brief_id}">{brief_id}</a>
  <span class="mx-2 px-2 py-0.5 rounded text-xs {badge}">{label}</span>{reason_span}
  <span class="text-slate-500 text-xs">{at_short}</span>
</li>"#
    )
}

/// Trim sub-second and timezone suffixes off an RFC3339 timestamp and
/// swap the `T` separator for a space. Returns a borrowed Cow when the
/// input has no `.` (no allocation in that path).
fn format_at_short(at: &str) -> std::borrow::Cow<'_, str> {
    at.split_once('.')
        .map(|(head, _)| head)
        .map(|s| {
            std::borrow::Cow::Owned(
                s.trim_end_matches('Z')
                    .trim_end_matches("+00:00")
                    .replacen('T', " ", 1),
            )
        })
        .unwrap_or(std::borrow::Cow::Borrowed(at))
}

/// Count work-brief verdicts from `(bookkeeping, kind)` pairs, excluding
/// bookkeeping rows from all tallies.
///
/// Returns `(shipped, failed, walking, submitted)`. Bookkeeping entries
/// (first element `true`) are never counted regardless of their kind.
/// Exposed as `pub` so the integration test suite can verify the filter
/// guard with deterministic synthetic data without requiring Redis.
pub fn count_work_brief_verdicts(rows: &[(bool, &str)]) -> (usize, usize, usize, usize) {
    let mut shipped = 0usize;
    let mut failed = 0usize;
    let mut submitted = 0usize;
    let mut walking = 0usize;
    for &(bk, kind) in rows {
        if !bk {
            match kind {
                "shipped" => shipped += 1,
                "failed" => failed += 1,
                "submitted" => submitted += 1,
                _ => walking += 1,
            }
        }
    }
    (shipped, failed, walking, submitted)
}

/// Render the "N shown — X shipped, Y failed, ..." subtitle above the
/// recent-briefs list. Empty input → empty string.
///
/// Bookkeeping briefs (`brf_idx_*`) are counted in `n` (they appear in
/// the list) but are excluded from the shipped/failed/walking/submitted
/// breakdown — their terminal verdict reflects orchestrator bookkeeping,
/// not work outcomes, so including them skews the operator's read.
fn render_recent_counts(recent: &[RecentBriefRow]) -> String {
    if recent.is_empty() {
        return String::new();
    }
    let n = recent.len();
    let pairs: Vec<(bool, &str)> = recent
        .iter()
        .map(|r| (r.bookkeeping, r.kind.as_str()))
        .collect();
    let (shipped, failed, walking, submitted) = count_work_brief_verdicts(&pairs);
    format!(
        r#"<div class="text-slate-500 text-xs mb-1">{n} shown — {shipped} shipped, {failed} failed, {walking} walking, {submitted} submitted</div>"#
    )
}

// ---------- shipped-rate trend ----------

type ShippedRateSeries = (Vec<(bool, f64)>, f64, f64);

/// Compute the rolling shipped-rate series from `(bookkeeping, kind, at_rfc3339)` triples.
///
/// Filters to terminal (shipped or failed) non-bookkeeping records, orders
/// chronologically by `at` (RFC3339 UTC strings are lexicographically ordered for UTC),
/// then computes the trailing window rate (last `SHIPPED_RATE_WINDOW` records) at each
/// position.
///
/// Returns `None` when no terminal work records are present. On `Some`, returns a
/// `(series, rolling_pct, cumulative_pct)` triple where `series` is a chronological
/// vec of `(shipped_bool, rolling_pct_at_this_point)` pairs, `rolling_pct` is the
/// current (last-point) rate, and `cumulative_pct` is the all-time rate.
///
/// Bookkeeping exclusion is driven by the `bookkeeping` flag (element 0 of each row),
/// which the caller must derive from `BriefId::is_bookkeeping()` — the single resolver.
pub fn compute_shipped_rate_series(rows: &[(bool, &str, &str)]) -> Option<ShippedRateSeries> {
    let mut terminal: Vec<(&str, bool)> = rows
        .iter()
        .filter(|(bk, kind, _)| !bk && (*kind == "shipped" || *kind == "failed"))
        .map(|(_, kind, at)| (*at, *kind == "shipped"))
        .collect();

    if terminal.is_empty() {
        return None;
    }

    terminal.sort_by_key(|&(at, _)| at);

    let n = terminal.len();
    let shipped_total = terminal.iter().filter(|(_, s)| *s).count();
    let cumulative_pct = 100.0 * shipped_total as f64 / n as f64;

    let mut series: Vec<(bool, f64)> = Vec::with_capacity(n);
    for i in 0..n {
        let lo = i.saturating_sub(SHIPPED_RATE_WINDOW - 1);
        let win = &terminal[lo..=i];
        let shipped_in_win = win.iter().filter(|(_, s)| *s).count();
        let rolling_pct = 100.0 * shipped_in_win as f64 / win.len() as f64;
        series.push((terminal[i].1, rolling_pct));
    }

    let rolling_pct = series.last().map_or(0.0, |&(_, p)| p);
    Some((series, rolling_pct, cumulative_pct))
}

/// Render the shipped-rate trend chart as server-rendered HTML with an inline SVG bar chart.
///
/// Each bar represents one terminal work brief (chronological left→right):
/// - bar height = rolling rate at that point (% of chart height)
/// - bar color: emerald if the brief shipped, rose if failed
/// - dashed horizontal line marks the 50% target
///
/// Alongside the chart: current rolling figure and cumulative all-time figure.
fn render_shipped_rate_chart(series_opt: Option<&ShippedRateSeries>) -> String {
    let Some((points, rolling_pct, cumulative_pct)) = series_opt else {
        return r#"<p class="text-slate-500 text-xs italic">No terminal work briefs yet.</p>"#
            .to_string();
    };

    let n = points.len();
    let bar_w: u32 = 8;
    let chart_h: u32 = 56;
    let svg_w = n as u32 * bar_w + 2;
    let guide_y = chart_h / 2;
    let line_x2 = svg_w.saturating_sub(1);
    let bw = bar_w - 1;
    let window = SHIPPED_RATE_WINDOW;

    let mut bars = String::new();
    for (i, &(shipped, rolling)) in points.iter().enumerate() {
        let x = i as u32 * bar_w + 1;
        let bar_h = ((rolling / 100.0) * chart_h as f64).round() as u32;
        let bar_h = bar_h.clamp(1, chart_h);
        let y = chart_h - bar_h;
        let (fill, stroke) = if shipped {
            ("#064e3b", "#10b981")
        } else {
            ("#4c0519", "#f43f5e")
        };
        bars.push_str(&format!(
            r#"<rect x="{x}" y="{y}" width="{bw}" height="{bar_h}" fill="{fill}" stroke="{stroke}" stroke-width="0.5"/>"#
        ));
    }

    let rolling_display = rolling_pct.round() as u32;
    let cumulative_display = cumulative_pct.round() as u32;
    let (rate_class, target_label) = if *rolling_pct >= 50.0 {
        ("text-emerald-400", ">= 50% target")
    } else {
        ("text-rose-400", "below 50% target")
    };

    let guide_line = format!(
        "<line x1=\"1\" y1=\"{guide_y}\" x2=\"{line_x2}\" y2=\"{guide_y}\" \
         stroke=\"#475569\" stroke-width=\"0.5\" stroke-dasharray=\"2,2\"/>"
    );

    format!(
        r#"<div class="flex items-start gap-6">
  <div class="overflow-x-auto shrink-0">
    <svg width="{svg_w}" height="{chart_h}" xmlns="http://www.w3.org/2000/svg">
      {bars}
      {guide_line}
    </svg>
  </div>
  <div class="text-xs space-y-1 min-w-max">
    <div>rolling last {window}: <span class="font-mono {rate_class}">{rolling_display}%</span> <span class="text-slate-500">[{target_label}]</span></div>
    <div class="text-slate-400">cumulative: <span class="font-mono">{cumulative_display}%</span> all-time</div>
    <div class="text-slate-600">{n} terminal work briefs</div>
  </div>
</div>"#
    )
}

// ---------- brief detail ----------

/// Static body for the brief-detail page. `{id}` is the only substitution
/// point (header + SSE URL); every other brace is literal HTML/JS.
const BRIEF_DETAIL_BODY: &str = r#"
<p class="mb-4"><a class="text-indigo-300 hover:text-indigo-200" href="/">&larr; back</a></p>

<h2 class="text-lg font-semibold text-slate-200 mb-2">Brief <span class="font-mono">{id}</span></h2>

<div id="infra-blockers" class="hidden mb-4">
<h3 class="text-amber-300 font-semibold text-sm mb-1">Infrastructure blockers</h3>
<ul id="infra-blocker-list" class="space-y-1 text-sm"></ul>
</div>

<ul id="trace" class="space-y-1 text-sm"></ul>

<script>
function renderEvent(e) {
    const type_ = e.type || "?";
    const at = e.at || "";
    const pill = {
        event: "bg-slate-700 text-slate-200",
        tool_call: "bg-indigo-900 text-indigo-200",
        message: "bg-cyan-900 text-cyan-200",
        log: "bg-slate-800 text-slate-400",
        infra_blocker: "bg-amber-900 text-amber-200",
        done: (e.verdict === "shipped" ? "bg-emerald-900 text-emerald-200" : "bg-rose-900 text-rose-200"),
    }[type_] || "bg-slate-800 text-slate-300";
    const detail = (() => {
        if (type_ === "done") return `verdict=<b>${e.verdict}</b>`;
        if (type_ === "tool_call") return `${e.call.tool} ${JSON.stringify(e.call.args || {})}`;
        if (type_ === "message") return `to=${e.to} ${JSON.stringify(e.payload || {})}`;
        if (type_ === "log") return `[${e.level || "info"}] ${e.msg || ""}`;
        if (type_ === "infra_blocker") return `${e.detail || ""}`;
        return JSON.stringify(e.payload || {});
    })();
    return `<li class="py-1 border-b border-slate-800 last:border-0">
<span class="text-slate-500 font-mono text-xs">${at}</span>
<span class="mx-2 px-2 py-0.5 rounded text-xs ${pill}">${type_}</span>
<span class="text-slate-300">${detail}</span></li>`;
}

const traceList = document.getElementById("trace");
const es = new EventSource("/sse/brief/{id}/trace?from=0-0");
es.addEventListener("event", (e) => {
    const data = JSON.parse(e.data);
    if (traceList.querySelector("li.italic")) traceList.innerHTML = "";
    traceList.insertAdjacentHTML("beforeend", renderEvent(data));
    if (data.type === "infra_blocker") {
        const panel = document.getElementById("infra-blockers");
        const list = document.getElementById("infra-blocker-list");
        panel.classList.remove("hidden");
        list.insertAdjacentHTML("beforeend", `<li class="py-1 border-b border-amber-800 last:border-0 text-amber-200">${data.detail || ""}</li>`);
    }
    window.scrollTo(0, document.body.scrollHeight);
});
es.onerror = () => { /* auto-reconnect */ };
</script>
"#;

pub async fn brief_detail(Path(id): Path<String>) -> Html<String> {
    let body = BRIEF_DETAIL_BODY.replace("{id}", &id);
    Html(page(&format!("agentry — {id}"), &body))
}

// ---------- SSE ----------

#[derive(Deserialize, Default)]
pub struct TraceQuery {
    #[serde(default)]
    from: Option<String>,
}

pub async fn sse_verdicts(
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let rx = state.store.subscribe_verdicts();
    let live = BroadcastStream::new(rx).filter_map(|res| async move {
        match res {
            Ok(body) => Some(Ok::<_, Infallible>(
                Event::default().event("verdict").data(body),
            )),
            Err(_) => None,
        }
    });
    Sse::new(live).keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
}

pub async fn sse_brief_trace(
    Path(id): Path<String>,
    State(state): State<AppState>,
    Query(q): Query<TraceQuery>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let history = if q.from.as_deref() == Some("0-0") {
        state.store.fetch_trace(&id, 200).await.unwrap_or_default()
    } else {
        Vec::new()
    };
    let history_stream = stream::iter(history.into_iter().filter_map(|ev| {
        serde_json::to_string(&ev)
            .ok()
            .map(|body| Ok::<_, Infallible>(Event::default().event("event").data(body)))
    }));
    let rx = state.store.subscribe_trace(&id);
    let live = BroadcastStream::new(rx).filter_map(|res| async move {
        match res {
            Ok(body) => Some(Ok::<_, Infallible>(
                Event::default().event("event").data(body),
            )),
            Err(_) => None,
        }
    });
    Sse::new(history_stream.chain(live))
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
}

// ---------- M2 registry editor ----------

fn split_csv(s: &str) -> Vec<String> {
    s.split(',')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(String::from)
        .collect()
}

fn split_lines(s: &str) -> Vec<String> {
    s.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(String::from)
        .collect()
}

// ---------- Roles ----------

pub async fn roles_list(State(state): State<AppState>) -> Result<Html<String>, AppError> {
    let items: Vec<(String, AgentRole)> = state.store.list::<AgentRole>("role").await?;
    let mut rows = String::new();
    for (key, r) in &items {
        let name = r.name.0.as_str();
        let version = r.version;
        let model = r.model.as_deref().unwrap_or("");
        let image = r.image.as_str();
        rows.push_str(&format!(
            r#"<tr class="border-b border-slate-800">
<td class="py-2 font-mono text-sm text-slate-200">{name}</td>
<td class="py-2 font-mono text-xs text-slate-400">v{version}</td>
<td class="py-2 text-sm text-slate-300">{model}</td>
<td class="py-2 text-xs text-slate-400 font-mono">{image}</td>
<td class="py-2 text-xs text-slate-600 font-mono">{key}</td>
</tr>"#
        ));
    }
    if rows.is_empty() {
        rows = r#"<tr><td colspan="5" class="py-4 text-slate-500 italic text-sm">No roles yet.</td></tr>"#.into();
    }
    Ok(Html(page(
        "agentry — roles",
        &format!(
            r#"<div class="flex items-center mb-4">
<h2 class="text-lg font-semibold text-slate-200">Roles</h2>
<a href="/roles/new" class="ml-auto px-3 py-1 rounded bg-indigo-700 hover:bg-indigo-600 text-white text-sm">+ new role</a>
</div>
<table class="w-full">
<thead><tr class="text-slate-500 text-xs uppercase tracking-wider border-b border-slate-700">
<th class="text-left py-2">name</th><th class="text-left py-2">version</th>
<th class="text-left py-2">model</th><th class="text-left py-2">image</th><th class="text-left py-2">redis key</th></tr></thead>
<tbody>{rows}</tbody></table>"#
        ),
    )))
}

pub async fn role_new_form() -> Html<String> {
    let body = r##"<h2 class="text-lg font-semibold text-slate-200 mb-4">New role</h2>
<form method="POST" action="/roles" class="space-y-4">
  <div><label class="block text-sm text-slate-400 mb-1">name <span class="text-xs text-slate-600">(lowercase, hyphens)</span></label>
    <input name="name" required pattern="[a-z0-9-]+" class="w-full bg-slate-900 border border-slate-700 rounded px-3 py-2 text-slate-100"></div>
  <div><label class="block text-sm text-slate-400 mb-1">model <span class="text-xs text-slate-600">(optional)</span></label>
    <input name="model" placeholder="claude-opus-4-7 / grok-4 / gemini-2-flash" class="w-full bg-slate-900 border border-slate-700 rounded px-3 py-2 text-slate-100"></div>
  <div><label class="block text-sm text-slate-400 mb-1">base image <span class="text-xs text-slate-600">(stock public image; spawner installs binaries + execs entrypoint)</span></label>
    <input name="image" required placeholder="docker.io/library/alpine:3.21" class="w-full bg-slate-900 border border-slate-700 rounded px-3 py-2 font-mono text-sm text-slate-100"></div>
  <div><label class="block text-sm text-slate-400 mb-1">substrate</label>
    <select name="substrate_class" class="bg-slate-900 border border-slate-700 rounded px-3 py-2 text-slate-100">
      <option value="podman" selected>podman</option><option value="docker">docker</option>
      <option value="lxc">lxc</option><option value="ssh">ssh</option><option value="vm">vm</option>
    </select></div>
  <div><label class="block text-sm text-slate-400 mb-1">package manager <span class="text-xs text-slate-600">(alpine:apk | debian:apt)</span></label>
    <select name="package_manager" required class="bg-slate-900 border border-slate-700 rounded px-3 py-2 text-slate-100">
      <option value="apk" selected>apk (alpine)</option><option value="apt">apt (debian/ubuntu)</option>
    </select></div>
  <div><label class="block text-sm text-slate-400 mb-1">entrypoint script <span class="text-xs text-slate-600">(bash; reads startup JSON on stdin, emits NDJSON events on stdout)</span></label>
    <textarea name="entrypoint_script" rows="10" required placeholder="#!/usr/bin/env bash&#10;set -euo pipefail&#10;cat > /dev/null&#10;printf '{&quot;at&quot;:&quot;%s&quot;,&quot;type&quot;:&quot;done&quot;,&quot;verdict&quot;:&quot;shipped&quot;}\n' &quot;$(date -Iseconds)&quot;" class="w-full bg-slate-900 border border-slate-700 rounded px-3 py-2 font-mono text-xs text-slate-100"></textarea></div>
  <div><label class="block text-sm text-slate-400 mb-1">system prompt <span class="text-xs text-slate-600">(optional, or @file://path)</span></label>
    <textarea name="system_prompt" rows="4" class="w-full bg-slate-900 border border-slate-700 rounded px-3 py-2 text-sm text-slate-100"></textarea></div>
  <div><label class="block text-sm text-slate-400 mb-1">binaries <span class="text-xs text-slate-600">(CSV; extras on top of baseline bash/coreutils/jq/ca-certificates)</span></label>
    <input name="binaries_csv" placeholder="git,curl" class="w-full bg-slate-900 border border-slate-700 rounded px-3 py-2 font-mono text-sm text-slate-100"></div>
  <div><label class="block text-sm text-slate-400 mb-1">tool allowlist <span class="text-xs text-slate-600">(CSV)</span></label>
    <input name="tool_allowlist_csv" placeholder="read,edit,bash:cargo" class="w-full bg-slate-900 border border-slate-700 rounded px-3 py-2 font-mono text-sm text-slate-100"></div>
  <div><label class="block text-sm text-slate-400 mb-1">permit scope <span class="text-xs text-slate-600">(one per line)</span></label>
    <textarea name="permit_scope_lines" rows="3" placeholder="fs:read:/workspace/**&#10;fs:write:/workspace/**&#10;net:deny:*" class="w-full bg-slate-900 border border-slate-700 rounded px-3 py-2 font-mono text-sm text-slate-100"></textarea></div>
  <div><label class="block text-sm text-slate-400 mb-1">mcp servers <span class="text-xs text-slate-600">(JSON array, optional)</span></label>
    <textarea name="mcp_servers_json" rows="3" placeholder='[{"name":"ra-query","command":"/usr/local/bin/ra-query","args":["mcp"]}]' class="w-full bg-slate-900 border border-slate-700 rounded px-3 py-2 font-mono text-sm text-slate-100"></textarea></div>
  <div><label class="block text-sm text-slate-400 mb-1">passthru env <span class="text-xs text-slate-600">(CSV of env-var names read from orchestratord env, e.g. XAI_API_KEY)</span></label>
    <input name="passthru_env_csv" placeholder="XAI_API_KEY,GEMINI_API_KEY" class="w-full bg-slate-900 border border-slate-700 rounded px-3 py-2 font-mono text-sm text-slate-100"></div>
  <div><label class="block text-sm text-slate-400 mb-1">bind mounts <span class="text-xs text-slate-600">(one per line: <code>source:target[:ro]</code>)</span></label>
    <textarea name="mounts_lines" rows="3" placeholder="/var/home/yg/.local/bin/claude:/usr/local/bin/claude:ro&#10;/var/home/yg/.claude/.credentials.json:/root/.claude/.credentials.json:ro" class="w-full bg-slate-900 border border-slate-700 rounded px-3 py-2 font-mono text-sm text-slate-100"></textarea></div>
  <button type="submit" class="px-4 py-2 rounded bg-indigo-700 hover:bg-indigo-600 text-white">save (auto v=next)</button>
</form>"##;
    Html(page("agentry — new role", body))
}

#[derive(Deserialize)]
pub struct RoleForm {
    name: String,
    model: Option<String>,
    image: String,
    substrate_class: String,
    package_manager: String,
    entrypoint_script: String,
    system_prompt: Option<String>,
    binaries_csv: String,
    tool_allowlist_csv: String,
    permit_scope_lines: String,
    mcp_servers_json: String,
    #[serde(default)]
    passthru_env_csv: String,
    #[serde(default)]
    mounts_lines: String,
}

/// Parse and validate the `mcp_servers_json` form field.
/// Empty → empty vec. Non-empty → parse as `Vec<McpServer>`, validate each
/// entry. Returns an error describing the first validation failure.
fn parse_mcp_servers_json(json: &str) -> anyhow::Result<Vec<McpServer>> {
    if json.trim().is_empty() {
        return Ok(Vec::new());
    }
    let servers: Vec<McpServer> =
        serde_json::from_str(json).map_err(|e| anyhow::anyhow!("mcp_servers_json: {e}"))?;
    for server in &servers {
        orchestrator_types::validate_mcp_server(server)
            .map_err(|e| anyhow::anyhow!("mcp_servers_json: {e}"))?;
    }
    Ok(servers)
}

/// Parse `source:target[:ro]` lines into `Mount` records.
fn parse_mounts(s: &str) -> Vec<orchestrator_types::Mount> {
    s.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let parts: Vec<&str> = l.split(':').collect();
            match parts.as_slice() {
                [src, tgt] => Some(orchestrator_types::Mount {
                    source: (*src).into(),
                    target: (*tgt).into(),
                    readonly: false,
                }),
                [src, tgt, "ro"] => Some(orchestrator_types::Mount {
                    source: (*src).into(),
                    target: (*tgt).into(),
                    readonly: true,
                }),
                _ => None,
            }
        })
        .collect()
}

pub async fn role_create(
    State(state): State<AppState>,
    Form(f): Form<RoleForm>,
) -> Result<Redirect, AppError> {
    let substrate_class: SubstrateClass = serde_json::from_value(Value::String(f.substrate_class))
        .map_err(|e| anyhow::anyhow!("invalid substrate_class: {e}"))?;
    let package_manager: PackageManager = serde_json::from_value(Value::String(f.package_manager))
        .map_err(|e| anyhow::anyhow!("invalid package_manager: {e}"))?;

    if f.entrypoint_script.trim().is_empty() {
        return Err(anyhow::anyhow!("entrypoint_script is required").into());
    }

    let mcp_servers = parse_mcp_servers_json(&f.mcp_servers_json)?;

    let model = f.model.filter(|s| !s.trim().is_empty());
    let system_prompt = f.system_prompt.filter(|s| !s.trim().is_empty());

    let version = state.store.next_version("role", &f.name).await?;
    let role = AgentRole {
        verified_anchor_kinds: vec![],
        name: RoleName(f.name),
        version,
        model,
        system_prompt,
        image: f.image,
        substrate_class,
        package_manager,
        entrypoint_script: f.entrypoint_script,
        exitpoint_script: None,
        binaries: split_csv(&f.binaries_csv),
        mcp_servers,
        tool_allowlist: ToolAllowlist(split_csv(&f.tool_allowlist_csv)),
        allowed_tools: None,
        permit_scope: PermitScope(split_lines(&f.permit_scope_lines)),
        passthru_env: split_csv(&f.passthru_env_csv),
        extra_bootstrap: vec![],
        mounts: parse_mounts(&f.mounts_lines),
        // Dashboard form doesn't surface workspace_mount yet; dashboard-
        // created roles default to no workspace. Future issue extends the
        // form when a dashboard-author wants a workspace-using role.
        workspace_mount: None,
        sccache: false,
        precondition: None,
        tool_packs: vec![],
        // Dashboard form doesn't surface recon_phase yet; dashboard-created
        // roles default to the single-pass write lifecycle.
        recon_phase: false,
        container_redis_url: None,
    };
    state
        .store
        .save("role", &role.name.0, role.version, &role)
        .await?;
    Ok(Redirect::to("/roles"))
}

// ---------- Teams ----------

pub async fn teams_list(State(state): State<AppState>) -> Result<Html<String>, AppError> {
    let items: Vec<(String, TeamTopology)> = state.store.list::<TeamTopology>("team").await?;
    let mut rows = String::new();
    for (key, t) in &items {
        let name = t.name.0.as_str();
        let version = t.version;
        let roles = t
            .roles
            .iter()
            .map(|r| format!("{}@v{}", r.name.0, r.version))
            .collect::<Vec<_>>()
            .join(", ");
        let terminal_owned = format!("{}@v{}", t.terminal_role.name.0, t.terminal_role.version);
        let terminal = terminal_owned.as_str();
        rows.push_str(&format!(
            r#"<tr class="border-b border-slate-800">
<td class="py-2 font-mono text-sm text-slate-200">{name}</td>
<td class="py-2 font-mono text-xs text-slate-400">v{version}</td>
<td class="py-2 text-sm text-slate-300">{roles}</td>
<td class="py-2 text-xs font-mono text-slate-400">{terminal}</td>
<td class="py-2 text-xs text-slate-600 font-mono">{key}</td>
</tr>"#
        ));
    }
    if rows.is_empty() {
        rows = r#"<tr><td colspan="5" class="py-4 text-slate-500 italic text-sm">No teams yet.</td></tr>"#.into();
    }
    Ok(Html(page(
        "agentry — teams",
        &format!(
            r#"<div class="flex items-center mb-4">
<h2 class="text-lg font-semibold text-slate-200">Teams</h2>
<a href="/teams/new" class="ml-auto px-3 py-1 rounded bg-indigo-700 hover:bg-indigo-600 text-white text-sm">+ new team</a>
</div>
<table class="w-full">
<thead><tr class="text-slate-500 text-xs uppercase tracking-wider border-b border-slate-700">
<th class="text-left py-2">name</th><th class="text-left py-2">version</th>
<th class="text-left py-2">roles</th><th class="text-left py-2">terminal</th><th class="text-left py-2">redis key</th></tr></thead>
<tbody>{rows}</tbody></table>"#
        ),
    )))
}

pub async fn team_new_form() -> Html<String> {
    let body = r#"<h2 class="text-lg font-semibold text-slate-200 mb-4">New team</h2>
<form method="POST" action="/teams" class="space-y-4">
  <div><label class="block text-sm text-slate-400 mb-1">name</label>
    <input name="name" required pattern="[a-z0-9-]+" class="w-full bg-slate-900 border border-slate-700 rounded px-3 py-2 text-slate-100"></div>
  <div><label class="block text-sm text-slate-400 mb-1">roles <span class="text-xs text-slate-600">(CSV, in order)</span></label>
    <input name="roles_csv" required placeholder="archaeologist,prescriber,coder-rust,reviewer,shipper" class="w-full bg-slate-900 border border-slate-700 rounded px-3 py-2 font-mono text-sm text-slate-100"></div>
  <div><label class="block text-sm text-slate-400 mb-1">message graph <span class="text-xs text-slate-600">(one per line: <code>from -> to</code> or <code>from -> to :overrides_key</code>)</span></label>
    <textarea name="graph_lines" rows="6" placeholder="archaeologist -> prescriber&#10;prescriber -> coder-rust :permit_overrides&#10;coder-rust -> reviewer&#10;reviewer -> shipper" class="w-full bg-slate-900 border border-slate-700 rounded px-3 py-2 font-mono text-sm text-slate-100"></textarea></div>
  <div><label class="block text-sm text-slate-400 mb-1">terminal role</label>
    <input name="terminal_role" required placeholder="shipper" class="w-full bg-slate-900 border border-slate-700 rounded px-3 py-2 font-mono text-sm text-slate-100"></div>
  <div><label class="block text-sm text-slate-400 mb-1">max retries</label>
    <input name="max_retries" type="number" min="0" value="0" class="w-24 bg-slate-900 border border-slate-700 rounded px-3 py-2 text-slate-100"></div>
  <button type="submit" class="px-4 py-2 rounded bg-indigo-700 hover:bg-indigo-600 text-white">save (auto v=next)</button>
</form>"#;
    Html(page("agentry — new team", body))
}

#[derive(Deserialize)]
pub struct TeamForm {
    name: String,
    roles_csv: String,
    graph_lines: String,
    terminal_role: String,
    max_retries: u32,
}

fn parse_role_ref(token: &str) -> RoleRef {
    // Accept either "name" (defaults to v1) or "name@vN".
    let trimmed = token.trim();
    if let Some((name, ver)) = trimmed.rsplit_once("@v") {
        if let Ok(version) = ver.parse::<u32>() {
            return RoleRef {
                name: RoleName(name.to_string()),
                version,
            };
        }
    }
    RoleRef {
        name: RoleName(trimmed.to_string()),
        version: 1,
    }
}

fn parse_edge(line: &str) -> Option<MessageEdge> {
    // Format: "from -> to" or "from -> to :overrides_key", with each
    // endpoint optionally version-pinned as "name@vN" (defaults to v1).
    let (edge_part, overrides) = match line.split_once(':') {
        Some((e, rest)) => (e.trim(), Some(rest.trim().to_string())),
        None => (line.trim(), None),
    };
    let (from, to) = edge_part.split_once("->")?;
    Some(MessageEdge {
        from: parse_role_ref(from),
        to: parse_role_ref(to),
        permit_overrides_from: overrides,
        rework_target: None,
        gate_policy: None,
    })
}

pub async fn team_create(
    State(state): State<AppState>,
    Form(f): Form<TeamForm>,
) -> Result<Redirect, AppError> {
    let roles: Vec<RoleRef> = split_csv(&f.roles_csv)
        .iter()
        .map(|s| parse_role_ref(s))
        .collect();
    if roles.is_empty() {
        return Err(AppError(anyhow::anyhow!(
            "team must have at least one role"
        )));
    }
    let edges: Vec<MessageEdge> = split_lines(&f.graph_lines)
        .iter()
        .filter_map(|l| parse_edge(l))
        .collect();

    let version = state.store.next_version("team", &f.name).await?;
    let team = TeamTopology {
        name: TeamName(f.name),
        version,
        roles,
        message_graph: edges,
        terminal_role: parse_role_ref(&f.terminal_role),
        max_retries: f.max_retries,
        node_classes: HashMap::new(),
    };
    state
        .store
        .save("team", &team.name.0, team.version, &team)
        .await?;
    Ok(Redirect::to("/teams"))
}

// ---------- Projects ----------

pub async fn projects_list(State(state): State<AppState>) -> Result<Html<String>, AppError> {
    let items: Vec<(String, Project)> = state.store.list::<Project>("project").await?;
    let mut rows = String::new();
    for (key, p) in &items {
        let slug = p.slug.0.as_str();
        let name = p.name.as_str();
        let default_topo = p
            .default_topology
            .as_ref()
            .map(|t| t.0.as_str())
            .unwrap_or("");
        rows.push_str(&format!(
            r#"<tr class="border-b border-slate-800">
<td class="py-2 font-mono text-sm text-slate-200">{slug}</td>
<td class="py-2 text-sm text-slate-300">{name}</td>
<td class="py-2 text-xs font-mono text-slate-400">{default_topo}</td>
<td class="py-2 text-xs text-slate-600 font-mono">{key}</td>
</tr>"#
        ));
    }
    if rows.is_empty() {
        rows = r#"<tr><td colspan="4" class="py-4 text-slate-500 italic text-sm">No projects yet.</td></tr>"#.into();
    }
    Ok(Html(page(
        "agentry — projects",
        &format!(
            r#"<div class="flex items-center mb-4">
<h2 class="text-lg font-semibold text-slate-200">Projects</h2>
<a href="/projects/new" class="ml-auto px-3 py-1 rounded bg-indigo-700 hover:bg-indigo-600 text-white text-sm">+ new project</a>
</div>
<table class="w-full">
<thead><tr class="text-slate-500 text-xs uppercase tracking-wider border-b border-slate-700">
<th class="text-left py-2">slug</th><th class="text-left py-2">name</th>
<th class="text-left py-2">default topology</th><th class="text-left py-2">redis key</th></tr></thead>
<tbody>{rows}</tbody></table>"#
        ),
    )))
}

pub async fn project_new_form() -> Html<String> {
    let body = r#"<h2 class="text-lg font-semibold text-slate-200 mb-4">New project</h2>
<form method="POST" action="/projects" class="space-y-4">
  <div><label class="block text-sm text-slate-400 mb-1">slug <span class="text-xs text-slate-600">(lowercase)</span></label>
    <input name="slug" required pattern="[a-z0-9-]+" class="w-full bg-slate-900 border border-slate-700 rounded px-3 py-2 font-mono text-sm text-slate-100"></div>
  <div><label class="block text-sm text-slate-400 mb-1">display name</label>
    <input name="name" required class="w-full bg-slate-900 border border-slate-700 rounded px-3 py-2 text-slate-100"></div>
  <div><label class="block text-sm text-slate-400 mb-1">forges <span class="text-xs text-slate-600">(one per line: forge-slug:owner/repo)</span></label>
    <textarea name="forges_lines" rows="2" required placeholder="agency:yg/qbot-core" class="w-full bg-slate-900 border border-slate-700 rounded px-3 py-2 font-mono text-sm text-slate-100"></textarea></div>
  <div class="grid grid-cols-2 gap-4">
    <div><label class="block text-sm text-slate-400 mb-1">default topology</label>
      <input name="default_topology" placeholder="qbot-issue-team" class="w-full bg-slate-900 border border-slate-700 rounded px-3 py-2 font-mono text-sm text-slate-100"></div>
    <div><label class="block text-sm text-slate-400 mb-1">steward topology</label>
      <input name="steward_topology" placeholder="qbot-steward" class="w-full bg-slate-900 border border-slate-700 rounded px-3 py-2 font-mono text-sm text-slate-100"></div>
  </div>
  <h3 class="text-sm font-semibold text-slate-300 mt-6">Standing orders</h3>
  <div class="grid grid-cols-3 gap-4">
    <div><label class="block text-sm text-slate-400 mb-1">tokens/day</label>
      <input name="tokens_daily" type="number" min="0" class="w-full bg-slate-900 border border-slate-700 rounded px-3 py-2 text-slate-100"></div>
    <div><label class="block text-sm text-slate-400 mb-1">usd/day</label>
      <input name="usd_daily" type="number" step="0.01" min="0" class="w-full bg-slate-900 border border-slate-700 rounded px-3 py-2 text-slate-100"></div>
    <div><label class="block text-sm text-slate-400 mb-1">default escalation</label>
      <select name="default_escalation" class="w-full bg-slate-900 border border-slate-700 rounded px-3 py-2 text-slate-100">
        <option value="supervised" selected>supervised</option>
        <option value="autonomous">autonomous</option>
        <option value="manual">manual</option>
      </select></div>
  </div>
  <div><label class="block text-sm text-slate-400 mb-1">priorities <span class="text-xs text-slate-600">(one per line)</span></label>
    <textarea name="priorities_lines" rows="3" class="w-full bg-slate-900 border border-slate-700 rounded px-3 py-2 text-sm text-slate-100"></textarea></div>
  <div><label class="block text-sm text-slate-400 mb-1">forbidden <span class="text-xs text-slate-600">(one per line)</span></label>
    <textarea name="forbidden_lines" rows="3" placeholder="git:force-push:main" class="w-full bg-slate-900 border border-slate-700 rounded px-3 py-2 font-mono text-sm text-slate-100"></textarea></div>
  <button type="submit" class="px-4 py-2 rounded bg-indigo-700 hover:bg-indigo-600 text-white">save</button>
</form>"#;
    Html(page("agentry — new project", body))
}

#[derive(Deserialize)]
pub struct ProjectForm {
    slug: String,
    name: String,
    forges_lines: String,
    default_topology: String,
    steward_topology: String,
    tokens_daily: Option<u64>,
    usd_daily: Option<f64>,
    default_escalation: String,
    priorities_lines: String,
    forbidden_lines: String,
}

pub async fn project_create(
    State(state): State<AppState>,
    Form(f): Form<ProjectForm>,
) -> Result<Redirect, AppError> {
    let default_escalation: EscalationMode =
        serde_json::from_value(Value::String(f.default_escalation))
            .map_err(|e| anyhow::anyhow!("invalid default_escalation: {e}"))?;

    let project = Project {
        slug: ProjectSlug(f.slug),
        name: f.name,
        forges: split_lines(&f.forges_lines),
        default_topology: match f.default_topology.trim() {
            "" => None,
            s => Some(TeamName(s.to_string())),
        },
        steward_topology: match f.steward_topology.trim() {
            "" => None,
            s => Some(TeamName(s.to_string())),
        },
        standing_orders: StandingOrders {
            tokens_daily: f.tokens_daily,
            usd_daily: f.usd_daily,
            default_escalation,
            priorities: split_lines(&f.priorities_lines),
            forbidden: split_lines(&f.forbidden_lines),
        },
        repo_url: None,
        base_branch: None,
        max_concurrent_briefs: None,
    };
    state
        .store
        .save("project", &project.slug.0, 1, &project)
        .await?;
    Ok(Redirect::to("/projects"))
}

// ---------- shell page ----------

fn page(title: &str, body_html: &str) -> String {
    page_with_head_extras(title, "", body_html)
}

/// `page` variant that splices `head_extras` into the document `<head>`
/// AFTER the standard meta tags and tailwind script. Created for brief
/// 592's scoped 15s auto-refresh on the index page; the global `page`
/// helper is deliberately untouched so trace views, captain-decide
/// forms, and other routes do NOT auto-refresh and interrupt operator
/// input. Pass an empty string to opt out (the default `page` does).
fn page_with_head_extras(title: &str, head_extras: &str, body_html: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="en" class="dark">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>{title}</title>
  <script src="https://cdn.tailwindcss.com"></script>
  {head_extras}
</head>
<body class="bg-slate-950 text-slate-200 font-sans min-h-screen">
  <header class="max-w-5xl mx-auto p-6 border-b border-slate-800 flex items-center gap-6">
    <a href="/" class="text-xl font-semibold text-slate-100">agentry</a>
    <nav class="flex gap-4 text-sm text-slate-400">
      <a href="/" class="hover:text-slate-200">briefs</a>
      <a href="/roles" class="hover:text-slate-200">roles</a>
      <a href="/teams" class="hover:text-slate-200">teams</a>
      <a href="/projects" class="hover:text-slate-200">projects</a>
    </nav>
    <span class="ml-auto text-slate-500 text-xs">M2</span>
  </header>
  <main class="max-w-5xl mx-auto p-6">
    {body_html}
  </main>
</body>
</html>"#
    )
}
