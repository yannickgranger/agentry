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
use orchestrator_types::{now, Event, EventKind, EventVerdict, RunData};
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
pub fn translate_trace_entry(
    role_by_agent: &mut HashMap<String, String>,
    last_shipper_msg: &mut Option<ShipperMsg>,
    agent_id: String,
    event: Event,
) -> Result<Option<BriefEvent>, EventSourceError> {
    match event.kind {
        EventKind::Event { payload } => translate_event_payload(role_by_agent, agent_id, payload),
        EventKind::Message { to: _, payload } => {
            capture_shipper_message(role_by_agent, last_shipper_msg, &agent_id, &payload);
            Ok(None)
        }
        EventKind::Done {
            verdict, reason, ..
        } => translate_done(role_by_agent, last_shipper_msg, &agent_id, verdict, reason),
        EventKind::RetryRequested { actor, reason } => {
            Ok(Some(BriefEvent::RetryRequested { actor, reason }))
        }
        _ => Ok(None),
    }
}

/// Handles `EventKind::Event` payloads: spawn → CoderStarted / RoleStarted
/// (S1b entry-node spawn-side symmetry), and the daemon-side BriefEvent
/// passthrough used by the wall-clock reaper and handler-error
/// AbortRequested in `daemon::run`.
fn translate_event_payload(
    role_by_agent: &mut HashMap<String, String>,
    agent_id: String,
    payload: JsonValue,
) -> Result<Option<BriefEvent>, EventSourceError> {
    if payload.get("agent_event").and_then(JsonValue::as_str) == Some("spawned") {
        if let Some(role) = payload.get("role_name").and_then(JsonValue::as_str) {
            // Clone so `agent_id` remains available for the BriefEvent-shape
            // parse-failure warn below (#1251/#1298). translate_spawn already
            // clones the agent id internally for its HashMap insert, so this
            // preserves the existing internal pattern.
            if let Some(event) = translate_spawn(role_by_agent, agent_id.clone(), role) {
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
/// (#758/#773 de-gating) and emits the spawn-side lifecycle event for an
/// entry node: `CoderStarted` for a coder entry, `RoleStarted` for any
/// other entry-node role (S1b symmetry). Downstream (non-entry) non-coder
/// spawns insert the mapping and yield `None` — their spawn is not a
/// lifecycle transition.
fn translate_spawn(
    role_by_agent: &mut HashMap<String, String>,
    agent_id: String,
    role: &str,
) -> Option<BriefEvent> {
    // S1b: an ENTRY-node spawn is the FIRST spawn for this brief —
    // `role_by_agent` has recorded nothing yet. Capture that emptiness
    // BEFORE the insert below mutates it; a later (downstream) spawn
    // finds a non-empty map.
    let is_entry_node = role_by_agent.is_empty();
    // #758/#773: record EVERY spawned topology role's agent→role mapping
    // so its later `Done` translates to a RoleDone the FSM can fold.
    // Previously this insert was gated on `role_kind(role).is_some()`,
    // which silently dropped the `Done` of any role outside role_kind's
    // allowlist (e.g. `behavior-anchor-verifier-*`, which does not match
    // the `verifier-` prefix) — the FSM never folded its evidence and the
    // downstream node never spawned. role_kind here now drives only the
    // coder special-case.
    role_by_agent.insert(agent_id.clone(), role.to_string());
    if orchestrator_types::lifecycle::role_kind(role) == Some("coder") {
        return Some(BriefEvent::CoderStarted {
            agent_id,
            role_name: role.to_string(),
            started_at: now(),
        });
    }
    // S1b: a non-coder ENTRY node leaves Submitted via the spawn-side
    // RoleStarted — the symmetry of CoderStarted for a coder entry, but
    // carrying no coder agent payload. The FSM stays role-kind-free: the
    // translator alone selects the entry variant by entry-node identity.
    // A non-coder spawn that is NOT the first (a downstream node) still
    // falls through to None — its spawn is not a lifecycle transition.
    if is_entry_node {
        return Some(BriefEvent::RoleStarted {
            agent_id,
            role_name: role.to_string(),
            started_at: now(),
        });
    }
    None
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
/// `BriefEvent`. Post-#495-beta-b: the translator emits a single generic
/// `RoleDone` for every role's Done event, with three exceptions that the
/// FSM consumes as distinct events:
///
///  - coder's `self_review_disagreed` cause → `CoderDisagreed`
///    (the FSM parks the Walking via OperatorDecision run_data)
///  - coder's no-op short-circuit cause → `CoderDoneNoOp`
///    (the FSM short-circuits Walking{coder} → Shipped)
///  - ci-watcher's Done → `CiResult` (the FSM consumes the poll-shaped
///    state, not a generic verdict)
///
/// Everything else collapses to `RoleDone` — the walker reads `verdict`
/// and updates Walking.evidence; node_id pins the event to the topology
/// node for the late-event fence.
fn translate_done(
    role_by_agent: &HashMap<String, String>,
    last_shipper_msg: &Option<ShipperMsg>,
    agent_id: &str,
    verdict: EventVerdict,
    reason: Option<orchestrator_types::DoneReason>,
) -> Result<Option<BriefEvent>, EventSourceError> {
    let Some(role_name) = role_by_agent.get(agent_id).cloned() else {
        return Ok(None);
    };
    let event = match orchestrator_types::lifecycle::role_kind(&role_name) {
        Some("coder") => translate_coder_done(role_name, verdict, reason.as_ref()),
        Some("ci-watcher") => translate_ci_watcher_done(verdict, last_shipper_msg),
        // Either a recorded role with a non-coder / non-ci-watcher kind
        // (e.g. shipper-agentry carries PrTracking run_data), or
        // #758/#773: a recorded role whose `role_kind` is unknown still
        // completes a topology node — fold it as a generic RoleDone
        // rather than dropping its `Done` (which stalled the walk). With
        // the `role_by_agent` insert de-gated above, this is the
        // catch-all for any role outside role_kind's allowlist.
        Some(_) | None => translate_generic_role_done(role_name, verdict, last_shipper_msg),
    };
    Ok(Some(event))
}

/// Coder `Done` translator. Two cause-driven special cases, otherwise
/// collapses to a plain `RoleDone` carrying the coder's own role_name as
/// `node_id` (no run_data — the FSM's Walking machinery consumes the
/// verdict directly).
fn translate_coder_done(
    role_name: String,
    verdict: EventVerdict,
    reason: Option<&orchestrator_types::DoneReason>,
) -> BriefEvent {
    if let Some(reason) = reason {
        if reason.cause == "self_review_disagreed" {
            return BriefEvent::CoderDisagreed {
                disagreements: reason.disagreements.clone(),
            };
        }
    }
    if verdict == EventVerdict::Shipped
        && reason.map(|r| r.cause.as_str()) == Some(NO_OP_SHORT_CIRCUIT_CAUSE)
    {
        return BriefEvent::CoderDoneNoOp {
            reason: NO_OP_VERDICT_REASON.to_string(),
        };
    }
    BriefEvent::RoleDone {
        node_id: orchestrator_types::NodeId(role_name),
        verdict,
        findings: vec![],
        run_data: None,
    }
}

/// ci-watcher `Done` translator — maps the verdict onto `CiState` and
/// threads the last-shipper-Message `head_sha` into `CiResult`.
fn translate_ci_watcher_done(
    verdict: EventVerdict,
    last_shipper_msg: &Option<ShipperMsg>,
) -> BriefEvent {
    let state = match verdict {
        EventVerdict::Shipped => CiState::Success,
        EventVerdict::Failed => CiState::Failed,
        EventVerdict::Escalated | EventVerdict::ReworkNeeded | EventVerdict::Rejected => {
            CiState::Pending
        }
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
fn translate_generic_role_done(
    role_name: String,
    verdict: EventVerdict,
    last_shipper_msg: &Option<ShipperMsg>,
) -> BriefEvent {
    let run_data = if role_name == "shipper-agentry" {
        last_shipper_msg.as_ref().map(|m| RunData::PrTracking {
            pr_number: m.pr_number,
            head_sha: m.head_sha.clone(),
        })
    } else {
        None
    };
    BriefEvent::RoleDone {
        node_id: orchestrator_types::NodeId(role_name),
        verdict,
        findings: vec![],
        run_data,
    }
}
