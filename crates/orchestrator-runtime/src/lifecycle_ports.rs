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
        EventKind::Event { payload } => {
            if payload.get("agent_event").and_then(JsonValue::as_str) == Some("spawned") {
                if let Some(role) = payload.get("role_name").and_then(JsonValue::as_str) {
                    // S1b: an ENTRY-node spawn is the FIRST spawn for this
                    // brief — `role_by_agent` has recorded nothing yet. Capture
                    // that emptiness BEFORE the insert below mutates it; a later
                    // (downstream) spawn finds a non-empty map.
                    let is_entry_node = role_by_agent.is_empty();
                    // #758/#773: record EVERY spawned topology role's
                    // agent→role mapping so its later `Done` translates to a
                    // RoleDone the FSM can fold. Previously this insert was
                    // gated on `role_kind(role).is_some()`, which silently
                    // dropped the `Done` of any role outside role_kind's
                    // allowlist (e.g. `behavior-anchor-verifier-*`, which does
                    // not match the `verifier-` prefix) — the FSM never folded
                    // its evidence and the downstream node never spawned.
                    // role_kind here now drives only the coder special-case.
                    role_by_agent.insert(agent_id.clone(), role.to_string());
                    if orchestrator_types::lifecycle::role_kind(role) == Some("coder") {
                        return Ok(Some(BriefEvent::CoderStarted {
                            agent_id,
                            role_name: role.to_string(),
                            started_at: now(),
                        }));
                    }
                    // S1b: a non-coder ENTRY node leaves Submitted via the
                    // spawn-side RoleStarted — the symmetry of CoderStarted for
                    // a coder entry, but carrying no coder agent payload. The
                    // FSM stays role-kind-free: the translator alone selects the
                    // entry variant by entry-node identity. A non-coder spawn
                    // that is NOT the first (a downstream node) still falls
                    // through to Ok(None) — its spawn is not a lifecycle
                    // transition.
                    if is_entry_node {
                        return Ok(Some(BriefEvent::RoleStarted {
                            agent_id,
                            role_name: role.to_string(),
                            started_at: now(),
                        }));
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
                if let Ok(brief_event) = serde_json::from_value::<BriefEvent>(payload.clone()) {
                    return Ok(Some(brief_event));
                }
            }
            Ok(None)
        }
        EventKind::Message { to: _, payload } => {
            // The shipper emits `{ pr_number, pr_url, head_sha }` to the
            // ci-watcher just before its own `Done`. Stash the PR
            // identifiers so the subsequent shipper `RoleDone` carries
            // `RunData::PrTracking` and the ci-watcher `CiResult` carries
            // the real head_sha. Messages from any other role are not the
            // translator's concern — yield no BriefEvent either way.
            if role_by_agent.get(&agent_id).map(String::as_str) == Some("shipper-agentry") {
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
            Ok(None)
        }
        EventKind::Done {
            verdict, reason, ..
        } => {
            let Some(role_name) = role_by_agent.get(&agent_id).cloned() else {
                return Ok(None);
            };
            // Post-#495-beta-b: the translator emits a single generic
            // `RoleDone` for every role's Done event, with two
            // exceptions that the FSM consumes as distinct events:
            //
            //  - coder's `self_review_disagreed` cause → CoderDisagreed
            //    (the FSM parks the Walking via OperatorDecision run_data)
            //  - coder's no-op short-circuit cause → CoderDoneNoOp
            //    (the FSM short-circuits Walking{coder} → Shipped)
            //  - ci-watcher's Done → CiResult (the FSM consumes the
            //    poll-shaped state, not a generic verdict)
            //
            // Everything else collapses to RoleDone — the walker reads
            // `verdict` and updates Walking.evidence; node_id pins the
            // event to the topology node for the late-event fence.
            match orchestrator_types::lifecycle::role_kind(&role_name) {
                Some("coder") => {
                    if let Some(reason) = &reason {
                        if reason.cause == "self_review_disagreed" {
                            return Ok(Some(BriefEvent::CoderDisagreed {
                                disagreements: reason.disagreements.clone(),
                            }));
                        }
                    }
                    if verdict == EventVerdict::Shipped
                        && reason.as_ref().map(|r| r.cause.as_str())
                            == Some(NO_OP_SHORT_CIRCUIT_CAUSE)
                    {
                        return Ok(Some(BriefEvent::CoderDoneNoOp {
                            reason: NO_OP_VERDICT_REASON.to_string(),
                        }));
                    }
                    Ok(Some(BriefEvent::RoleDone {
                        node_id: orchestrator_types::NodeId(role_name),
                        verdict,
                        findings: vec![],
                        run_data: None,
                    }))
                }
                Some("ci-watcher") => {
                    let state = match verdict {
                        EventVerdict::Shipped => CiState::Success,
                        EventVerdict::Failed => CiState::Failed,
                        EventVerdict::Escalated
                        | EventVerdict::ReworkNeeded
                        | EventVerdict::Rejected => CiState::Pending,
                    };
                    Ok(Some(BriefEvent::CiResult {
                        state,
                        head_sha: last_shipper_msg
                            .as_ref()
                            .map(|m| m.head_sha.clone())
                            .unwrap_or_default(),
                    }))
                }
                Some(_) => {
                    let run_data = if role_name == "shipper-agentry" {
                        last_shipper_msg.as_ref().map(|m| RunData::PrTracking {
                            pr_number: m.pr_number,
                            head_sha: m.head_sha.clone(),
                        })
                    } else {
                        None
                    };
                    Ok(Some(BriefEvent::RoleDone {
                        node_id: orchestrator_types::NodeId(role_name),
                        verdict,
                        findings: vec![],
                        run_data,
                    }))
                }
                // #758/#773: a recorded role whose `role_kind` is unknown
                // still completes a topology node — fold it as a generic
                // RoleDone rather than dropping its `Done` (which stalled the
                // walk). With the `role_by_agent` insert de-gated above, this
                // is the catch-all for any role outside role_kind's allowlist.
                None => Ok(Some(BriefEvent::RoleDone {
                    node_id: orchestrator_types::NodeId(role_name),
                    verdict,
                    findings: vec![],
                    run_data: None,
                })),
            }
        }
        EventKind::RetryRequested { actor, reason } => {
            Ok(Some(BriefEvent::RetryRequested { actor, reason }))
        }
        _ => Ok(None),
    }
}
