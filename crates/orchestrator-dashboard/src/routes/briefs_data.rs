//! Brief inventory / data assembly for the dashboard views — FSM
//! state-key derivation, orphan-body scan, recent-brief history rows,
//! and the shipped-rate series. Relocated from `views.rs` (#1949 V1);
//! HTML rendering stays in `render.rs`, handlers in `views.rs`.

use orchestrator_infra::redis_io;
use orchestrator_infra::redis_io::redis_value_as_str;
use orchestrator_types::brief::{brief_body_scan_pattern, brief_state_scan_pattern, BriefId};
use orchestrator_types::lifecycle::{BriefState, BriefStateRecord, Reason};
use orchestrator_types::run_data::RunData;
use orchestrator_types::TeamTopology;
use redis::AsyncCommands;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use crate::store::DashboardStore;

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
pub(super) const SHIPPED_RATE_WINDOW: usize = 10;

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

/// Per-candidate orphan check. Returns `Some(row)` for two distinct
/// non-`:state` cases (per `monitoring.md ## DashboardStore`, "Recon
/// visibility"):
/// - a brief that is **claimed but not state-minted** — its `walker_claim`
///   exists (a driver acquired it) but its `:state` key does not — is in the
///   recon pass (recon runs before the FSM mints state, `recon_gate.md`). It is
///   **not** orphaned; emit a `recon` row, checked FIRST so the `xlen == 0`
///   orphan filter below never hides an empty-trace recon brief. This is a
///   display-layer derivation over existing keys — no `BriefState` variant, no
///   daemon-side write;
/// - otherwise the genuine-orphan rules apply (state-key absent, trace
///   non-empty, terminal role did not emit a `done shipped` in the tail).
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

    // Recon visibility (#1968): a claimed-but-not-state-minted brief — its
    // `walker_claim` exists, its `:state` does not (already true here) — is in
    // the recon pass (recon runs before the FSM mints state). Derive `recon`
    // from the existing walker_claim key BEFORE the `xlen == 0` orphan filter,
    // so an empty-trace recon brief is surfaced rather than dropped.
    let walker_claimed: bool = conn
        .exists(brief_id.key_walker_claim())
        .await
        .unwrap_or(false);
    if walker_claimed {
        let body_str: String = conn.get(body_key).await.unwrap_or(None)?;
        let body_v = serde_json::from_str::<Value>(&body_str).ok()?;
        return Some(build_recon_row(brief_id.0, &body_v));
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

/// Populate the common synthetic-row fields shared by the orphan and recon
/// surfaces — id, topology, submitted_at, payload.target_repo / pr_title, and
/// the issue_number / issue_title "what" blurb — from the brief body when
/// present. The caller stamps the distinguishing `_dashboard_state`.
fn build_bodyless_row_common(brief_id: String, body_v: &Value) -> serde_json::Map<String, Value> {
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
    // Surface issue_number / issue_title for the "what" blurb.
    if let Some(payload) = body_v.get("payload") {
        let mut row_payload = serde_json::Map::new();
        if let Some(n) = payload.get("issue_number").cloned() {
            row_payload.insert("issue_number".into(), n);
        }
        if let Some(t) = payload.get("issue_title").cloned() {
            row_payload.insert("issue_title".into(), t);
        }
        if !row_payload.is_empty() {
            map.insert("payload".into(), Value::Object(row_payload));
        }
    }
    map
}

/// Build the synthetic orphan row (`_dashboard_state = "orphaned"`)
/// surfaced in the index template.
///
/// `pub` so the peer integration-test crate can assert the data-layer
/// derivation (the `_dashboard_state` tag) without redis or HTML.
pub fn build_orphan_row(brief_id: String, body_v: &Value) -> Value {
    let mut map = build_bodyless_row_common(brief_id, body_v);
    map.insert(
        "_dashboard_state".into(),
        Value::String("orphaned".to_string()),
    );
    Value::Object(map)
}

/// Build the synthetic recon row (`_dashboard_state = "recon"`) for a brief
/// that is claimed but not yet state-minted — its `walker_claim` exists, its
/// `:state` does not — i.e. in the recon pass that runs before the FSM mints
/// state (#1968). Distinct from the orphan row: the recon brief is healthy and
/// in-flight, not a wedge to recover.
///
/// `pub` so the peer integration-test crate can assert the data-layer
/// derivation (the `_dashboard_state` tag) without redis or HTML.
pub fn build_recon_row(brief_id: String, body_v: &Value) -> Value {
    let mut map = build_bodyless_row_common(brief_id, body_v);
    map.insert(
        "_dashboard_state".into(),
        Value::String("recon".to_string()),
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

pub(super) type ShippedRateSeries = (Vec<(bool, f64)>, f64, f64);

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
