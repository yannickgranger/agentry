//! Event — what agents emit on stdout as NDJSON.
//!
//! Every line from an agent's stdout is parsed as one `Event`. The container
//! runner mirrors every event to `agentry:brief:{id}:trace`. The permit broker
//! subscribes and enforces tool allowlists.

use crate::{lifecycle::DisagreementSummary, now, review::ReviewFinding, Ts};
use serde::{Deserialize, Serialize};

/// Verdict emitted by an agent at the end of its run. Distinct from the
/// team-level `crate::verdict::Verdict` — this one travels on the stdout
/// NDJSON wire, the team-level one is persisted as the brief's outcome.
///
/// `ReworkNeeded` and `Rejected` are review-producer verdicts. `ReworkNeeded`
/// signals the daemon to rewind to the upstream worker; the findings
/// themselves travel as separate `EventKind::Finding` events emitted BEFORE
/// the `Done` event and accumulated by the spawner. `Rejected` signals "don't
/// bother retrying".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventVerdict {
    Shipped,
    Failed,
    Escalated,
    ReworkNeeded,
    Rejected,
}

/// Optional structured cause attached to a `Done` event when the verdict was
/// forced by an unexpected exit, timeout, or signal — set by
/// `agentry_role_runtime::DoneGuard`'s Drop impl. Absent on roles that
/// emitted `done` explicitly on their own happy path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoneReason {
    /// Short symbolic cause: `"unexpected_exit"` (DoneGuard default),
    /// future: `"timeout"`, `"signal"`, etc.
    pub cause: String,
    /// Exit code captured at the call site if known. Drop-time always emits
    /// `None` because Rust's drop runs before the kernel returns the
    /// process status; roles that detect a specific failure code can call
    /// `emit_done(EventVerdict::Failed, Some(DoneReason { exit_code: Some(_), .. }))`
    /// explicitly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    /// Coder-flagged disagreements for the F6b path. Populated by the
    /// coder runner when it cannot satisfy the work it was asked to do but
    /// the miss is deliberate, not a failure — either a self-review unapplied
    /// verb that carries applied_form + rationale, or a no-op rework against
    /// reviewer blocker findings (#1661). Carried via the Done event so the
    /// daemon's translator can emit BriefEvent::CoderDisagreed without reading
    /// a separate redis key. Non-empty iff `is_disagreement_park_cause(cause)`.
    #[serde(default)]
    pub disagreements: Vec<DisagreementSummary>,
}

/// Cause a coder emits when its self-review reports a deliberate disagreement
/// with a brief verb (#1388): every unapplied verb carries applied_form +
/// rationale. Routes to `BriefEvent::CoderDisagreed` (captain park).
pub const CAUSE_SELF_REVIEW_DISAGREED: &str = "self_review_disagreed";

/// Cause a coder emits when a rework iteration produced zero changes against
/// the reviewer's blocker findings (#1661): the coder cannot satisfy a
/// non-actionable finding, and re-verifying the unchanged tree would loop to
/// `Failed{BudgetExhausted}`. Same captain-park routing as
/// [`CAUSE_SELF_REVIEW_DISAGREED`].
pub const CAUSE_REWORK_NOOP_DISAGREED: &str = "rework_noop_disagreed";

/// Cause emitted when the coder's self-review found divergences that are ALL
/// grounded in an enforced authority (lane-1 per `agent_contract.md ####
/// Two-lane disagreement resolution`). The coder resolved toward the authority
/// and SHIPS — this cause does NOT route to `BriefEvent::CoderDisagreed` (no
/// captain park). The `DoneReason.disagreements` vector carries the lane-1
/// records so the reviewer can verify post-hoc that each `spec_ref` actually
/// adjudicates the tension (#1741b).
pub const CAUSE_SELF_REVIEW_LANE_1: &str = "self_review_lane_1";

/// Cause emitted when the rework recon pass diagnosed a conflict (#1737 R2a):
/// one or more `ReworkEntry::Conflict` entries declare the finding cannot be
/// resolved without violating a brief boundary or a governing spec clause.
/// The write pass fires no work; the park is budget-neutral. Routes to
/// `BriefEvent::CoderDisagreed` (captain park) — same path as
/// [`CAUSE_SELF_REVIEW_DISAGREED`] and [`CAUSE_REWORK_NOOP_DISAGREED`].
pub const CAUSE_REWORK_CONFLICT_DISAGREED: &str = "rework_conflict_disagreed";

/// Cause a reviewer-mechanical runner emits when the acceptance command returned
/// non-zero but no failure marker was identifiable in the captured output — an
/// unactionable failure surfaced as an advisory `infra_blocker` trace event.
///
/// Routing: `EventVerdict::Failed` with this cause flows via
/// `process_outcomes → failures → BreakFailed` (not `dispatch_reworks`) and
/// therefore does **not** call `increment_or_fail` — no retry budget is
/// consumed per `INV-InfraBlockerNoBump` (see `executor/localpodman.rs`
/// `surface_sidecar_infra_blocker` for the authoritative routing commentary).
/// The cause is diagnostic-only; the `InfraBlocker` trace event carries the
/// actionable detail.
pub const CAUSE_INFRA_ACCEPTANCE: &str = "infra_acceptance";

/// True iff `cause` is a coder disagreement-park cause that the translator
/// routes to `BriefEvent::CoderDisagreed` (→ `Walking{OperatorDecision}`).
///
/// Single source for BOTH the FSM translator (`lifecycle_ports::translate_done`)
/// and the team-orchestration yield (`outcome_processing`) so a new
/// disagreement source can never route to one but not the other — the gap that
/// would otherwise silently classify a parked disagreement as a generic team
/// Failed.
#[must_use]
pub fn is_disagreement_park_cause(cause: &str) -> bool {
    cause == CAUSE_SELF_REVIEW_DISAGREED
        || cause == CAUSE_REWORK_NOOP_DISAGREED
        || cause == CAUSE_REWORK_CONFLICT_DISAGREED
}

/// A tool call attempt — content that the permit broker inspects.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    pub tool: String,
    #[serde(default)]
    pub args: serde_json::Value,
}

/// The kind of event. `Done` is terminal; any other kind means the agent is still running.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EventKind {
    /// Agent is running; payload is freeform.
    Event { payload: serde_json::Value },
    /// Agent is about to call a tool. Permit broker checks against allowlist.
    ToolCall { call: ToolCall },
    /// A tool invocation the agent attempted was refused — either by
    /// `claude --allowedTools` pre-spawn fencing or by the daemon's permit
    /// broker post-hoc audit. `command` carries the concrete invocation
    /// string when available (e.g. the Bash command), `None` when the
    /// refusal was on the tool name alone.
    ToolRefused {
        tool: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        command: Option<String>,
    },
    /// Agent has a message for another role — content ends up in `to`'s inbox.
    Message {
        to: String,
        payload: serde_json::Value,
    },
    /// Human-readable log line.
    Log { level: String, msg: String },
    /// One review finding; the spawner accumulates findings and attaches
    /// them to the team-level `Verdict` when the `Done` event's verdict is
    /// `ReworkNeeded`.
    Finding { finding: ReviewFinding },
    /// Watchdog-emitted diagnosis: an agent's progress judgment plus the
    /// trace evidence that backed it. XADDed by the watchdog tick to the
    /// agent's brief trace stream so projector watermarks advance and
    /// downstream consumers (dashboards, captain, future commandant
    /// officer council) read it on the same wire as every other event.
    Status {
        agent_id: String,
        ok: bool,
        stuck: bool,
        reason: String,
        selector_name: String,
        evidence_event_ids: Vec<String>,
    },
    /// Operator-initiated retry signal: surfaces on the brief's trace
    /// stream as `{"type":"retry_requested","actor":"...","reason":"..."}`
    /// and is decoded by the lifecycle EventSource into
    /// `BriefEvent::RetryRequested`. The producer (operator CLI,
    /// dashboard button, external script) is out of scope here — this
    /// variant exists so the EventSource can decode the entry when
    /// something else writes it.
    RetryRequested { actor: String, reason: String },
    /// An agent's structured notice that it hit a *real* infrastructure
    /// blocker (a required tool/service/credential genuinely unavailable).
    /// Non-terminal — advisory, surfaced to the dashboard on the trace wire.
    /// Per `specs/concepts/agent_contract.md ## EventKind`.
    InfraBlocker { detail: String },
    /// Agent is done; terminal.
    Done {
        verdict: EventVerdict,
        /// Optional structured cause — set by `DoneGuard` on unexpected
        /// exits, or by callers who know their failure code at the
        /// emit-site. Backwards-compatible: missing in the JSON
        /// deserialises to `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<DoneReason>,
        /// Total `tool_refused` events the agent emitted during its run, set
        /// by `emit_done` reading the static atomic counter incremented at each
        /// `emit_tool_refused` call. Backwards-compatible: missing in JSON
        /// deserialises to 0.
        #[serde(default)]
        refusal_count: u32,
    },
}

/// A stamped event.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub at: Ts,
    #[serde(flatten)]
    pub kind: EventKind,
}

impl Event {
    #[must_use]
    pub fn new(kind: EventKind) -> Self {
        Self { at: now(), kind }
    }

    #[must_use]
    pub fn is_terminal(&self) -> bool {
        matches!(self.kind, EventKind::Done { .. })
    }

    #[must_use]
    pub fn verdict(&self) -> Option<EventVerdict> {
        match &self.kind {
            EventKind::Done { verdict, .. } => Some(*verdict),
            _ => None,
        }
    }
}
