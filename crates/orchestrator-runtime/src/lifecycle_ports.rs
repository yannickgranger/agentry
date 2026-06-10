//! Brief lifecycle Redis adapters — port traits + production Redis impls.
//!
//! Implements `specs/concepts/brief_state_stream.md` (this PR). Consumes
//! the FSM types from `orchestrator_types::lifecycle` (L.1, PR #304).
//!
//! Adapters ship UNWIRED in this slice — L.3a (#300) wires them into the
//! daemon's per-brief loop. The pub surface is two ports
//! ([`EventSource`], [`StateProjector`]) plus two Redis production
//! adapters ([`RedisEventSource`], [`RedisStateProjector`]) and two
//! error enums ([`EventSourceError`], [`StateProjectorError`]).

use async_trait::async_trait;
use orchestrator_types::lifecycle::{BriefEvent, BriefStateRecord, CiState};
use orchestrator_types::{now, Event, EventKind, EventVerdict, ReviewFinding, RunData};
use serde_json::Value as JsonValue;
use std::collections::HashMap;
use thiserror::Error;

/// `DoneReason.cause` sentinel that the coder runner emits on the
/// terminal Shipped event when its acceptance check passed against an
/// empty diff (work was already on the base branch). The translator
/// folds this into a [`BriefEvent::CoderDoneNoOp`] so the FSM
/// short-circuits Authoring → Shipped instead of walking the full
/// Verifying / Reviewing / Shipping / Watching trail.
pub const NO_OP_SHORT_CIRCUIT_CAUSE: &str = "no_op_short_circuit";

/// Operator-visible reason text written to `agentry:verdicts` when the
/// FSM short-circuits to Shipped via [`NO_OP_SHORT_CIRCUIT_CAUSE`].
pub const NO_OP_VERDICT_REASON: &str = "no-op brief — coder produced no diff against base";

/// Errors surfaced by [`EventSource`] implementations. Production adapters
/// can hit [`Self::Backend`] on connection or read failures, and
/// [`Self::Parse`] when a trace stream entry does not deserialise into an
/// [`Event`] or carries the unexpected field shape.
#[derive(Debug, Error)]
pub enum EventSourceError {
    #[error("backend error: {detail}")]
    Backend { detail: String },
    #[error("trace event parse failed: {detail}")]
    Parse { detail: String },
}

/// Errors surfaced by [`StateProjector`] implementations. Production
/// adapters can hit [`Self::Backend`] on connection or write failures, and
/// [`Self::LuaFailed`] when the embedded Lua script body returns an error
/// reply (most commonly a Redis OOM abort, which is atomic per spec).
#[derive(Debug, Error)]
pub enum StateProjectorError {
    #[error("backend error: {detail}")]
    Backend { detail: String },
    #[error("lua script eval failed: {detail}")]
    LuaFailed { detail: String },
    #[error("terminal state guard rejected write: existing={existing_state_kind} attempted={attempted_state_kind}")]
    TerminalGuardRejected {
        existing_state_kind: String,
        attempted_state_kind: String,
    },
}

/// Port: yields [`BriefEvent`]s for a single brief. Production
/// implementations subscribe to the brief's trace stream
/// (`agentry:brief:{id}:trace`) and translate each agent-emitted
/// [`EventKind`] plus the agent's role name into the matching
/// [`BriefEvent`]. Tests pass an in-memory [`std::collections::VecDeque`]
/// of fixture events.
#[async_trait]
pub trait EventSource: Send + Sync {
    /// Returns the next [`BriefEvent`] for this brief, or `None` when no
    /// further events will arrive. Implementations are responsible for
    /// blocking the caller until an event is available.
    async fn next(&mut self) -> Result<Option<BriefEvent>, EventSourceError>;
}

/// Port: writes a [`BriefStateRecord`] to durable storage. The production
/// adapter executes a single Lua script that XADDs to the per-brief
/// state log, SETs the latest-state key, and SETs the projector cursor
/// atomically — Redis Lua aborts cleanly on OOM, so the three keys
/// either all advance or none do.
#[async_trait]
pub trait StateProjector: Send + Sync {
    /// Persist `record` and advance the projector cursor to
    /// `last_trace_id` (the trace-stream entry that produced `record`).
    async fn write(
        &mut self,
        record: &BriefStateRecord,
        last_trace_id: &str,
    ) -> Result<(), StateProjectorError>;
}

/// The read-side port for a brief's trace stream
/// (`agentry:brief:{id}:trace`). Symmetric to [`TraceWriter`] —
/// downstream consumers that reconstruct per-brief inboxes from the
/// authoritative trace stream go through this port instead of calling
/// [`orchestrator_infra::redis_io::read_trace_range`] directly.
///
/// Returns already-decoded `(agent_id, Event)` pairs so the
/// `redis::streams::StreamRangeReply` shape never crosses the port
/// boundary — same discipline as `read_trace_range` itself.
#[async_trait]
pub trait TraceReader: Send + Sync {
    /// Read up to `count` entries from the brief's trace stream.
    /// Returns already-decoded `(agent_id, Event)` pairs.
    ///
    /// # Errors
    ///
    /// Returns [`EventSourceError::Backend`] when the underlying
    /// XRANGE fails. Malformed entries are silently skipped (poison
    /// pill discipline — same as the underlying `read_trace_range`).
    async fn read_range(
        &mut self,
        brief: &orchestrator_types::BriefId,
        count: usize,
    ) -> Result<Vec<(String, orchestrator_types::Event)>, EventSourceError>;
}

/// The write-side port for a brief's trace stream
/// (`agentry:brief:{id}:trace`). Every event the daemon, the spawner,
/// and the lifecycle driver write to a brief's trace flows through this
/// port — no caller invokes
/// [`orchestrator_infra::redis_io::append_trace`] directly anymore.
///
/// **Compound side-effect (load-bearing).** A call to `append` fires
/// TWO writes together: (1) the trace-stream XADD via `append_trace`,
/// and (2) the delivery-projection write via [`crate::delivery::record`].
/// The trace write is the *authoritative* event log and is load-bearing
/// for the FSM — its failure short-circuits via `?`. The delivery
/// write is a *projection* (it only mutates state for a handful of
/// payload shapes like "merged" / "PR opened" / "polling CI"; every
/// other event is a no-op) and is *best-effort*: its error is logged
/// and swallowed so a transient projection failure can never crash a
/// brief in flight. The two writes are intentionally fused at this
/// port so the spawner's existing trace-append callers cannot drift
/// to writing the trace without the delivery projection — the
/// invariant moves from prose to a structural single-call boundary.
///
/// Implementations are owned per call OR held by long-running consumers
/// via `#[derive(Clone)]` (Redis `ConnectionManager` is itself
/// `Clone`-multiplexed via `Arc`, so clone is cheap). The
/// `Arc<Mutex<TraceWriter>>` shape is **explicitly forbidden** —
/// brief-acceptance verifies zero such usage workspace-wide.
#[async_trait]
pub trait TraceWriter: Send + Sync {
    /// Fire the compound trace + delivery write. See trait-level
    /// doc-comment for the load-bearing-vs-best-effort split.
    ///
    /// # Errors
    ///
    /// Returns [`EventSourceError::Backend`] when the load-bearing
    /// trace XADD fails. The best-effort delivery projection error is
    /// swallowed inside the implementation and never reaches the
    /// caller.
    async fn append(
        &mut self,
        brief: &orchestrator_types::BriefId,
        agent_id: &str,
        event: &orchestrator_types::Event,
    ) -> Result<(), EventSourceError>;
}

/// Memo of the last `shipper-agentry` `Message` payload seen on a
/// single brief's trace stream. The shipper emits `{ pr_number, pr_url,
/// head_sha }` to the ci-watcher before its own `Done`; the translator
/// stashes the PR identifiers here so the subsequent shipper `RoleDone`
/// can carry `RunData::PrTracking` and the ci-watcher `CiResult` can
/// carry the real `head_sha`. Exactly one shipper run per brief — on a
/// rework cycle the latest Message wins, which is the correct semantics.
#[derive(Clone, Debug)]
pub struct ShipperMsg {
    pub pr_number: u32,
    pub head_sha: String,
}

/// Translate one trace-stream `(agent_id, Event)` pair into the matching
/// `BriefEvent`, threading the per-source agent-id → role-kind memo and
/// the last-shipper-Message memo.
/// Free function so unit tests can drive it without standing up a
/// `ConnectionManager`. Public so the peer `tests/lifecycle.rs`
/// integration suite can drive it directly with synthesised
/// `Event`s — the workspace's `arch-ban-inline-cfg-test-in-src.cypher`
/// rule forbids inline `#[cfg(test)]` blocks here.
///
/// `entry_node` is the topology's unique root role name (derived once from
/// `WalkConfig` by `lifecycle_driver::derive_entry_node`). The spawn
/// translator uses it to key the entry-side lifecycle event on node
/// identity rather than a role-kind catalog call (S2).
/// `findings_by_agent` accumulates `EventKind::Finding` payloads per
/// agent between its spawn and its `Done`, so the `Done` translation can
/// attach them to the `RoleDone` (realizing the `brief_lifecycle.md`
/// mapping-table row `reviewer-* → RoleDone { findings: [...] }`).
/// Before this accumulation the translator hardcoded `findings: vec![]`,
/// which left the FSM's `prior_round_findings` permanently empty and made
/// INV-ConvergingRoundNoBump (`brief_retry_budget.md`) unreachable in
/// production — every rework round compared against an empty prior and
/// consumed the topology budget. Mirrors the spawner's own
/// `accumulated_findings` (`spawner::compute_verdict`), which feeds the
/// loop-side `Verdict`; this map feeds the FSM side of the same wire.
pub fn translate_trace_entry(
    role_by_agent: &mut HashMap<String, String>,
    last_shipper_msg: &mut Option<ShipperMsg>,
    findings_by_agent: &mut HashMap<String, Vec<ReviewFinding>>,
    agent_id: String,
    event: Event,
    entry_node: &str,
) -> Result<Option<BriefEvent>, EventSourceError> {
    match event.kind {
        EventKind::Event { payload } => {
            translate_event_payload(role_by_agent, agent_id, payload, entry_node)
        }
        EventKind::Message { to: _, payload } => {
            capture_shipper_message(role_by_agent, last_shipper_msg, &agent_id, &payload);
            Ok(None)
        }
        EventKind::Finding { finding } => {
            findings_by_agent.entry(agent_id).or_default().push(finding);
            Ok(None)
        }
        EventKind::Done {
            verdict, reason, ..
        } => {
            // Drain (not read) so a respawned agent id starts a fresh
            // accumulation — findings never leak across rework rounds.
            let findings = findings_by_agent.remove(&agent_id).unwrap_or_default();
            translate_done(
                role_by_agent,
                last_shipper_msg,
                &agent_id,
                verdict,
                reason,
                findings,
            )
        }
        EventKind::RetryRequested { actor, reason } => {
            Ok(Some(BriefEvent::RetryRequested { actor, reason }))
        }
        _ => Ok(None),
    }
}

/// Handles `EventKind::Event` payloads: spawn → CoderStarted / RoleStarted
/// (entry-node identity keying, S2), and the daemon-side BriefEvent
/// passthrough used by the wall-clock reaper and handler-error
/// AbortRequested in `daemon::run`.
fn translate_event_payload(
    role_by_agent: &mut HashMap<String, String>,
    agent_id: String,
    payload: JsonValue,
    entry_node: &str,
) -> Result<Option<BriefEvent>, EventSourceError> {
    if payload.get("agent_event").and_then(JsonValue::as_str) == Some("spawned") {
        if let Some(role) = payload.get("role_name").and_then(JsonValue::as_str) {
            // Clone so `agent_id` remains available for the BriefEvent-shape
            // parse-failure warn below (#1251/#1298). translate_spawn already
            // clones the agent id internally for its HashMap insert, so this
            // preserves the existing internal pattern.
            if let Some(event) = translate_spawn(role_by_agent, agent_id.clone(), role, entry_node)
            {
                return Ok(Some(event));
            }
        }
    }
    // Daemon-side lifecycle pushes (the wall-clock reaper, the
    // handler-error AbortRequested in `daemon::run`) wrap a
    // serialised `BriefEvent` as the `Event` payload. Detect
    // the BriefEvent shape via its serde tag and yield it
    // straight through so the FSM driver can apply it. The
    // `kind` field is the discriminator; we only attempt the
    // deserialise when it's present and string-typed to keep
    // the cost off the hot agent-event path.
    if payload.get("kind").and_then(JsonValue::as_str).is_some() {
        let payload_str = payload.to_string();
        match serde_json::from_value::<BriefEvent>(payload) {
            Ok(brief_event) => return Ok(Some(brief_event)),
            Err(e) => {
                // #1251/#1298 — BriefEvent shape detected (`kind` tag present)
                // but body malformed. Previously a silent `if let Ok(_)` drop
                // returning Ok(None); the FSM never folded the event and
                // downstream nodes never spawned. Surface to the operator log
                // so the structural defect is diagnosable without trace-stream
                // archaeology. Char-boundary-safe 200-byte prefix.
                let prefix_end = payload_str
                    .char_indices()
                    .take_while(|(i, _)| *i < 200)
                    .last()
                    .map(|(i, c)| i + c.len_utf8())
                    .unwrap_or(0)
                    .min(payload_str.len());
                tracing::warn!(
                    agent = %agent_id,
                    error = %e,
                    payload_prefix = %&payload_str[..prefix_end],
                    "translator: BriefEvent shape detected but parse failed (#1251/#1298) — event dropped"
                );
            }
        }
    }
    Ok(None)
}

/// Records the agent→role mapping for every spawned topology role
/// (#758/#773 de-gating) and emits the spawn-side lifecycle event for the
/// entry node: `CoderStarted` for a coder-prefixed entry, `RoleStarted`
/// for any other entry-node role (S2: keyed on entry-node identity, not
/// `role_kind`). Downstream (non-entry) spawns insert the mapping and
/// yield `None` — their spawn is not a lifecycle transition.
fn translate_spawn(
    role_by_agent: &mut HashMap<String, String>,
    agent_id: String,
    role: &str,
    entry_node: &str,
) -> Option<BriefEvent> {
    // #758/#773: record EVERY spawned topology role's agent→role mapping
    // so its later `Done` translates to a RoleDone the FSM can fold.
    role_by_agent.insert(agent_id.clone(), role.to_string());
    // S2: entry-node detection keys on identity — the spawned role matches
    // the topology's entry node (derived once from WalkConfig and threaded
    // into the translator). Non-entry spawns just record the mapping.
    if role != entry_node {
        return None;
    }
    // Entry node: coder-prefixed → CoderStarted, otherwise → RoleStarted.
    // FSM stays role-kind-catalog-free: the role name itself carries the
    // distinction (RFC §6 S2 / CP3 resolved).
    if role.starts_with("coder-") {
        return Some(BriefEvent::CoderStarted {
            agent_id,
            role_name: role.to_string(),
            started_at: now(),
        });
    }
    Some(BriefEvent::RoleStarted {
        agent_id,
        role_name: role.to_string(),
        started_at: now(),
    })
}

/// The shipper emits `{ pr_number, pr_url, head_sha }` to the ci-watcher
/// just before its own `Done`. Stash the PR identifiers so the subsequent
/// shipper `RoleDone` carries `RunData::PrTracking` and the ci-watcher
/// `CiResult` carries the real head_sha. Messages from any other role are
/// not the translator's concern.
fn capture_shipper_message(
    role_by_agent: &HashMap<String, String>,
    last_shipper_msg: &mut Option<ShipperMsg>,
    agent_id: &str,
    payload: &JsonValue,
) {
    if role_by_agent.get(agent_id).map(String::as_str) != Some("shipper-agentry") {
        return;
    }
    let pr_number = payload.get("pr_number").and_then(JsonValue::as_u64);
    let head_sha = payload
        .get("head_sha")
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty());
    if let (Some(pr_number), Some(head_sha)) = (pr_number, head_sha) {
        *last_shipper_msg = Some(ShipperMsg {
            pr_number: pr_number as u32,
            head_sha: head_sha.to_string(),
        });
    }
}

/// Translate a recorded role's `Done` event into the matching
/// `BriefEvent`. S2: the `role_kind`-gated dispatch is replaced by
/// node-identity + `DoneReason.cause` (RFC §6 S2 / CP3 resolved):
///
///  - ci-watcher node name → `CiResult` (mirrors the `shipper-agentry`
///    literal in `translate_generic_role_done`)
///  - `self_review_disagreed` cause → `CoderDisagreed` (applied directly;
///    no role_kind gate — only the coder emits this cause in practice)
///  - no-op short-circuit cause + Shipped → `CoderDoneNoOp`
///  - everything else → `RoleDone` via `translate_generic_role_done`;
///    NO completed Done is dropped on a classification miss (#758 class).
fn translate_done(
    role_by_agent: &HashMap<String, String>,
    last_shipper_msg: &Option<ShipperMsg>,
    agent_id: &str,
    verdict: EventVerdict,
    reason: Option<orchestrator_types::DoneReason>,
    findings: Vec<ReviewFinding>,
) -> Result<Option<BriefEvent>, EventSourceError> {
    let Some(role_name) = role_by_agent.get(agent_id).cloned() else {
        return Ok(None);
    };
    // ci-watcher keys on node name (mirrors the shipper-agentry literal
    // already present in translate_generic_role_done).
    if role_name == crate::fsm_merge_status::CI_WATCHER_NODE_NAME {
        return Ok(Some(translate_ci_watcher_done(
            verdict,
            reason.as_ref().map(|r| r.cause.as_str()),
            last_shipper_msg,
        )));
    }
    // Cause-driven sub-events — applied directly, no role_kind gate.
    if let Some(ref r) = reason {
        if orchestrator_types::is_disagreement_park_cause(&r.cause) {
            return Ok(Some(BriefEvent::CoderDisagreed {
                disagreements: r.disagreements.clone(),
            }));
        }
    }
    if verdict == EventVerdict::Shipped
        && reason.as_ref().map(|r| r.cause.as_str()) == Some(NO_OP_SHORT_CIRCUIT_CAUSE)
    {
        return Ok(Some(BriefEvent::CoderDoneNoOp {
            reason: NO_OP_VERDICT_REASON.to_string(),
        }));
    }
    Ok(Some(translate_generic_role_done(
        role_name,
        verdict,
        last_shipper_msg,
        findings,
    )))
}

/// `DoneReason.cause` slugs on which a ci-watcher `ReworkNeeded` verdict
/// means "stay at the ci-watcher node" rather than "rewind to the coder":
/// the watcher saw an infrastructure-classified red (`infra_ci`,
/// INV-InfraBlockerNoBump) or exhausted its poll window without a CI
/// conclusion (`ci_runner_pending` / `ci_runner_unreachable`, #1212).
/// None of these is a code failure, so none may consume the rework budget.
const CI_WATCHER_STAY_CAUSES: &[&str] = &["infra_ci", "ci_runner_pending", "ci_runner_unreachable"];

/// ci-watcher `Done` translator — maps the verdict onto `CiState` and
/// threads the last-shipper-Message `head_sha` into `CiResult`.
///
/// `ReworkNeeded` is cause-routed (brf_work_1762_v4 RCA): a code-red CI
/// result (no stay-cause) is a budget-consuming `CiState::Failed` rework —
/// the only budget-consuming CI rework per `brief_retry_budget.md
/// INV-InfraBlockerNoBump`. The pre-fix unconditional `Pending` mapping
/// black-holed every red-CI rework verdict: `Walking + CiResult(Pending)`
/// is an FSM no-op, the driver's `await_fsm_settled` barrier waits for a
/// `retry.attempt` bump that never comes, and the brief dies after 10
/// minutes as an opaque `fsm_settled barrier timeout`.
fn translate_ci_watcher_done(
    verdict: EventVerdict,
    cause: Option<&str>,
    last_shipper_msg: &Option<ShipperMsg>,
) -> BriefEvent {
    let state = match verdict {
        EventVerdict::Shipped => CiState::Success,
        EventVerdict::Failed => CiState::Failed,
        EventVerdict::ReworkNeeded => match cause {
            Some(c) if CI_WATCHER_STAY_CAUSES.contains(&c) => CiState::Pending,
            _ => CiState::Failed,
        },
        EventVerdict::Escalated | EventVerdict::Rejected => CiState::Pending,
    };
    BriefEvent::CiResult {
        state,
        head_sha: last_shipper_msg
            .as_ref()
            .map(|m| m.head_sha.clone())
            .unwrap_or_default(),
    }
}

/// Generic role `Done` translator. Attaches `RunData::PrTracking` when
/// the role is `shipper-agentry` (so the FSM can carry the PR identifiers
/// into Watching); otherwise yields a plain `RoleDone`.
///
/// `findings` (the per-agent accumulation drained by
/// `translate_trace_entry`) attach only on the two rewind verdicts
/// (`ReworkNeeded` / `Failed`) — exactly what the FSM's `rewind_to_entry`
/// consumes for the INV-ConvergingRoundNoBump comparison. Mirrors the
/// spawner's `compute_verdict`, which attaches its accumulation only to
/// `ReworkNeeded` verdicts; on every other verdict the findings are
/// informational trace data and the `RoleDone` stays lean.
fn translate_generic_role_done(
    role_name: String,
    verdict: EventVerdict,
    last_shipper_msg: &Option<ShipperMsg>,
    findings: Vec<ReviewFinding>,
) -> BriefEvent {
    let run_data = if role_name == "shipper-agentry" {
        last_shipper_msg.as_ref().map(|m| RunData::PrTracking {
            pr_number: m.pr_number,
            head_sha: m.head_sha.clone(),
        })
    } else {
        None
    };
    let findings = match verdict {
        EventVerdict::ReworkNeeded | EventVerdict::Failed => findings,
        _ => vec![],
    };
    BriefEvent::RoleDone {
        node_id: orchestrator_types::NodeId(role_name),
        verdict,
        findings,
        run_data,
    }
}
