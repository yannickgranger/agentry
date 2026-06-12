//! Watchdog — long-running task that diagnoses each agent matched by a
//! `Selector` against the agent index, calls the diagnostic LLM (Mistral)
//! for a per-agent stuck/ok judgment, and emits one `EventKind::Status` per
//! agent per tick. Runs alongside the projector inside the daemon.
//!
//! Morphology-agnostic by construction: the unit is the Selector (a SQL
//! string against `State::query`), not the brief or cohort. Cohort
//! labels are query parameters in selectors, never first-class entities
//! here.
//!
//! Cost shape: one diagnostic LLM HTTPS call per running agent per tick. With
//! 5 running agents and a 60s tick, that's ~300 calls/hour ≈ $0.60/hr.
//!
//! Failure model: any per-agent error (judge LLM HTTP failure, malformed
//! response, evidence-scan error) is logged and skipped. The watchdog
//! is a best-effort augmentation; it must never crash the daemon or
//! block brief execution. If `MISTRAL_API_KEY` is absent at startup, the
//! daemon does not spawn the watchdog at all — see `daemon.rs`.

use crate::spawner::container_name;
use orchestrator_infra::config::WatchdogConfig;
use orchestrator_infra::redis_io::redis_value_as_str;
use orchestrator_observe::state::State;
use orchestrator_types::{BriefId, Event, EventKind};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as JsonValue};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

const DEFAULT_EVIDENCE_CAP: usize = 200;
/// Cold-start evidence cap — events sent to the diagnostic LLM on the FIRST
/// judgment for a previously-unseen agent_id. Anchors the rolling summary
/// that the next tick continues from. Much smaller than the pre-delta
/// `DEFAULT_EVIDENCE_CAP` since older context lives in the summary, not
/// in the raw trace tail.
const DEFAULT_COLD_CAP: usize = 50;
/// Delta-tick evidence cap — events sent to the diagnostic LLM on subsequent
/// judgments, strictly newer than the prior tick's cursor. Bounds the
/// per-tick payload for any agent that bursts events.
const DEFAULT_DELTA_CAP: usize = 50;
/// Redis stream name for the watchdog's request/response audit log.
/// Calibration surface — tail it (`XRANGE agentry:watchdog:audit - +`) to
/// verify per-tick payload size is actually dropping after the delta
/// change, and to see exactly what each tick ships to the diagnostic LLM (Mistral).
const WATCHDOG_AUDIT_STREAM: &str = "agentry:watchdog:audit";
const WATCHDOG_AUDIT_MAXLEN: usize = 10_000;
/// TTL on the per-agent state key so abandoned agent ids don't leave
/// stale summaries that would mis-attribute a future re-use of the same
/// id. 24h is comfortably longer than the wall-clock reaper budget.
const WATCHDOG_STATE_TTL_SECONDS: u64 = 86_400;
/// Output token cap on the judge LLM response — accommodates ok/stuck/reason
/// plus a `summary` field up to ~400 tokens.
const SUMMARY_MAX_TOKENS: u32 = 1024;

/// A named read-only SQL query against the agent index. The watchdog
/// tick iterates these; each row in a selector's result becomes one
/// diagnostic LLM call and one Status event.
#[derive(Clone, Debug)]
pub struct Selector {
    pub name: String,
    pub sql: String,
}

/// Watchdog runtime configuration. Constructed once at daemon startup.
#[derive(Clone, Debug)]
pub struct Watchdog {
    pub selectors: Vec<Selector>,
    pub tick_interval: Duration,
    pub judge_api_url: String,
    pub judge_model: String,
    pub judge_api_key: String,
    pub evidence_event_cap: usize,
    /// Number of consecutive `stuck=true` Status verdicts on the same
    /// agent before the watchdog kills its container. Env-overridable
    /// via `AGENTRY_WATCHDOG__STUCK_THRESHOLD`.
    pub stuck_threshold: u32,
    /// Minimum number of distinct event payloads in the recent
    /// evidence tail required before a `stuck=true` verdict is allowed
    /// to escalate to a container kill. Defends against false positives
    /// on legitimate long-poll-loop agents (e.g. ci-watcher) whose tail
    /// is the same payload repeating but whose work is healthy.
    /// Env-overridable via `AGENTRY_WATCHDOG__DISTINCT_PAYLOAD_THRESHOLD`.
    pub distinct_payload_threshold: usize,
}

impl Watchdog {
    /// Build a Watchdog with the v1 default selector vec
    /// (a single 'all_running' selector). Caller supplies the API key.
    pub fn new_default(cfg: &WatchdogConfig, judge_api_key: String) -> Self {
        Self {
            selectors: vec![Selector {
                name: "all_running".into(),
                sql: "SELECT agent_id, brief_id, role_name, project, started_at, last_event_at FROM agents WHERE status = 'running'".into(),
            }],
            tick_interval: Duration::from_secs(cfg.tick_seconds),
            judge_api_url: cfg.judge_api_url.clone(),
            judge_model: cfg.judge_model.clone(),
            judge_api_key,
            evidence_event_cap: DEFAULT_EVIDENCE_CAP,
            stuck_threshold: cfg.stuck_threshold,
            distinct_payload_threshold: cfg.distinct_payload_threshold,
        }
    }
}

/// Per-agent state persisted between watchdog ticks so subsequent
/// judgments can be DELTA-only — the next tick sends the diagnostic LLM
/// just the new trace events since the last judgment plus this rolling
/// summary, instead of re-sending the entire trace tail every minute. The
/// structural fix for the "re-reads the same overlapping payload every
/// tick" cost shape that drove pre-#delta spend.
///
/// Persisted as JSON at `agentry:watchdog:agent:<agent_id>` with a 24-hour
/// TTL. Cold-start (no state) sends the most recent `DEFAULT_COLD_CAP`
/// events; delta-tick sends only events after `last_event_id`. The TTL
/// safety-net catches abandoned agent ids: a follow-up cold-start judges
/// fresh rather than mis-attributing a new agent to a stale summary.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WatchdogAgentState {
    pub last_event_id: String,
    pub summary: String,
    pub first_seen_at: String,
}

/// Parsed diagnostic LLM judgment. `summary` is the rolling state produced
/// per tick so the next tick can send only delta events instead of the
/// full trace tail — the structural cost saver.
#[derive(Clone, Debug)]
pub struct JudgeOutput {
    pub ok: bool,
    pub stuck: bool,
    pub reason: String,
    pub summary: String,
}

/// Run the watchdog forever. Never returns under normal operation;
/// transient errors are logged and retried on the next tick.
pub async fn run(state: Arc<State>, mut conn: ConnectionManager, cfg: Watchdog) -> ! {
    tracing::info!(
        tick_secs = cfg.tick_interval.as_secs(),
        selectors = cfg.selectors.len(),
        model = %cfg.judge_model,
        "watchdog: starting"
    );
    let http = match reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            tracing::error!(error = %e, "watchdog: reqwest client init failed; staying dormant");
            futures::future::pending::<()>().await;
            unreachable!()
        }
    };
    let mut ticker = tokio::time::interval(cfg.tick_interval);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut stuck_counts: HashMap<String, u32> = HashMap::new();
    loop {
        ticker.tick().await;
        if let Err(e) = tick(&state, &mut conn, &cfg, &http, &mut stuck_counts).await {
            tracing::warn!(error = %e, "watchdog: tick failed (continuing)");
        }
    }
}

async fn tick(
    state: &Arc<State>,
    conn: &mut ConnectionManager,
    cfg: &Watchdog,
    http: &reqwest::Client,
    stuck_counts: &mut HashMap<String, u32>,
) -> anyhow::Result<()> {
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for selector in &cfg.selectors {
        let rows = match state.query(&selector.sql).await {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!(selector = %selector.name, error = %e, "watchdog: selector query failed");
                continue;
            }
        };
        for row in rows {
            if let Some(aid) = row.get("agent_id").and_then(JsonValue::as_str) {
                seen.insert(aid.to_string());
            }
            if let Err(e) = judge_row(conn, cfg, http, &selector.name, &row, stuck_counts).await {
                let aid = row
                    .get("agent_id")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("?");
                tracing::warn!(agent = %aid, error = %e, "watchdog: per-agent judge failed");
            }
        }
    }
    // Prune count map: any entry whose agent did not appear in this
    // tick's selector results is a stale entry (agent terminated
    // naturally, or was killed by us in a prior tick). Drop it so the
    // map stays bounded by the number of currently-running agents.
    stuck_counts.retain(|aid, _| seen.contains(aid));
    Ok(())
}

async fn judge_row(
    conn: &mut ConnectionManager,
    cfg: &Watchdog,
    http: &reqwest::Client,
    selector_name: &str,
    row: &std::collections::HashMap<String, JsonValue>,
    stuck_counts: &mut HashMap<String, u32>,
) -> anyhow::Result<()> {
    let agent_id = row
        .get("agent_id")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| anyhow::anyhow!("row missing agent_id"))?;
    let brief_id = row
        .get("brief_id")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| anyhow::anyhow!("row missing brief_id"))?;

    // Look up prior tick's state for delta-mode judgment. Absence ⇒ first
    // judgment for this agent_id ⇒ cold-start path; the cap used is also
    // smaller (`DEFAULT_COLD_CAP`) than the pre-delta `DEFAULT_EVIDENCE_CAP`
    // since older context is captured once into the rolling summary and
    // never re-sent.
    let prior_state = read_agent_state(conn, agent_id).await?;
    let after_id = prior_state.as_ref().map(|s| s.last_event_id.as_str());
    let prior_summary = prior_state.as_ref().map(|s| s.summary.as_str());
    let cap = evidence_cap_for(after_id);
    let raw_evidence = scan_evidence(conn, brief_id, agent_id, after_id, cap).await?;
    let evidence_event_ids: Vec<String> = raw_evidence.iter().map(|(id, _)| id.clone()).collect();

    // Silent path: state exists but the trace has produced no new events
    // since the prior cursor. Skip the (paid) diagnostic-LLM call entirely.
    // Status event still fires so the projector watermark advances and
    // dashboards stay live.
    //
    // EXCEPTION — refusal-aware silence (monitoring.md ## Watchdog): when
    // the last substantive event at the cursor is a `tool_refused`, post-
    // refusal silence is not a healthy long-poll — it is a child told to
    // die that has not died. Judge stuck immediately without the diagnostic
    // LLM and increment the consecutive-stuck counter so the kill path
    // escalates on the normal threshold instead of waiting out the brief's
    // wall-clock budget (the B3b2 v2 18-minute zombie,
    // docs/rca/brf_work_475_b3b2_mission_frame_dispatch.md v2 section).
    if raw_evidence.is_empty() {
        if let Some(ref ps) = prior_state {
            return judge_silent_path(
                conn,
                cfg,
                stuck_counts,
                agent_id,
                brief_id,
                selector_name,
                ps,
            )
            .await;
        }
    }

    // Poll-loop liveness: classify the raw evidence window before the
    // (paid) diagnostic-LLM call. A wait-on-external-state role (the
    // ci-watcher) emitting `polling CI` events with an advancing
    // `iteration` counter IS progressing — pending external state is its
    // duty cycle, not a hang. Classify here (on raw bodies) rather than
    // post-projection because the iteration field is structured JSON that
    // the projector compresses away.
    // See monitoring.md ## Watchdog, poll-loop liveness paragraph;
    // RCA brf_work_1863_frame_anchor_existence.
    let poll_verdict = {
        let raw_bodies: Vec<&str> = raw_evidence.iter().map(|(_, b)| b.as_str()).collect();
        poll_loop_verdict(&raw_bodies)
        // raw_bodies dropped here; raw_evidence is free to move
    };

    // Project each raw trace event to a signal-only line BEFORE the LLM
    // call. The raw event stays in `agentry:brief:<id>:trace` for audit
    // — only the Grok-facing prompt is projected. Drops ~90% structural
    // noise (Claude-Code-SDK envelope, file-content snapshots in tool
    // args) while preserving the actionable signal (kind, tool, path).
    // The kill-escalation `distinct_payload_count` is computed on
    // PROJECTED evidence so a "stuck-repeating-same-action" agent
    // continues to escalate correctly (two raw events that repeat the
    // same action project to the same signal line — distinct count
    // stays low — same kill semantics as pre-projection).
    let evidence: Vec<(String, String)> = raw_evidence
        .into_iter()
        .map(|(id, body)| (id, project_event_to_signal(&body)))
        .collect();

    let judge = if let Some(pv) = poll_verdict {
        pv
    } else {
        call_judge(
            http,
            cfg,
            conn,
            agent_id,
            brief_id,
            prior_summary,
            &evidence,
        )
        .await?
    };

    // Persist the updated cursor + rolling summary so the next tick's
    // judgment is a delta. We advance the cursor only when at least one
    // event was sent, otherwise the tick was a cold start with empty
    // evidence and there is no event id to anchor on.
    persist_progress_state(conn, agent_id, prior_state, &evidence, &judge.summary).await;

    // Update consecutive-stuck counter for this agent and escalate to a
    // container kill if both the consecutive-stuck count and the distinct
    // payload count have crossed their thresholds.
    let new_count = update_stuck_count(stuck_counts, agent_id, judge.stuck);
    let distinct = distinct_payload_count(&evidence);
    let escalate_ctx = EscalateCtx {
        agent_id,
        brief_id,
        judge: &judge,
        new_count,
        distinct,
    };
    maybe_escalate_kill(conn, cfg, stuck_counts, &escalate_ctx).await?;

    let status = Event::new(EventKind::Status {
        agent_id: agent_id.to_string(),
        ok: judge.ok,
        stuck: judge.stuck,
        reason: judge.reason,
        selector_name: selector_name.to_string(),
        evidence_event_ids,
    });
    emit_status(conn, brief_id, agent_id, &status).await?;
    Ok(())
}

/// Pick the per-tick evidence cap. Delta mode uses a tighter bound than
/// cold-start because older context already lives in the rolling summary.
fn evidence_cap_for(after_id: Option<&str>) -> usize {
    if after_id.is_some() {
        DEFAULT_DELTA_CAP
    } else {
        DEFAULT_COLD_CAP
    }
}

/// Build the Status event for the silent-skip path (state exists, no new
/// trace events since the prior cursor). Kept symmetric with the
/// post-judge Status event so the projector observes a uniform shape.
fn build_silent_status(
    agent_id: &str,
    selector_name: &str,
    evidence_event_ids: Vec<String>,
) -> Event {
    Event::new(EventKind::Status {
        agent_id: agent_id.to_string(),
        ok: true,
        stuck: false,
        reason: "no new trace events since last judgment".to_string(),
        selector_name: selector_name.to_string(),
        evidence_event_ids,
    })
}

/// Build the Status event for the refusal-aware stuck path: state exists,
/// no new trace events since the prior cursor, but the last event at the
/// cursor was a `tool_refused`. Post-refusal silence is not a healthy
/// long-poll; the child was told to die and has not died.
fn build_refusal_stuck_status(
    agent_id: &str,
    selector_name: &str,
    evidence_event_ids: Vec<String>,
    reason: &str,
) -> Event {
    Event::new(EventKind::Status {
        agent_id: agent_id.to_string(),
        ok: false,
        stuck: true,
        reason: reason.to_string(),
        selector_name: selector_name.to_string(),
        evidence_event_ids,
    })
}

/// Handle the silent path when prior state exists but no new trace events have
/// arrived since the last cursor. Checks whether the last event at the cursor
/// was a `tool_refused` and emits either a stuck verdict (refusal case) or a
/// healthy silent Status (ordinary long-poll case). Never calls the diagnostic
/// LLM — that is the whole point of the silent path.
///
/// `evidence_event_ids` is omitted: the caller only reaches this path when
/// `raw_evidence.is_empty()`, so the ids list is always empty. The Status
/// events are built with `Vec::new()` directly to keep the argument count
/// within the 7-argument clippy limit.
async fn judge_silent_path(
    conn: &mut ConnectionManager,
    cfg: &Watchdog,
    stuck_counts: &mut HashMap<String, u32>,
    agent_id: &str,
    brief_id: &str,
    selector_name: &str,
    prior_state: &WatchdogAgentState,
) -> anyhow::Result<()> {
    let last_id = &prior_state.last_event_id;
    let refusal_tool = {
        let last_body = fetch_event_at_id(conn, brief_id, agent_id, last_id).await?;
        last_body
            .filter(|b| is_tool_refused_event_body(b))
            .map(|b| extract_tool_refused_tool(&b))
    };
    if let Some(ref tool) = refusal_tool {
        let reason =
            format!("tool_refused({tool}): post-refusal silence is not a healthy long-poll");
        let refusal_judge = JudgeOutput {
            ok: false,
            stuck: true,
            reason: reason.clone(),
            summary: prior_state.summary.clone(),
        };
        let new_count = update_stuck_count(stuck_counts, agent_id, true);
        // Pass distinct_payload_threshold to satisfy the poll-loop guard:
        // a refusal-stuck agent is definitionally not a poll-loop.
        let escalate_ctx = EscalateCtx {
            agent_id,
            brief_id,
            judge: &refusal_judge,
            new_count,
            distinct: cfg.distinct_payload_threshold,
        };
        maybe_escalate_kill(conn, cfg, stuck_counts, &escalate_ctx).await?;
        let status = build_refusal_stuck_status(agent_id, selector_name, Vec::new(), &reason);
        emit_status(conn, brief_id, agent_id, &status).await?;
        return Ok(());
    }
    // No trailing refusal — ordinary long-poll silence. The wall-clock reaper
    // catches truly-hung agents at the daemon's default_budget_secs.
    let status = build_silent_status(agent_id, selector_name, Vec::new());
    emit_status(conn, brief_id, agent_id, &status).await?;
    Ok(())
}

/// Persist the updated cursor + rolling summary so the next tick's
/// judgment is a delta. No-op when the tick was a cold start with empty
/// evidence (no event id to anchor on). Errors are logged at warn, never
/// propagated — the next tick will cold-start, which is correct fallback.
async fn persist_progress_state(
    conn: &mut ConnectionManager,
    agent_id: &str,
    prior_state: Option<WatchdogAgentState>,
    evidence: &[(String, String)],
    judge_summary: &str,
) {
    let Some((last_id, _)) = evidence.last() else {
        return;
    };
    let first_seen_at = prior_state.map(|s| s.first_seen_at).unwrap_or_else(now_iso);
    let new_state = WatchdogAgentState {
        last_event_id: last_id.clone(),
        summary: judge_summary.to_string(),
        first_seen_at,
    };
    if let Err(e) = write_agent_state(conn, agent_id, &new_state).await {
        tracing::warn!(agent = %agent_id, error = %e, "watchdog: persist agent state failed (next tick will cold-start)");
    }
}

/// Inputs for the kill-escalation decision: the agent being judged, the
/// verdict that triggered the check, and the computed thresholds.
struct EscalateCtx<'a> {
    agent_id: &'a str,
    brief_id: &'a str,
    judge: &'a JudgeOutput,
    new_count: u32,
    distinct: usize,
}

/// Apply the kill-escalation policy. Three outcomes:
/// - `stuck && count >= threshold && distinct >= threshold` → kill the
///   container, emit a kill-annotation audit event, drop the per-agent
///   state (so a re-spawn cold-starts).
/// - `stuck && count >= threshold && distinct <  threshold` → log a
///   poll-loop signature debug line; no kill (defends ci-watcher-style
///   long-poll agents whose tail is the same payload repeating).
/// - otherwise → no-op.
///
/// The Status event with the triggering verdict is still emitted by the
/// caller AFTER this returns, so consumers see the final stuck judgment
/// that fired the kill.
async fn maybe_escalate_kill(
    conn: &mut ConnectionManager,
    cfg: &Watchdog,
    stuck_counts: &mut HashMap<String, u32>,
    ctx: &EscalateCtx<'_>,
) -> anyhow::Result<()> {
    if !ctx.judge.stuck || ctx.new_count < cfg.stuck_threshold {
        return Ok(());
    }
    if ctx.distinct < cfg.distinct_payload_threshold {
        tracing::debug!(
            agent = %ctx.agent_id,
            consecutive_stuck = ctx.new_count,
            distinct_payload_count = ctx.distinct,
            distinct_payload_threshold = cfg.distinct_payload_threshold,
            "watchdog: stuck threshold reached but tail is uniform (poll-loop signature) — not escalating"
        );
        return Ok(());
    }
    // Threshold reached — kill the container and emit an audit event.
    // After emit, the spawner's stdout reader sees EOF (kill) and
    // `compute_verdict` returns Failed via its exit-without-Done
    // fall-through; daemon's team-failure path then preserves the
    // workspace for audit.
    emit_kill_annotation(
        conn,
        ctx.brief_id,
        ctx.agent_id,
        ctx.new_count,
        &ctx.judge.reason,
    )
    .await?;
    if let Err(e) = kill_container(ctx.agent_id).await {
        tracing::warn!(agent = %ctx.agent_id, error = %e, "watchdog: kill_container failed");
    }
    // Drop the entry so a (theoretical) re-spawn of the same agent id
    // starts fresh, and clear the watchdog state so the next tick doesn't
    // try to delta against a dead cursor.
    stuck_counts.remove(ctx.agent_id);
    let _ = delete_agent_state(conn, ctx.agent_id).await;
    Ok(())
}

/// Read entries from the brief's trace stream that match `agent_id` and
/// are not themselves prior Status events. Returns `(entry_id, body)`
/// pairs in oldest-to-newest order so the prompt context flows
/// chronologically.
///
/// Filtering Status events is load-bearing: without it, every tick
/// would feed the previous tick's diagnosis back to Grok, producing a
/// self-reinforcing judgment loop and inflating prompt tokens.
///
/// Two modes:
/// - `after_id = Some(id)`: **delta** — return only events strictly
///   newer than `id` (exclusive lower bound via Redis XRANGE `(id`
///   semantics), bounded by `cap`.
/// - `after_id = None`: **cold start** — return the most recent `cap`
///   events (XREVRANGE then reverse).
async fn scan_evidence(
    conn: &mut ConnectionManager,
    brief_id: &str,
    agent_id: &str,
    after_id: Option<&str>,
    cap: usize,
) -> anyhow::Result<Vec<(String, String)>> {
    let stream_key = BriefId(brief_id.to_string()).key_trace();
    let entries = if let Some(id) = after_id {
        orchestrator_infra::redis_io::xrange_count(conn, &stream_key, &format!("({id}"), "+", cap)
            .await?
    } else {
        let mut r =
            orchestrator_infra::redis_io::xrevrange_count(conn, &stream_key, "+", "-", cap).await?;
        r.reverse();
        r
    };

    let mut out: Vec<(String, String)> = Vec::with_capacity(entries.len());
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
        if is_status_event_body(&body) {
            continue;
        }
        out.push((entry.id, body));
    }
    Ok(out)
}

/// True if the event body is a Status variant. Used by scan_evidence to
/// avoid re-feeding the watchdog's own prior emissions back into Grok.
/// Cheap substring probe rather than a full deserialise — Status events
/// always include `"type":"status"` per the EventKind serde tag.
fn is_status_event_body(body: &str) -> bool {
    body.contains("\"type\":\"status\"") || body.contains("\"type\": \"status\"")
}

/// True if the event body is a `ToolRefused` variant. Cheap substring probe
/// — ToolRefused events always include `"type":"tool_refused"` per the
/// EventKind serde tag (`#[serde(tag = "type", rename_all = "snake_case")]`).
fn is_tool_refused_event_body(body: &str) -> bool {
    body.contains("\"type\":\"tool_refused\"") || body.contains("\"type\": \"tool_refused\"")
}

/// Extract the `tool` field from a `tool_refused` event body. Returns
/// `"unknown"` on any parse failure so the reason string is always
/// well-formed.
fn extract_tool_refused_tool(body: &str) -> String {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| {
            v.get("tool")
                .and_then(serde_json::Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| "unknown".to_string())
}

/// Fetch the event body for a single specific stream entry by its Redis
/// stream ID. Returns `Some(body)` when the entry exists, belongs to
/// `agent_id`, and carries a non-empty `event` field; `None` otherwise.
///
/// Used by the refusal-aware silent path to confirm whether the cursor
/// event is a `tool_refused` before emitting a stuck verdict.
async fn fetch_event_at_id(
    conn: &mut ConnectionManager,
    brief_id: &str,
    agent_id: &str,
    event_id: &str,
) -> anyhow::Result<Option<String>> {
    let stream_key = BriefId(brief_id.to_string()).key_trace();
    let entries =
        orchestrator_infra::redis_io::xrange_count(conn, &stream_key, event_id, event_id, 1)
            .await?;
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
        if body.is_empty() {
            continue;
        }
        return Ok(Some(body.to_string()));
    }
    Ok(None)
}

/// Max characters per signal line shipped to Grok. Bounded so a single
/// runaway event (e.g. a giant assistant message) cannot dominate the
/// per-tick prompt and re-introduce the structural-noise problem at the
/// per-event level.
const SIGNAL_LINE_MAX_CHARS: usize = 200;

/// Project a raw trace-event body (JSON-serialized [`Event`]) into a single
/// short signal line for inclusion in the watchdog's Grok prompt. Drops
/// ~90% structural noise (Claude-Code-SDK envelope: `tool_use_id`,
/// `session_id`, `uuid`, `parent_tool_use_id`, timestamps; full
/// file-content snapshots in tool args; SDK metadata) while preserving
/// the actionable signal (kind, tool name, target path, short summary).
///
/// The raw event stays in `agentry:brief:<id>:trace` for audit. Only the
/// LLM-facing prompt is projected. See `specs/concepts/monitoring.md ##
/// Watchdog` for the doctrine.
///
/// Robust to malformed input: returns a truncated form of the raw body
/// if it can't be projected so the watchdog never silently loses an
/// event. Output is always single-line and length-bounded by
/// [`SIGNAL_LINE_MAX_CHARS`].
///
/// `#[doc(hidden)] pub` for peer-test access only; not part of the
/// daemon's public API. Inline `#[cfg(test)]` under `src/` is banned
/// by `arch-ban-inline-cfg-test-in-src`, hence the test-hatch shape.
#[doc(hidden)]
#[must_use]
pub fn project_event_to_signal(raw_event_body: &str) -> String {
    project_event_to_signal_impl(raw_event_body, SIGNAL_LINE_MAX_CHARS)
}

fn project_event_to_signal_impl(raw_event_body: &str, max: usize) -> String {
    let outer: JsonValue = match serde_json::from_str(raw_event_body) {
        Ok(v) => v,
        Err(_) => return truncate_signal(raw_event_body, max),
    };

    // Coder-agent events embed the Claude-Code-SDK output under
    // `payload.claude`. Real shape is an inline object (verified against
    // live `agentry:brief:*:trace` events); some older / synthetic shapes
    // use a stringified `payload.claude_raw` instead. Handle both.
    if let Some(claude_obj) = outer.get("payload").and_then(|p| p.get("claude")) {
        return project_sdk_envelope_value(claude_obj, max);
    }
    if let Some(raw) = outer
        .get("payload")
        .and_then(|p| p.get("claude_raw"))
        .and_then(JsonValue::as_str)
    {
        return project_sdk_envelope(raw, max);
    }

    // Daemon-side events (e.g. `watchdog_kill` annotation) carry their
    // signal in `payload.agent_event`. Compact representation: kind + a
    // short payload summary.
    if let Some(agent_event) = outer
        .get("payload")
        .and_then(|p| p.get("agent_event"))
        .and_then(JsonValue::as_str)
    {
        let extra = outer
            .get("payload")
            .and_then(|p| {
                p.as_object()
                    .map(|m| {
                        m.iter()
                            .filter(|(k, _)| k.as_str() != "agent_event")
                            .map(|(k, v)| format!("{k}={v}"))
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .map(|s| {
                        if s.is_empty() {
                            String::new()
                        } else {
                            format!(" {s}")
                        }
                    })
            })
            .unwrap_or_default();
        return truncate_signal(&format!("[event {agent_event}]{extra}"), max);
    }

    // Fallback: outer EventKind type + compact payload.
    let outer_type = outer.get("type").and_then(JsonValue::as_str).unwrap_or("?");
    let payload = outer
        .get("payload")
        .map(JsonValue::to_string)
        .unwrap_or_default();
    truncate_signal(&format!("[{outer_type}] {payload}"), max)
}

fn project_sdk_envelope(raw_inner: &str, max: usize) -> String {
    let inner: JsonValue = match serde_json::from_str(raw_inner) {
        Ok(v) => v,
        Err(_) => return truncate_signal(raw_inner, max),
    };
    project_sdk_envelope_value(&inner, max)
}

fn project_sdk_envelope_value(inner: &JsonValue, max: usize) -> String {
    // Scan message.content[] for the first signal-bearing block. This
    // covers the three SDK shapes the watchdog typically sees:
    //  - assistant.message.content[].type=text  → assistant prose
    //  - assistant.message.content[].type=tool_use → tool invocation
    //  - user.message.content[].type=tool_result  → tool outcome
    //  - assistant.message.content[].type=thinking → thinking block
    if let Some(arr) = inner
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(JsonValue::as_array)
    {
        for item in arr {
            if let Some(line) = project_content_item(item, inner, max) {
                return line;
            }
        }
    }

    // Terminal `result`-type SDK frames (final session result).
    let sdk_type = inner.get("type").and_then(JsonValue::as_str).unwrap_or("?");
    if sdk_type == "result" {
        return project_result_frame(inner, max);
    }

    truncate_signal(&format!("[sdk:{sdk_type}]"), max)
}

/// Try to project a single `message.content[]` element into a signal
/// line. Returns `None` when the element is not signal-bearing so the
/// caller continues scanning the array. Centralises the per-type
/// dispatch so `project_sdk_envelope_value` stays flat.
fn project_content_item(item: &JsonValue, inner: &JsonValue, max: usize) -> Option<String> {
    match item.get("type").and_then(JsonValue::as_str)? {
        "text" => project_text_block(item, max),
        "thinking" => Some(project_thinking_block(item, max)),
        "tool_use" => Some(project_tool_use_block(item, max)),
        "tool_result" => Some(project_tool_result_block(item, inner, max)),
        _ => None,
    }
}

fn project_text_block(item: &JsonValue, max: usize) -> Option<String> {
    let text = item.get("text").and_then(JsonValue::as_str)?;
    Some(truncate_signal(&format!("[assistant] {text}"), max))
}

/// Extended-thinking block. The `thinking` field carries opaque reasoning;
/// ship a 120-char snippet only — the full signature/blob is structural noise.
fn project_thinking_block(item: &JsonValue, max: usize) -> String {
    let snippet = item
        .get("thinking")
        .and_then(JsonValue::as_str)
        .map(thinking_snippet)
        .unwrap_or_default();
    truncate_signal(&format!("[thinking] {snippet}"), max)
}

fn thinking_snippet(s: &str) -> String {
    s.chars()
        .take(120)
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect()
}

fn project_tool_use_block(item: &JsonValue, max: usize) -> String {
    let name = item.get("name").and_then(JsonValue::as_str).unwrap_or("?");
    let arg = summarize_tool_input(name, item.get("input"));
    let body = if arg.is_empty() {
        format!("[tool={name}]")
    } else {
        format!("[tool={name} {arg}]")
    };
    truncate_signal(&body, max)
}

fn project_tool_result_block(item: &JsonValue, inner: &JsonValue, max: usize) -> String {
    let tu_id = item
        .get("tool_use_id")
        .and_then(JsonValue::as_str)
        .map(short_id)
        .unwrap_or_else(|| "?".into());
    // Prefer a high-signal sibling on the inner envelope
    // (e.g. `tool_use_result.filePath` for Edit/Write).
    if let Some(fp) = inner
        .get("tool_use_result")
        .and_then(|t| t.get("filePath"))
        .and_then(JsonValue::as_str)
    {
        return truncate_signal(&format!("[tool_result {tu_id} path={fp}]"), max);
    }
    // Otherwise, a short summary of the result content.
    let body = item
        .get("content")
        .map(|c| match c {
            JsonValue::String(s) => s.clone(),
            other => other.to_string(),
        })
        .unwrap_or_default();
    truncate_signal(&format!("[tool_result {tu_id}] {body}"), max)
}

fn project_result_frame(inner: &JsonValue, max: usize) -> String {
    let result = inner
        .get("result")
        .or_else(|| inner.get("status"))
        .map(JsonValue::to_string)
        .unwrap_or_default();
    truncate_signal(&format!("[done] {result}"), max)
}

/// Summarize a tool-use `input` field to its highest-signal arg. The
/// shape varies per tool; here we extract just the field that names the
/// target (file_path for file tools, command for Bash, pattern for
/// search). Everything else is structural noise the watchdog doesn't
/// need.
fn summarize_tool_input(name: &str, input: Option<&JsonValue>) -> String {
    let Some(input) = input else {
        return String::new();
    };
    match name {
        "Edit" | "Read" | "Write" | "MultiEdit" | "NotebookEdit" => input
            .get("file_path")
            .and_then(JsonValue::as_str)
            .map(|p| format!("path={p}"))
            .unwrap_or_default(),
        "Bash" => input
            .get("command")
            .and_then(JsonValue::as_str)
            .map(|c| format!("cmd={c}"))
            .unwrap_or_default(),
        "Grep" | "Glob" => input
            .get("pattern")
            .and_then(JsonValue::as_str)
            .map(|p| format!("pattern={p}"))
            .unwrap_or_default(),
        _ => {
            // Generic: dump compact JSON for unknown tools; the
            // top-level signal-line cap still bounds runaway size.
            input.to_string()
        }
    }
}

/// Tail of a Claude tool_use_id (e.g. `toolu_01ABCDE…XYZ` → `…XYZWXYZ`).
/// The watchdog only needs to correlate a tool_result back to its
/// tool_use — eight chars are enough to disambiguate within a tick.
fn short_id(full: &str) -> String {
    let count = full.chars().count();
    if count <= 8 {
        full.to_string()
    } else {
        full.chars().skip(count - 8).collect()
    }
}

/// Single-line, length-capped projection of a signal string. Drops
/// newlines (the prompt formatter relies on one event = one line) and
/// truncates to `max` chars with a trailing ellipsis. Operates on
/// characters, not bytes, so multibyte text doesn't get split.
fn truncate_signal(s: &str, max: usize) -> String {
    let one_line: String = s
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect();
    if one_line.chars().count() <= max {
        one_line
    } else {
        let head: String = one_line.chars().take(max).collect();
        format!("{head}…")
    }
}

async fn call_judge(
    http: &reqwest::Client,
    cfg: &Watchdog,
    conn: &mut ConnectionManager,
    agent_id: &str,
    brief_id: &str,
    prior_summary: Option<&str>,
    evidence: &[(String, String)],
) -> anyhow::Result<JudgeOutput> {
    let system = "You are a watchdog diagnostician for an agent fleet. You maintain a \
rolling summary of each agent's mission and progress across ticks. Given a prior \
summary (if present) and a delta of new trace events since the last judgment (oldest \
first), update the summary and judge whether the agent is making progress or stuck. \
Reply with STRICT JSON \
{\"ok\": bool, \"stuck\": bool, \"reason\": \"short string\", \"summary\": \"rolling \
state, <= 500 tokens\"}. `ok` and `stuck` are mutually exclusive: ok=true means \
progressing, stuck=true means no observable forward motion. `reason` is one short \
sentence. `summary` captures what the agent is trying to do, what it's done so far, \
and any open issues — written so a fresh reader could pick up the agent's state from \
the summary alone. Reply with ONLY the JSON, no prose.";
    let user_body = build_user_prompt(agent_id, prior_summary, evidence);

    let req = json!({
        "model": cfg.judge_model,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user_body},
        ],
        "max_tokens": SUMMARY_MAX_TOKENS,
    });
    let req_body_str = serde_json::to_string(&req).unwrap_or_default();
    let est_input_tokens = (system.len() + user_body.len()) / 4;
    let tick_kind = if prior_summary.map(|s| !s.is_empty()).unwrap_or(false) {
        "delta"
    } else {
        "cold"
    };

    // Single transport block — we capture request/response/error and emit
    // exactly one audit entry per call, regardless of HTTP outcome. The
    // audit stream is the calibration surface for tick interval, summary
    // token budget, and evidence cap — the user-visible answer to "are
    // we actually sending less data per tick after the delta change?".
    let send_result = http
        .post(&cfg.judge_api_url)
        .bearer_auth(&cfg.judge_api_key)
        .json(&req)
        .send()
        .await;

    let (response_body, parse_result): (String, anyhow::Result<JudgeOutput>) = match send_result {
        Ok(resp) => {
            let status = resp.status();
            let body_text = resp.text().await.unwrap_or_default();
            if status.is_success() {
                let parsed = parse_judge_response(&body_text);
                (body_text, parsed)
            } else {
                let err = anyhow::anyhow!("judge LLM HTTP {}: {}", status, body_text);
                (body_text, Err(err))
            }
        }
        Err(e) => (
            String::new(),
            Err(anyhow::anyhow!("judge LLM transport: {}", e)),
        ),
    };
    let est_output_tokens = response_body.len() / 4;
    let error_msg: Option<String> = parse_result.as_ref().err().map(|e| e.to_string());

    // Best-effort audit — never fail the tick on audit emission failure.
    let audit_ctx = AuditCallCtx {
        agent_id,
        brief_id,
        tick_kind,
        model: &cfg.judge_model,
    };
    let request_data = AuditRequestData {
        chars: req_body_str.len(),
        estimated_tokens: est_input_tokens,
        body: &req_body_str,
    };
    let response_data = AuditResponseData {
        chars: response_body.len(),
        estimated_tokens: est_output_tokens,
        body: &response_body,
    };
    if let Err(e) = emit_audit(
        conn,
        &audit_ctx,
        &request_data,
        &response_data,
        error_msg.as_deref(),
    )
    .await
    {
        tracing::warn!(agent = %agent_id, error = %e, "watchdog: audit emit failed (continuing)");
    }

    parse_result
}

/// Extract a `JudgeOutput` from a judge LLM chat-completions response body.
/// Separated from the transport so the audit emitter can capture the raw
/// response body even when parsing fails downstream.
fn parse_judge_response(body_text: &str) -> anyhow::Result<JudgeOutput> {
    let resp: JsonValue = serde_json::from_str(body_text)?;
    let content = resp
        .pointer("/choices/0/message/content")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| anyhow::anyhow!("judge LLM response missing /choices/0/message/content"))?;
    parse_judgment(content)
}

fn build_user_prompt(
    agent_id: &str,
    prior_summary: Option<&str>,
    evidence: &[(String, String)],
) -> String {
    let summary_to_show = prior_summary.filter(|s| !s.is_empty());
    let mut out = String::with_capacity(2048);
    out.push_str("Agent id: ");
    out.push_str(agent_id);
    out.push_str("\n\n");

    if let Some(summary) = summary_to_show {
        out.push_str("Prior rolling summary (from last judgment):\n");
        out.push_str(summary);
        out.push_str("\n\nNew trace events since last judgment (oldest first):\n");
    } else {
        out.push_str("Recent trace events (oldest first):\n");
    }

    if evidence.is_empty() {
        out.push_str("(no events visible to the watchdog yet)\n");
    } else {
        for (id, body) in evidence {
            out.push_str("- [");
            out.push_str(id);
            out.push_str("] ");
            out.push_str(body);
            out.push('\n');
        }
    }

    if summary_to_show.is_some() {
        out.push_str(
            "\nUpdate the summary with these new events, then judge: is this agent making \
progress or stuck?",
        );
    } else {
        out.push_str("\nIs this agent making progress or stuck?");
    }
    out
}

fn parse_judgment(content: &str) -> anyhow::Result<JudgeOutput> {
    let trimmed = content.trim();
    let json_str = if let Some(rest) = trimmed.strip_prefix("```json") {
        rest.trim_end_matches("```").trim()
    } else if let Some(rest) = trimmed.strip_prefix("```") {
        rest.trim_end_matches("```").trim()
    } else {
        trimmed
    };
    let v: JsonValue = serde_json::from_str(json_str)?;
    let ok = v
        .get("ok")
        .and_then(JsonValue::as_bool)
        .ok_or_else(|| anyhow::anyhow!("missing ok"))?;
    let stuck = v
        .get("stuck")
        .and_then(JsonValue::as_bool)
        .ok_or_else(|| anyhow::anyhow!("missing stuck"))?;
    let reason = v
        .get("reason")
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_string();
    let summary = v
        .get("summary")
        .and_then(JsonValue::as_str)
        .unwrap_or("")
        .to_string();
    Ok(JudgeOutput {
        ok,
        stuck,
        reason,
        summary,
    })
}

async fn emit_status(
    conn: &mut ConnectionManager,
    brief_id: &str,
    agent_id: &str,
    event: &Event,
) -> anyhow::Result<()> {
    let stream_key = BriefId(brief_id.to_string()).key_trace();
    let body = serde_json::to_string(event)?;
    let _: String = conn
        .xadd(
            stream_key.as_str(),
            "*",
            &[("agent", agent_id), ("event", body.as_str())],
        )
        .await?;
    Ok(())
}

/// Update the consecutive-stuck counter for `agent_id` based on the
/// current tick's `stuck` judgment. Returns the new count. ok=true
/// resets to 0 (and removes the entry); stuck=true increments.
fn update_stuck_count(counts: &mut HashMap<String, u32>, agent_id: &str, stuck: bool) -> u32 {
    if stuck {
        let entry = counts.entry(agent_id.to_string()).or_insert(0);
        *entry += 1;
        *entry
    } else {
        counts.remove(agent_id);
        0
    }
}

/// Count distinct event payload bodies in the evidence tail. Used
/// to distinguish a healthy poll-loop tail (same payload repeating,
/// distinct count low) from a genuinely stuck tail (variety of
/// events petering out, distinct count moderate-to-high). Trades
/// off allocation cost (one HashSet of borrowed &str) against
/// avoiding a false-positive kill — acceptable on a 60s tick.
fn distinct_payload_count(evidence: &[(String, String)]) -> usize {
    let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for (_, body) in evidence {
        seen.insert(body.as_str());
    }
    seen.len()
}

/// Classify a raw evidence window for poll-loop liveness without consulting
/// the diagnostic LLM. Returns a pre-computed [`JudgeOutput`] when the window
/// is identifiable as a poll-loop (advancing or stalled); returns `None` when
/// no poll events are present (normal LLM judgment applies).
///
/// Poll events are identified by the ci-watcher's `payload.msg == "polling CI"`
/// shape: `{"type":"event","payload":{"msg":"polling CI","iteration":N,"state":"..."}}`.
/// The `iteration` field is the loop counter — each poll cycle increments it.
///
/// **Advancing window** (last iteration > first): liveness — pending external
/// state IS the duty cycle of a wait-on-external-state role. Returns
/// `ok=true, stuck=false`.
///
/// **Single-event window** (exactly one poll event): one poll IS the agent
/// doing its job. Returns `ok=true, stuck=false`.
///
/// **Stalled window** (two or more poll events, all same iteration): the
/// poller's loop counter has not advanced. Returns `ok=false, stuck=true` so
/// genuine hangs still escalate through the normal kill path.
///
/// **No poll events**: returns `None` — normal LLM judgment applies unchanged.
///
/// Scans the whole evidence slice without early exit (design constraint:
/// partition-and-aggregate, no short-circuit that could miss a trailing
/// substantive event).
///
/// Uses the existing [`JudgeOutput`] pathway (no new pub type). `pub` solely
/// for the `crates/orchestrator-runtime/tests/` peer crate to pin both windows
/// deterministically without a live diagnostic LLM; `#[doc(hidden)]` marks this
/// as a test hatch, not part of the daemon's stable public API.
#[doc(hidden)]
#[must_use]
pub fn poll_loop_verdict(raw_events: &[&str]) -> Option<JudgeOutput> {
    // Aggregate over the whole slice — no early exit.
    let mut first_iter: Option<u64> = None;
    let mut last_iter: Option<u64> = None;
    let mut poll_count: usize = 0;

    for body in raw_events {
        let v: JsonValue = match serde_json::from_str(body) {
            Ok(v) => v,
            Err(_) => continue,
        };
        // ci_poll shape: {"type":"event","payload":{"msg":"polling CI","iteration":N,...}}
        let msg = v.pointer("/payload/msg").and_then(JsonValue::as_str);
        if msg != Some("polling CI") {
            continue;
        }
        let Some(iteration) = v.pointer("/payload/iteration").and_then(JsonValue::as_u64) else {
            continue;
        };
        if first_iter.is_none() {
            first_iter = Some(iteration);
        }
        last_iter = Some(iteration);
        poll_count += 1;
    }

    let (first, last) = match (first_iter, last_iter) {
        (Some(f), Some(l)) => (f, l),
        _ => return None, // No ci_poll events — normal LLM judgment
    };

    if last > first {
        // Advancing: iteration counter increased across the window — liveness.
        Some(JudgeOutput {
            ok: true,
            stuck: false,
            reason: format!(
                "poll-loop advancing: ci_poll iteration progressed from {first} to {last}"
            ),
            summary: format!(
                "Poll-loop agent: ci_poll iteration at {last}, external state pending."
            ),
        })
    } else if poll_count >= 2 {
        // Multiple events at the same iteration — stalled poller.
        Some(JudgeOutput {
            ok: false,
            stuck: true,
            reason: format!(
                "poll-loop stalled: ci_poll iteration has not advanced beyond {last}"
            ),
            summary: format!("Poll-loop agent: ci_poll iteration stuck at {last}."),
        })
    } else {
        // Single poll event — agent is actively polling (its duty cycle).
        // One observation cannot distinguish stalled from in-progress.
        Some(JudgeOutput {
            ok: true,
            stuck: false,
            reason: format!("poll-loop progressing: ci_poll at iteration {last}"),
            summary: format!(
                "Poll-loop agent: ci_poll iteration at {last}, external state pending."
            ),
        })
    }
}

/// XADD an audit-trail annotation to the agent's brief trace stream
/// recording that the watchdog killed the container after N
/// consecutive stuck verdicts. Mirrors the spawner's spawn-event
/// emission shape so the projector advances the watermark.
async fn emit_kill_annotation(
    conn: &mut ConnectionManager,
    brief_id: &str,
    agent_id: &str,
    consecutive_stuck: u32,
    reason: &str,
) -> anyhow::Result<()> {
    let stream_key = BriefId(brief_id.to_string()).key_trace();
    let event = Event::new(EventKind::Event {
        payload: serde_json::json!({
            "agent_event": "watchdog_kill",
            "consecutive_stuck": consecutive_stuck,
            "reason": reason,
        }),
    });
    let body = serde_json::to_string(&event)?;
    let _: String = conn
        .xadd(
            stream_key.as_str(),
            "*",
            &[("agent", agent_id), ("event", body.as_str())],
        )
        .await?;
    Ok(())
}

fn agent_state_key(agent_id: &str) -> String {
    format!("agentry:watchdog:agent:{agent_id}")
}

async fn read_agent_state(
    conn: &mut ConnectionManager,
    agent_id: &str,
) -> anyhow::Result<Option<WatchdogAgentState>> {
    let key = agent_state_key(agent_id);
    let raw: Option<String> = conn.get(&key).await?;
    match raw {
        Some(s) => Ok(Some(serde_json::from_str(&s)?)),
        None => Ok(None),
    }
}

async fn write_agent_state(
    conn: &mut ConnectionManager,
    agent_id: &str,
    state: &WatchdogAgentState,
) -> anyhow::Result<()> {
    let key = agent_state_key(agent_id);
    let body = serde_json::to_string(state)?;
    let _: () = conn.set_ex(&key, body, WATCHDOG_STATE_TTL_SECONDS).await?;
    Ok(())
}

async fn delete_agent_state(conn: &mut ConnectionManager, agent_id: &str) -> anyhow::Result<()> {
    let key = agent_state_key(agent_id);
    let _: i64 = conn.del(&key).await?;
    Ok(())
}

fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339()
}

/// Identity and tick metadata for one diagnostic LLM audit entry.
struct AuditCallCtx<'a> {
    agent_id: &'a str,
    brief_id: &'a str,
    tick_kind: &'a str,
    model: &'a str,
}

/// Volume metrics for the request half of a diagnostic LLM call.
struct AuditRequestData<'a> {
    chars: usize,
    estimated_tokens: usize,
    body: &'a str,
}

/// Volume metrics for the response half of a diagnostic LLM call.
struct AuditResponseData<'a> {
    chars: usize,
    estimated_tokens: usize,
    body: &'a str,
}

/// Emit exactly one audit-stream entry per diagnostic LLM call (success or
/// failure) with the full request body, response body or error message, and
/// crude token-volume estimates (chars / 4). The audit stream is the
/// calibration surface: tail it (`XRANGE agentry:watchdog:audit - +`) to
/// see exactly what each tick is shipping to the diagnostic LLM (Mistral)
/// and compare cold-start vs delta payload sizes. Capped by
/// `MAXLEN ~ WATCHDOG_AUDIT_MAXLEN` so a runaway daemon never fills Redis.
async fn emit_audit(
    conn: &mut ConnectionManager,
    ctx: &AuditCallCtx<'_>,
    request: &AuditRequestData<'_>,
    response: &AuditResponseData<'_>,
    error: Option<&str>,
) -> anyhow::Result<()> {
    let body = serde_json::to_string(&json!({
        "ts": now_iso(),
        "agent_id": ctx.agent_id,
        "brief_id": ctx.brief_id,
        "tick_kind": ctx.tick_kind,
        "model": ctx.model,
        "request_chars": request.chars,
        "estimated_input_tokens": request.estimated_tokens,
        "response_chars": response.chars,
        "estimated_output_tokens": response.estimated_tokens,
        "request_body": request.body,
        "response_body": response.body,
        "error": error,
    }))?;
    let _: String = orchestrator_infra::redis_io::xadd_capped(
        conn,
        WATCHDOG_AUDIT_STREAM,
        WATCHDOG_AUDIT_MAXLEN as i64,
        &[("audit", body.as_str())],
    )
    .await?;
    Ok(())
}

/// Subcommand + args for force-killing the container named `name`.
///
/// `podman kill` takes **no** `--ignore` flag — that belongs to `stop`/`rm`.
/// Passing it makes every invocation exit 125 `unknown flag: --ignore` and
/// kill nothing, so the watchdog force-kill path never worked (#1424). The
/// "already-exited" tolerance that `--ignore` was meant to provide is instead
/// applied after the fact by classifying stderr (`kill_stderr_is_already_gone`).
/// Returned as an owned argv so the `projector_watchdog` test cluster
/// (`tests/groups/projector_watchdog/watchdog.rs`) can assert the construction
/// carries no `--ignore` without spawning podman — the same pure-seam pattern
/// as `project_event_to_signal` (hence `#[doc(hidden)]`: a test hatch, not API).
#[doc(hidden)]
#[must_use]
pub fn kill_container_argv(name: &str) -> Vec<String> {
    vec!["kill".to_string(), name.to_string()]
}

/// Whether a non-zero `podman kill` stderr is the tolerable "container is
/// already gone / not running" case. Best-effort kill semantics: the
/// container may have exited on its own between the watchdog's last
/// observation and this kill, in which case there is nothing to reap and the
/// non-zero exit is not a failure. A genuine error (e.g. the podman socket is
/// down) returns `false` and is surfaced at warn. The match strings are the
/// literal podman 5.x messages for a missing container (`no such container` /
/// `no container with name or ID`) and a non-running one (`is not running` /
/// `container state improper`). pub for the `projector_watchdog` test cluster
/// to lock the tolerance set against AC #2 of #1424 (hence `#[doc(hidden)]`:
/// a test hatch, not API).
#[doc(hidden)]
#[must_use]
pub fn kill_stderr_is_already_gone(stderr: &str) -> bool {
    let s = stderr.to_ascii_lowercase();
    s.contains("no such container")
        || s.contains("no container with name or id")
        || s.contains("is not running")
        || s.contains("container state improper")
}

/// Whether the raw event body serialized in the trace stream is a
/// `tool_refused` event, indicating that the agent's last recorded action
/// was a scope-violation refusal. Used by the refusal-aware silent path in
/// `judge_row` to detect the B3b2-style zombie: silent after a refusal.
///
/// `#[doc(hidden)]` — test-hatch for `projector_watchdog` test cluster;
/// not part of the daemon's public API. Returns `Some(tool_name)` when
/// the body matches, `None` otherwise.
#[doc(hidden)]
#[must_use]
pub fn trailing_refusal_tool(body: &str) -> Option<String> {
    if is_tool_refused_event_body(body) {
        Some(extract_tool_refused_tool(body))
    } else {
        None
    }
}

/// Advance the consecutive-stuck counter for `agent_id` by one tick.
/// `stuck=true` increments (or inserts at 1); `stuck=false` resets and
/// removes the entry. Returns the new count after the update.
///
/// `#[doc(hidden)]` — test-hatch for `projector_watchdog` test cluster
/// to assert the counter increment wiring in the refusal-aware silent path.
#[doc(hidden)]
pub fn watchdog_stuck_count_after_update(
    counts: &mut HashMap<String, u32>,
    agent_id: &str,
    stuck: bool,
) -> u32 {
    update_stuck_count(counts, agent_id, stuck)
}

/// Best-effort `podman kill` against the container running this agent.
/// Container name is `agentry-<agent_id>` per the spawner's naming scheme.
/// A non-zero exit whose stderr matches the already-gone set
/// (`kill_stderr_is_already_gone`) is logged at debug and tolerated; any
/// other non-zero exit is logged at warn — neither is escalated to an error,
/// the reap is advisory.
async fn kill_container(agent_id: &str) -> anyhow::Result<()> {
    let name = container_name(agent_id);
    let out = tokio::process::Command::new("podman")
        .args(kill_container_argv(&name))
        .output()
        .await?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let exit = out.status.code().unwrap_or(-1);
        if kill_stderr_is_already_gone(&stderr) {
            tracing::debug!(
                "watchdog: podman kill tolerated already-gone container={name} exit={exit} stderr={stderr}"
            );
        } else {
            tracing::warn!(
                "watchdog: podman kill returned non-zero (continuing) container={name} exit={exit} stderr={stderr} stdout={stdout}"
            );
        }
    }
    Ok(())
}
