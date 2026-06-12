//! Brief lifecycle state machine — the pure types.
//!
//! Carries the data side of the FSM described in
//! `specs/concepts/brief_lifecycle.md` and the retry budget mechanics in
//! `specs/concepts/brief_retry_budget.md`. The transition function
//! (`handle`) and the gate fan-in decision (`decide`) live in the
//! `orchestrator-fsm` crate (audit cluster 2 — behavior left the shared
//! kernel so an engine change recompiles the daemon, not every crate).

use crate::run_data::RunData;
use crate::team::NodeId;
use crate::{BriefId, EventVerdict, ReviewFinding, Ts};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// Compile-time default for `RetryBudget.max` when a topology does not
/// specify `max_retries`.
pub const DEFAULT_ATTEMPT_CAP: u32 = 3;

/// Hard cap on the auto-rework `max` (INV-ReworkHardCap,
/// `specs/concepts/brief_retry_budget.md`). No per-brief, per-topology, or
/// per-role parameter may yield an effective `RetryBudget.max` above this
/// value. Three rounds is the convergence window — a blocker surviving three
/// coder attempts is a structural problem the loop cannot fix.
pub const REWORK_HARD_CAP: u32 = 3;

/// Compile-time hard ceiling. Topologies declaring `max_retries` above
/// this are rejected at dispatch with `Reason::AcceptanceFailed`.
pub const MAXIMUM_ATTEMPT_CAP: u32 = 10;

/// Persisted projection of a brief's current lifecycle position. The daemon
/// writes one of these per FSM step; the projector replays them on resume.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BriefStateRecord {
    pub brief_id: BriefId,
    pub state: BriefState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_brief_id: Option<BriefId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub composition_role: Option<String>,
    pub at: Ts,
}

/// Per-state retry counter. `attempt` is 1-based: the first authoring run
/// is `attempt=1`, the first rework is `attempt=2`. `max` is the hard cap;
/// when `attempt > max` the FSM short-circuits to `Failed{RetryExhausted}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetryBudget {
    pub attempt: u32,
    pub max: u32,
}

/// Why a brief landed in `BriefState::Failed`. Tagged so dashboards can
/// distinguish budget-exhaustion from human aborts from acceptance gate
/// failures from daemon-internal errors without parsing free text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Reason {
    /// The wall-clock or token budget on the brief was exceeded: the reaper
    /// pushed `BriefEvent::BudgetExhausted` and the FSM transitioned to
    /// `Failed`. Distinct from `RetryExhausted` (the FSM-internal retry
    /// counter), per `specs/concepts/brief_retry_budget.md ## RetryBudget`.
    BudgetExhausted,
    /// The FSM-internal retry counter breached its cap: `increment_or_fail`
    /// or the converging-round backstop in `rewind_to_entry` exhausted
    /// `RetryBudget.max` (non-converging) or `MAXIMUM_ATTEMPT_CAP`
    /// (converging backstop). Distinct from `BudgetExhausted` (the reaper's
    /// wall-clock / token signal), per
    /// `specs/concepts/brief_retry_budget.md ## RetryBudget`.
    RetryExhausted,
    AbortRequested {
        actor: String,
        message: String,
    },
    AcceptanceFailed {
        detail: String,
    },
    /// preflight-criterion-agentry detected a smell heuristic firing on the
    /// brief's `success_criteria`. The criterion is operator-authored and
    /// the smell rules ARE the contract — refining is a code-level change
    /// to the heuristics, not an operator-overridable knob. Smell details
    /// (which smell-id fired, criterion text, baseline value) ride in the
    /// `BriefEvent::PreflightSmellDetected` payload that triggers the
    /// transition; the variant itself carries no payload so dashboards
    /// surface a typed badge without parsing prose.
    PreflightSmell,
    DaemonError {
        detail: String,
    },
    /// Fires when the daemon rejects a brief at pre-mint intake (TargetRepo parse failure or allowlist denial). The brief never enters the FSM; this variant exists so the terminal :state record can be written from the intake-reject path, making cleanup and orphan-detection treat intake-reject uniformly with FSM-terminal failures.
    IntakeRejected {
        // Rust field stays `kind` (carries the IntakeError discriminant string,
        // e.g. "MissingTargetRepo"); renamed on the wire because the enum's
        // `#[serde(tag = "kind")]` already claims that JSON key for the variant
        // discriminator.
        #[serde(rename = "intake_error_kind")]
        kind: String,
    },
    /// Fires when the daemon's boot-time resume scan finds a brief in a
    /// non-terminal `:state` whose named container is no longer alive.
    DaemonRestartedDuringExecution,
    /// Fires when the daemon's spawn-time pre-check finds the role-runner
    /// binary's embedded SHA differs from the daemon's marker
    /// (`MARKER_KEY` in `orchestrator_types::build_provenance`). The brief
    /// is failed pre-spawn; the operator action is to rebuild the runner
    /// binary via `just <name>-runner-binary` so the container ships with
    /// the matching SHA.
    ContainerSHAStaleness {
        daemon_sha: String,
        runner_sha: String,
    },
    /// Captain rejected a coder-flagged disagreement via captain decide reject.
    /// The reason carries the captain's prose explanation (audit trail).
    CaptainRejectedDisagreement {
        reason: String,
    },
    /// `build_walk_config` could not derive a unique entry vertex from the
    /// topology (zero or more than one node with empty `expected_inbound`).
    /// A topology-data bug — the brief fails with this so the operator
    /// fixes the topology rather than silently routing through an
    /// arbitrary node.
    TopologyInvalid {
        detail: String,
    },
}

/// CI status carried by a `BriefEvent::CiResult`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CiState {
    Pending,
    Success,
    Failed,
}

/// The position-free key by which a coder's disagreement names the
/// spec-section it could not realize — a concept-doc (`concept_doc`,
/// e.g. `brief_lifecycle.md`) and a heading (`heading`, e.g.
/// `DisagreementSummary`), and nothing lower: no file, no line, no
/// expression. The successor to the retired brief verb as the
/// disagreement key, position-free by construction (it names a spec
/// artifact the spec owner authored, never a code position the captain
/// would be guessing). See `specs/concepts/spec_slice_ref.md` +
/// RFC-officer-circle-and-reconciliation-loop C-12.
///
/// `serde(deny_unknown_fields)` for parity with `DisagreementSummary` —
/// extra keys are a hard error rather than silently dropped.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpecSliceRef {
    pub concept_doc: String,
    pub heading: String,
}

/// The lane a coder disagreement resolved through — the wire-level
/// discriminator on `DisagreementSummary` realizing the two-lane contract
/// (`agent_contract.md #### Two-lane disagreement resolution`).
///
/// Defaults to `Park` so every already-persisted record without the field
/// still parses, preserving the existing `CoderDisagreed → operator_decision`
/// semantics byte-for-byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[derive(Default)]
pub enum DisagreementLane {
    /// An enforced authority (a `specs/concepts/` heading, a fence, an
    /// acceptance criterion, or the brief's own coherent majority against one
    /// stale clause) decided the tension; the coder resolved toward it and
    /// shipped. `spec_ref` is MANDATORY and non-null in this lane — the
    /// citation of the deciding authority. An ungrounded record (no citable
    /// authority) is invalid in this lane by construction; it falls back to
    /// `Park`.
    GroundedSelfAdjudication,
    /// No enforced authority resolves the tension (genuine intent ambiguity);
    /// the record rides the existing `CoderDisagreed → operator_decision` park
    /// unchanged.
    #[default]
    Park,
}

/// One coder-flagged disagreement with a brief verb. The coder produced
/// applied_form (the variant it actually emitted) and rationale (why)
/// instead of the literal verb. F6a (PR #443) added these fields to
/// the role-runtime UnappliedVerb shape; F6b (this brief + 449b) lifts
/// them into orchestrator-types so the FSM can carry disagreements
/// across phases without a role-runtime dependency. Wire-equivalent
/// to UnappliedVerb at the JSON level.
///
/// `spec_ref` is the position-free successor to `verb` as the dispute
/// key (`SpecSliceRef`): when present, the disagreement is about a
/// spec-section the coder could not realize, not a literal verb. `None`
/// for legacy verb-keyed disagreements.
///
/// `lane` is the two-lane discriminator (`agent_contract.md #### Two-lane
/// disagreement resolution`). Defaults to `Park` for records emitted before
/// this field was introduced, preserving existing park semantics.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DisagreementSummary {
    pub verb: String,
    #[serde(default)]
    pub applied_form: String,
    #[serde(default)]
    pub rationale: String,
    #[serde(default)]
    pub spec_ref: Option<SpecSliceRef>,
    /// Which lane this disagreement resolved through. Defaults to `Park` for
    /// backward compatibility with records emitted before the two-lane field
    /// was introduced (#1741a).
    #[serde(default)]
    pub lane: DisagreementLane,
}

/// The position a brief occupies inside the lifecycle FSM.
///
/// Post-#495-beta-b: collapsed to 4 variants. `Walking` carries the
/// brief's position inside the team-topology DAG — the node whose role
/// just reported (`node_id`), the accumulated multiset of per-node
/// verdicts (`evidence`), per-node run data (`run_data` — coder agent
/// id, PR tracking, or operator-decision park payload), and the retry
/// budget. `Submitted` is the pre-walk state before any role spawns;
/// `Shipped` and `Failed` are the two terminals.
///
/// The legacy phase-specific variants (`Authoring`, `Verifying`,
/// `Reviewing`, `Reworking`, `Shipping`, `Watching`, `Extension`,
/// `AwaitingCaptainDecision`) were deleted in beta-b — phase names are
/// now metadata on the topology, not enum variants. See
/// `specs/concepts/brief_lifecycle.md` for the post-collapse doctrine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BriefState {
    Submitted,
    /// Per-node lifecycle position. `node_id` is the role-name of the
    /// node whose most recent `RoleDone` shaped the current state — also
    /// used by the projector as the late-event fence reference (events
    /// for nodes already passed by the walker are dropped with a
    /// tracing warn, not propagated as `InvalidTransition`).
    ///
    /// `evidence` accumulates `(NodeId → EventVerdict)` across the
    /// whole walk; the projector consults it on every `RoleDone` to
    /// decide whether each downstream node's gate (per `WalkConfig`)
    /// is satisfied.
    ///
    /// `run_data` carries the per-node variant: `Coder { agent_id }`
    /// while a coder container is alive, `PrTracking { pr_number,
    /// head_sha }` from the shipper onward, `OperatorDecision
    /// { disagreements }` when a coder reported a deliberate
    /// disagreement and the brief is parked for captain decide, or
    /// `None` for stateless nodes.
    ///
    /// `prior_round_findings` is the Blocker subset of the immediately-prior
    /// rework round's findings — the comparison substrate for
    /// INV-ConvergingRoundNoBump. Empty on the first attempt, on captain
    /// rework, and after a gate-based rewind. Omitted from the wire when
    /// empty so old state records deserialize cleanly with `serde(default)`.
    ///
    /// `waived_findings` is the set of Blocker findings whose identities were
    /// waived at the most recent `CaptainAccepted` transition
    /// (INV-DurableAccept, `brief_retry_budget.md`). Captured from
    /// `prior_round_findings` at accept time, threaded through every
    /// subsequent `Walking` state. Empty when no `CaptainAccepted` has
    /// occurred. Additive serialization: legacy records deserialize with an
    /// empty set via `serde(default)`.
    Walking {
        node_id: NodeId,
        evidence: BTreeMap<NodeId, EventVerdict>,
        run_data: RunData,
        retry: RetryBudget,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        prior_round_findings: Vec<ReviewFinding>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        waived_findings: Vec<ReviewFinding>,
    },
    Shipped,
    Failed {
        reason: Reason,
    },
}

/// Inputs to the FSM. Each variant corresponds to one observable signal
/// the daemon harvests from agent stdout, the gitea poller, or a human
/// command-channel message.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BriefEvent {
    CoderStarted {
        agent_id: String,
        /// The full role name as emitted by the spawner (e.g.
        /// `"coder-claude-agentry"`, `"coder-codex-agentry"`). Carried so
        /// the FSM can construct `BriefState::Walking { node_id }` keyed
        /// off the topology-declared role name rather than a hardcoded
        /// literal. The translator copies this from the `spawned` event's
        /// `role_name` payload at `lifecycle_ports.rs`'s coder dispatch.
        #[serde(default)]
        role_name: String,
        #[serde(default = "crate::now")]
        started_at: Ts,
    },
    /// The spawn-side symmetry of the generic `RoleDone`: emitted by the
    /// translator for a non-coder topology entry node. From `Submitted`
    /// it transitions the brief into `Walking` at the entry node
    /// (`NodeId(role_name)`) with `RunData::None`, the same way
    /// `CoderStarted` does for a coder entry node — except a non-coder
    /// entry carries no coder agent payload. Serializes as
    /// `kind = "role_started"`.
    RoleStarted {
        agent_id: String,
        role_name: String,
        #[serde(default = "crate::now")]
        started_at: Ts,
    },
    /// Coder reported terminal Shipped but produced no diff against base
    /// (acceptance passed against work that was already on the base
    /// branch). Short-circuits the FSM `Walking{coder} → Shipped`,
    /// bypassing every downstream node since there is nothing for them
    /// to operate on. The free-text reason carries the coder's diagnosis
    /// for the operator-visible terminal verdict.
    CoderDoneNoOp {
        reason: String,
    },
    /// Self-review found unapplied verbs but every miss has applied_form+rationale
    /// set. Coder is flagging a deliberate disagreement, not a failure. The FSM
    /// flips the coder's `Walking{run_data: Coder{..}}` to
    /// `Walking{run_data: OperatorDecision{disagreements}}` and the brief is
    /// parked until CaptainAccepted / CaptainRejected fires.
    CoderDisagreed {
        disagreements: Vec<DisagreementSummary>,
    },
    CiResult {
        state: CiState,
        head_sha: String,
    },
    RebaseStarted,
    Rebased {
        new_head_sha: String,
    },
    RetryRequested {
        actor: String,
        reason: String,
    },
    AbortRequested {
        actor: String,
        message: String,
    },
    /// Captain endorses the disagreed-form output. The FSM treats the brief
    /// as if the coder had shipped normally — advances the walker from
    /// the coder node to its downstream node(s) using the work that's
    /// already in the brief workspace. The current `Walking.evidence`
    /// records the coder's contribution as `EventVerdict::Shipped` so
    /// the next gate sees a clean inbound.
    CaptainAccepted,
    /// Captain explicitly rejects the disagreement. The FSM transitions to
    /// `Failed{CaptainRejectedDisagreement{reason}}`.
    CaptainRejected {
        reason: String,
    },
    /// Captain sends the disagreed brief back to the coder for rework with
    /// corrective `directives` (free-form guidance — like a reject `reason`,
    /// but constructive: the brief lives on). The FSM rewinds the coder
    /// sub-dag with the SAME full-reset a `ReworkNeeded` verdict produces
    /// (empty evidence, reset to the entry node, retry budget incremented).
    /// The directives reach the re-spawned coder as a synthetic blocker
    /// finding `cli_decide::run_rework` appends to the trace — the same
    /// channel `dispatch_reworks` uses for reviewer findings — so they fold
    /// into the coder's rework banner. The third captain-decision outcome
    /// beside [`CaptainAccepted`] (ship) and [`CaptainRejected`] (fail).
    ///
    /// [`CaptainAccepted`]: BriefEvent::CaptainAccepted
    /// [`CaptainRejected`]: BriefEvent::CaptainRejected
    CaptainRework {
        directives: String,
    },
    BudgetExhausted,
    /// preflight-criterion-agentry's smell heuristics fired on the brief's
    /// `success_criteria`. The runner emits `done failed` with
    /// `cause: "preflight_smell"`; the daemon's trace translator (wired in
    /// 84b-2) folds that into this variant so the FSM can transition the
    /// brief to `Failed { reason: PreflightSmell }`. Carries the smell
    /// identifier plus the criterion text and observed baseline so the
    /// terminal verdict surfaces enough context for the operator to
    /// rewrite the criterion without re-reading the trace stream.
    PreflightSmellDetected {
        smell_id: String,
        criterion: String,
        baseline: String,
    },
    /// Per-node done signal — the single generic role-completion event
    /// after beta-b's collapse. The translator emits this for every
    /// `EventKind::Done` regardless of role (coder, ac-verifier,
    /// reviewer, shipper, ci-watcher). Carries the source node id, the
    /// node's verdict, any review findings the role produced, and an
    /// optional `RunData` payload. The shipper's emit carries
    /// `Some(RunData::PrTracking { pr_number, head_sha })` so the
    /// walker's next state (ci-watcher node) inherits PR identifiers;
    /// other roles emit `run_data: None`.
    RoleDone {
        node_id: NodeId,
        verdict: EventVerdict,
        findings: Vec<ReviewFinding>,
        run_data: Option<RunData>,
    },
}

/// Returned when an event is not legal in the current state. Carries an
/// owned snapshot of both so the caller can log or surface the bad pair
/// without re-borrowing.
#[derive(Debug, Clone, PartialEq)]
pub struct InvalidTransition {
    pub from: BriefState,
    pub event: BriefEvent,
}

// ---------------------------------------------------------------------------
// Gate-policy types (#396a). The pure `decide()` that folds verdicts against
// these lives in the `orchestrator-fsm` crate next to `handle`.
// ---------------------------------------------------------------------------

/// The rule applied at a phase fan-in to fold a multiset of role verdicts
/// into a single `Decide` outcome.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GatePolicy {
    AllMustPass,
    FailFast,
    Majority { threshold_pct: u32 },
}

/// Pairs a `GatePolicy` with the list of role names the gate waits on.
/// `expected_roles` holds full role names (`NodeId.0` values, e.g.
/// `"ac-verifier-claude-agentry"`); the shape is generic and accepts any list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GateConfig {
    pub expected_roles: Vec<String>,
    pub policy: GatePolicy,
}

/// Per-node walker config: the node's class, the inbound edges that must
/// fire before the node is considered ready, and the gate policy used to
/// fold inbound verdicts. Beta-a precursor — beta-b's walker consumes
/// this; nothing in the FSM reads it yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NodeConfig {
    pub class: crate::team::NodeClass,
    pub expected_inbound: Vec<NodeId>,
    pub policy: GatePolicy,
}

/// Adjacency + per-node config for the lifecycle DAG walker. Built from
/// `TeamTopology` by the runtime helper `build_walk_config`. Beta-a
/// precursor — beta-b's walker consumes this; nothing in the FSM
/// reads it yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WalkConfig {
    pub adjacency: HashMap<NodeId, Vec<NodeId>>,
    pub node_configs: HashMap<NodeId, NodeConfig>,
    /// Seed for `RetryBudget.max` on the Submitted → Walking entry
    /// transitions — the topology's declared budget, mapped by
    /// `build_walk_config` as `team.max_retries.max(1)` (`max_retries: 0`
    /// means "no retry" = one attempt; `attempt` is 1-based and
    /// `increment_or_fail` fails on `next > max`). This makes the FSM the
    /// single budget authority: before this field the FSM seeded the
    /// compile-time `DEFAULT_ATTEMPT_CAP` while the daemon's rework gate
    /// separately enforced `team.max_retries` — a split-brain in which the
    /// loop-side gate (convergence-blind) always bound first and
    /// INV-ConvergingRoundNoBump could never fire.
    /// `serde(default = DEFAULT_ATTEMPT_CAP)` keeps persisted pre-field
    /// payloads deserializing.
    #[serde(default = "default_attempt_cap")]
    pub max_attempts: u32,
}

/// serde default for [`WalkConfig::max_attempts`] — the pre-field
/// behavior ([`DEFAULT_ATTEMPT_CAP`]).
fn default_attempt_cap() -> u32 {
    DEFAULT_ATTEMPT_CAP
}

/// Return value of the pure `decide` function. Transient — not persisted,
/// not serialized, does not appear in `BriefStateRecord`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decide {
    Wait,
    Pass,
    Rework { detail: String },
    Reject { detail: String },
}
