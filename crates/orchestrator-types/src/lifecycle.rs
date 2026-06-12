//! Brief lifecycle state machine — pure types and transition function.
//!
//! Implements the FSM described in `specs/concepts/brief_lifecycle.md` and
//! the retry budget mechanics in `specs/concepts/brief_retry_budget.md`.
//!
//! `handle` is a pure function of `(state, event)`. Wall-clock time and
//! brief-id wrapping are layered by the daemon caller (see L.2).

use crate::run_data::RunData;
use crate::team::NodeId;
use crate::{BriefId, EventVerdict, FindingOrigin, ReviewFinding, Severity, Ts};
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

/// Pure transition function. Returns the new state for a valid transition,
/// or `InvalidTransition` for an event that is not allowed in the current
/// state. Never panics, never awaits, never performs I/O.
///
/// Post-#495-beta-b shape: drives a generic topology-walker. Inputs are
/// the current `BriefState`, the next `BriefEvent`, the precomputed
/// `WalkConfig` for the brief's team topology (adjacency + per-node
/// gate config), and `entry_node` (the unique topology root — the node
/// whose `expected_inbound` is empty; the projector computes it once
/// from `WalkConfig` and threads it here on every call).
///
/// Retry-budget contract: when a transition would push `attempt > max`
/// on a non-terminal state, the function returns `Failed{RetryExhausted}`
/// instead of the proposed next state.
///
/// Error type is boxed because [`InvalidTransition`] embeds `BriefState +
/// BriefEvent`, both of which grow whenever a new variant lands; clippy's
/// `result_large_err` lint (denied as error in CI) flags the unboxed
/// shape once the inner pair crosses the 128-byte threshold.
pub fn handle(
    state: &BriefState,
    event: &BriefEvent,
    walk_config: &WalkConfig,
    entry_node: &NodeId,
) -> Result<BriefState, Box<InvalidTransition>> {
    let invalid = || {
        Err(Box::new(InvalidTransition {
            from: state.clone(),
            event: event.clone(),
        }))
    };

    // Universal aborts on every non-terminal state.
    if !matches!(state, BriefState::Shipped | BriefState::Failed { .. }) {
        match event {
            BriefEvent::AbortRequested { actor, message } => {
                return Ok(BriefState::Failed {
                    reason: Reason::AbortRequested {
                        actor: actor.clone(),
                        message: message.clone(),
                    },
                });
            }
            BriefEvent::BudgetExhausted => {
                return Ok(BriefState::Failed {
                    reason: Reason::BudgetExhausted,
                });
            }
            _ => {}
        }
    }

    match (state, event) {
        // ---- Submitted ----
        // First coder spawn: enter Walking at the entry node. The
        // node_id comes from the event's role_name (the spawner-emitted
        // role identifier) — DO NOT hardcode any coder role name here.
        // The entry_node arg is the topology root (computed by the
        // projector from WalkConfig.adjacency) and must equal
        // NodeId(role_name) for a well-formed dispatch; if it doesn't,
        // that's a topology-vs-spawn mismatch and we trust the event
        // since it reflects the actually-spawned role.
        (
            BriefState::Submitted,
            BriefEvent::CoderStarted {
                agent_id,
                role_name,
                ..
            },
        ) => Ok(BriefState::Walking {
            node_id: NodeId(role_name.clone()),
            evidence: BTreeMap::new(),
            run_data: RunData::Coder {
                agent_id: agent_id.clone(),
            },
            retry: RetryBudget {
                attempt: 1,
                max: walk_config.max_attempts,
            },
            prior_round_findings: vec![],
            waived_findings: vec![],
        }),

        // ---- Submitted + RoleStarted (non-coder entry node) ----
        // The spawn-side symmetry of CoderStarted for a non-coder entry
        // node: enter Walking at the entry node keyed off the event's
        // role_name with RunData::None (no coder agent payload). The FSM
        // stays role-kind-free — the translator decides which entry event
        // to emit by entry-node identity.
        (BriefState::Submitted, BriefEvent::RoleStarted { role_name, .. }) => {
            Ok(BriefState::Walking {
                node_id: NodeId(role_name.clone()),
                evidence: BTreeMap::new(),
                run_data: RunData::None,
                retry: RetryBudget {
                    attempt: 1,
                    max: walk_config.max_attempts,
                },
                prior_round_findings: vec![],
                waived_findings: vec![],
            })
        }

        // ---- Walking + preflight smell (only at the entry coder node) ----
        (
            BriefState::Walking {
                node_id,
                run_data: RunData::Coder { .. },
                ..
            },
            BriefEvent::PreflightSmellDetected { .. },
        ) if node_id == entry_node => Ok(BriefState::Failed {
            reason: Reason::PreflightSmell,
        }),

        // ---- Walking + no-op short-circuit (only at the entry coder node) ----
        // Acceptance passed against work already on base; skip every
        // downstream node since there's nothing to operate on.
        (
            BriefState::Walking {
                node_id,
                run_data: RunData::Coder { .. },
                ..
            },
            BriefEvent::CoderDoneNoOp { .. },
        ) if node_id == entry_node => Ok(BriefState::Shipped),

        // ---- Walking + CoderDisagreed (only at coder node with Coder run_data) ----
        // Flip the run_data to OperatorDecision; keep the node_id and
        // evidence intact. The brief is now parked awaiting captain decide.
        (
            BriefState::Walking {
                node_id,
                evidence,
                run_data: RunData::Coder { .. },
                retry,
                prior_round_findings,
                waived_findings,
            },
            BriefEvent::CoderDisagreed { disagreements },
        ) => Ok(BriefState::Walking {
            node_id: node_id.clone(),
            evidence: evidence.clone(),
            run_data: RunData::OperatorDecision {
                disagreements: disagreements.clone(),
            },
            retry: *retry,
            prior_round_findings: prior_round_findings.clone(),
            waived_findings: waived_findings.clone(),
        }),

        // ---- Walking + CaptainAccepted (only with OperatorDecision run_data) ----
        // Treat as if the coder had shipped: record Shipped in evidence
        // and advance the walker. The agent_id is no longer known
        // (operator-decision park is post-coder-exit), so run_data resets
        // to None on the next node.
        //
        // INV-DurableAccept: capture park-round Blocker identities from
        // `prior_round_findings` as the brief's waived findings. These are
        // already the Blocker subset (set by `rewind_to_entry`), so no
        // re-filter is needed here. The accept replaces any prior waiver.
        (
            BriefState::Walking {
                node_id,
                evidence,
                run_data: RunData::OperatorDecision { .. },
                retry,
                prior_round_findings,
                ..
            },
            BriefEvent::CaptainAccepted,
        ) => {
            let mut new_evidence = evidence.clone();
            new_evidence.insert(node_id.clone(), EventVerdict::Shipped);
            let waived = prior_round_findings.clone();
            advance_walker(
                node_id,
                new_evidence,
                RunData::None,
                *retry,
                walk_config,
                entry_node,
                WalkFindings {
                    prior_round: prior_round_findings,
                    waived: &waived,
                },
            )
        }

        // ---- Walking + CaptainRejected ----
        (
            BriefState::Walking {
                run_data: RunData::OperatorDecision { .. },
                ..
            },
            BriefEvent::CaptainRejected { reason },
        ) => Ok(BriefState::Failed {
            reason: Reason::CaptainRejectedDisagreement {
                reason: reason.clone(),
            },
        }),

        // ---- Walking + CaptainRework (re-run the coder sub-dag with directives) ----
        // The third decision outcome: neither ship (CaptainAccepted) nor fail
        // (CaptainRejected), but rework. A captain decide-rework PRESERVES the
        // retry budget — it is a deliberate decision, not an auto-rework attempt,
        // so it never consumes the auto-rework budget and never instant-fails a
        // brief parked at attempt==max (#1578). The corrective directives reach
        // the re-spawned coder out-of-band, via the trace findings-message
        // `cli_decide::run_rework` appends (the same channel a reviewer
        // `ReworkNeeded` uses in `dispatch_reworks`), so no FSM state carries
        // them — the rewind only re-runs the sub-dag.
        (
            BriefState::Walking {
                run_data: RunData::OperatorDecision { .. },
                retry,
                waived_findings,
                ..
            },
            BriefEvent::CaptainRework { .. },
        ) => Ok(rewind_to_entry_keep_budget(
            *retry,
            entry_node,
            waived_findings,
        )),

        // ---- Walking + RoleDone (the universal node-completion event) ----
        // Update evidence with the just-reported node's verdict, then
        // advance the walker based on adjacency + per-node gates.
        // Late-event check: if the reporting node is upstream of the
        // current walker position (i.e., already passed), drop silently
        // (return state unchanged). The lifecycle_driver caller is
        // expected to emit a tracing::warn for the dropped event but
        // does so by detecting state == new_state with event = RoleDone.
        (
            BriefState::Walking {
                node_id,
                evidence,
                run_data,
                retry,
                prior_round_findings,
                waived_findings,
            },
            BriefEvent::RoleDone {
                node_id: reporter,
                verdict,
                findings,
                run_data: rd_payload,
            },
        ) => {
            if is_late_event(reporter, node_id, walk_config) {
                return Ok(BriefState::Walking {
                    node_id: node_id.clone(),
                    evidence: evidence.clone(),
                    run_data: run_data.clone(),
                    retry: *retry,
                    prior_round_findings: prior_round_findings.clone(),
                    waived_findings: waived_findings.clone(),
                });
            }
            let mut new_evidence = evidence.clone();
            new_evidence.insert(reporter.clone(), *verdict);
            let inherited_run_data = rd_payload.clone().unwrap_or(RunData::None);
            match verdict {
                EventVerdict::Shipped => advance_walker(
                    reporter,
                    new_evidence,
                    inherited_run_data,
                    *retry,
                    walk_config,
                    entry_node,
                    WalkFindings {
                        prior_round: prior_round_findings,
                        waived: waived_findings,
                    },
                ),
                EventVerdict::ReworkNeeded | EventVerdict::Failed => {
                    // INV-DurableAccept: filter out Blocker findings whose identity was
                    // waived at CaptainAccepted before applying rewind classification.
                    // When no Blockers survive the filter, treat the verdict as Shipped
                    // and advance — a reviewer re-flagging an accepted finding is not a
                    // rework. Empty waiver set is handled implicitly: is_waived returns
                    // false for every finding when waived is empty, so effective_findings
                    // equals findings unchanged.
                    let effective_findings: Vec<ReviewFinding> = findings
                        .iter()
                        .filter(|f| !is_waived(f, waived_findings))
                        .cloned()
                        .collect();
                    let surviving_blockers = effective_findings
                        .iter()
                        .any(|f| matches!(f.severity, Severity::Blocker));
                    if !waived_findings.is_empty() && !surviving_blockers {
                        // All Blockers were waived — advance as Shipped.
                        advance_walker(
                            reporter,
                            new_evidence,
                            inherited_run_data,
                            *retry,
                            walk_config,
                            entry_node,
                            WalkFindings {
                                prior_round: prior_round_findings,
                                waived: waived_findings,
                            },
                        )
                    } else {
                        Ok(rewind_to_entry(
                            *retry,
                            entry_node,
                            &effective_findings,
                            prior_round_findings,
                            waived_findings,
                        ))
                    }
                }
                EventVerdict::Escalated => Ok(BriefState::Failed {
                    reason: Reason::AcceptanceFailed {
                        detail: format!("{} escalated", reporter.0),
                    },
                }),
                EventVerdict::Rejected => Ok(BriefState::Failed {
                    reason: Reason::AcceptanceFailed {
                        detail: format!("{} rejected", reporter.0),
                    },
                }),
            }
        }

        // ---- Walking + CoderStarted (rework re-spawn at entry node) ----
        (
            BriefState::Walking {
                retry,
                prior_round_findings,
                waived_findings,
                ..
            },
            BriefEvent::CoderStarted {
                agent_id,
                role_name,
                ..
            },
        ) if role_name == &entry_node.0 => Ok(BriefState::Walking {
            node_id: entry_node.clone(),
            evidence: BTreeMap::new(),
            run_data: RunData::Coder {
                agent_id: agent_id.clone(),
            },
            retry: *retry,
            prior_round_findings: prior_round_findings.clone(),
            waived_findings: waived_findings.clone(),
        }),

        // ---- Walking + CiResult ----
        // CI watcher reports success/failure/pending. Success → terminal
        // Shipped; failed → rewind to entry (or RetryExhausted);
        // pending → stay. We accept any run_data shape — when PrTracking
        // is plumbed end-to-end (B7 follow-up), the run_data carries
        // the head_sha and the daemon's rebase plumbing uses it; until
        // then we ignore the run_data variant on the CiResult arm.
        (
            BriefState::Walking {
                retry,
                waived_findings,
                ..
            },
            BriefEvent::CiResult { state: ci, .. },
        ) => match ci {
            CiState::Success => Ok(BriefState::Shipped),
            CiState::Failed => {
                let waived = waived_findings.clone();
                Ok(increment_or_fail(*retry, |next| BriefState::Walking {
                    node_id: entry_node.clone(),
                    evidence: BTreeMap::new(),
                    run_data: RunData::None,
                    retry: next,
                    prior_round_findings: vec![],
                    waived_findings: waived,
                }))
            }
            CiState::Pending => Ok(state.clone()),
        },

        // ---- Walking + RebaseStarted (no state change) ----
        (BriefState::Walking { .. }, BriefEvent::RebaseStarted) => Ok(state.clone()),

        // ---- Walking + Rebased: update head_sha when run_data carries
        // PrTracking; otherwise no-op stay.
        (
            BriefState::Walking {
                node_id,
                evidence,
                run_data:
                    RunData::PrTracking {
                        pr_number,
                        head_sha: _,
                    },
                retry,
                prior_round_findings,
                waived_findings,
            },
            BriefEvent::Rebased { new_head_sha },
        ) => Ok(BriefState::Walking {
            node_id: node_id.clone(),
            evidence: evidence.clone(),
            run_data: RunData::PrTracking {
                pr_number: *pr_number,
                head_sha: new_head_sha.clone(),
            },
            retry: *retry,
            prior_round_findings: prior_round_findings.clone(),
            waived_findings: waived_findings.clone(),
        }),
        (BriefState::Walking { .. }, BriefEvent::Rebased { .. }) => Ok(state.clone()),

        // ---- Failed + RetryRequested (operator-driven retry) ----
        (BriefState::Failed { .. }, BriefEvent::RetryRequested { .. }) => Ok(BriefState::Submitted),

        // ---- Everything else: not allowed in this state. ----
        _ => invalid(),
    }
}

/// Increment a `RetryBudget` and either build the proposed state with the
/// new budget, or short-circuit to `Failed{RetryExhausted}` when the
/// increment would breach `max`.
fn increment_or_fail(
    retry: RetryBudget,
    build: impl FnOnce(RetryBudget) -> BriefState,
) -> BriefState {
    let next = RetryBudget {
        attempt: retry.attempt.saturating_add(1),
        max: retry.max,
    };
    if next.attempt > next.max {
        BriefState::Failed {
            reason: Reason::RetryExhausted,
        }
    } else {
        build(next)
    }
}

/// The comparison key for INV-ConvergingRoundNoBump (`brief_retry_budget.md`).
/// For Mechanical findings with a named rule, uses `(file, rule)`.
/// For all other findings (Mechanical without rule, Model), uses `(file, message)`.
fn finding_key(f: &ReviewFinding) -> (Option<String>, String) {
    let discriminant = match &f.origin {
        FindingOrigin::Mechanical { rule: Some(r), .. } => r.clone(),
        _ => f.message.clone(),
    };
    (f.file.clone(), discriminant)
}

/// True iff the new findings are disjoint from prior-round Blockers —
/// no Blocker in `new_findings` matches any Blocker in `prior` by
/// `finding_key`. Returns `false` when `prior` has no Blockers (first
/// round or captain rework: no prior to diverge from, so treated as
/// non-converging to preserve the existing budget-bump semantics).
fn is_converging_round(new_findings: &[ReviewFinding], prior: &[ReviewFinding]) -> bool {
    let prior_keys: std::collections::HashSet<(Option<String>, String)> = prior
        .iter()
        .filter(|f| matches!(f.severity, Severity::Blocker))
        .map(finding_key)
        .collect();
    if prior_keys.is_empty() {
        return false;
    }
    !new_findings
        .iter()
        .filter(|f| matches!(f.severity, Severity::Blocker))
        .any(|f| prior_keys.contains(&finding_key(f)))
}

/// True iff `f` is a Blocker whose `finding_key` identity matches any finding
/// in `waived`. Non-Blocker findings are never waived.
/// (INV-DurableAccept, `brief_retry_budget.md`)
fn is_waived(f: &ReviewFinding, waived: &[ReviewFinding]) -> bool {
    if !matches!(f.severity, Severity::Blocker) {
        return false;
    }
    let key = finding_key(f);
    waived.iter().any(|w| finding_key(w) == key)
}

/// The full-reset rewind: re-enter the topology at `entry_node` with empty
/// evidence and no `run_data` so the whole sub-dag re-runs. Applies
/// INV-ConvergingRoundNoBump: when no Blocker in `new_findings` repeats a
/// Blocker from `prior` (by `finding_key` identity), the round is converging
/// and counts only against `MAXIMUM_ATTEMPT_CAP` without consuming the
/// topology `max`. Non-converging rounds call `increment_or_fail` unchanged.
/// `prior_round_findings` on the next state is set to the Blocker subset of
/// `new_findings` in both paths, for the next round's comparison.
/// `waived` is threaded through unchanged (brief-scoped per INV-DurableAccept).
fn rewind_to_entry(
    retry: RetryBudget,
    entry_node: &NodeId,
    new_findings: &[ReviewFinding],
    prior: &[ReviewFinding],
    waived: &[ReviewFinding],
) -> BriefState {
    let next_blockers: Vec<ReviewFinding> = new_findings
        .iter()
        .filter(|f| matches!(f.severity, Severity::Blocker))
        .cloned()
        .collect();
    if is_converging_round(new_findings, prior) {
        let next_attempt = retry.attempt.saturating_add(1);
        // INV-ConvergingRoundNoBump: converging rounds do NOT consume the
        // topology `max`; they count only against MAXIMUM_ATTEMPT_CAP, the
        // absolute backstop. REWORK_HARD_CAP binds non-converging rounds via
        // `increment_or_fail`; applying it here would terminate genuinely
        // converging work prematurely.
        if next_attempt > MAXIMUM_ATTEMPT_CAP {
            return BriefState::Failed {
                reason: Reason::RetryExhausted,
            };
        }
        BriefState::Walking {
            node_id: entry_node.clone(),
            evidence: BTreeMap::new(),
            run_data: RunData::None,
            retry: RetryBudget {
                attempt: next_attempt,
                max: retry.max,
            },
            prior_round_findings: next_blockers,
            waived_findings: waived.to_vec(),
        }
    } else {
        let waived_owned = waived.to_vec();
        increment_or_fail(retry, move |next| BriefState::Walking {
            node_id: entry_node.clone(),
            evidence: BTreeMap::new(),
            run_data: RunData::None,
            retry: next,
            prior_round_findings: next_blockers,
            waived_findings: waived_owned,
        })
    }
}

/// Budget-preserving rewind: re-enter the topology at `entry_node` with empty
/// evidence and no `run_data` so the whole sub-dag re-runs, but leaves
/// `RetryBudget` unchanged. A captain decide-rework is a deliberate operator
/// decision, not an auto-rework attempt, so it must not consume the
/// auto-rework budget and must not instant-fail a brief parked at
/// `attempt == max` (#1578, per `specs/concepts/brief_retry_budget.md ##
/// RetryBudget`). Resets `prior_round_findings` so the next round is not
/// compared against findings from before the operator intervention.
/// Threads `waived` through unchanged (brief-scoped per INV-DurableAccept).
fn rewind_to_entry_keep_budget(
    retry: RetryBudget,
    entry_node: &NodeId,
    waived: &[ReviewFinding],
) -> BriefState {
    BriefState::Walking {
        node_id: entry_node.clone(),
        evidence: BTreeMap::new(),
        run_data: RunData::None,
        retry,
        prior_round_findings: vec![],
        waived_findings: waived.to_vec(),
    }
}

/// Findings context bundled for `advance_walker` to stay within the
/// 7-argument limit while carrying both thread-through slices together
/// (INV-DurableAccept, `brief_retry_budget.md`).
struct WalkFindings<'a> {
    prior_round: &'a [ReviewFinding],
    waived: &'a [ReviewFinding],
}

/// Walker advance: called after `evidence[reporter] = verdict` was
/// recorded. For each downstream of `reporter` in the adjacency, check
/// whether that downstream's gate (expected_inbound + policy) is
/// satisfied by the new evidence. Advance to the first downstream
/// whose gate Passes; on Wait/Reject/Rework, apply the canonical
/// response without advancing.
///
/// `inherited_run_data` is the `run_data` payload the reporter's
/// `RoleDone` event carried (e.g. `Some(PrTracking{..})` from the
/// shipper). It is propagated to the next node's `Walking` state only
/// when the next node's `class` opts in (here we treat any non-None
/// inherited payload as opt-in; the runtime convention is that
/// shippers and shipper-like roles emit non-None payloads and only
/// PrTracking-consumer nodes should be downstream of them).
///
/// `prior_round_findings` is the Blocker subset from the prior rework
/// round, threaded through normal advances unchanged. On gate-based
/// `Decide::Rework` (where the reporter shipped but an accumulated gate
/// decided rework), it is reset to `vec![]` and the round is treated as
/// non-converging — explicit `ReworkNeeded/Failed` verdicts handled in
/// `rewind_to_entry` carry convergence semantics instead.
///
/// `waived_findings` is the INV-DurableAccept waiver set, threaded
/// through unchanged in all paths.
///
/// If the reporter has no downstreams in adjacency, the walk has
/// reached a sink — terminal `Shipped`.
fn advance_walker(
    reporter: &NodeId,
    new_evidence: BTreeMap<NodeId, EventVerdict>,
    inherited_run_data: RunData,
    retry: RetryBudget,
    walk_config: &WalkConfig,
    entry_node: &NodeId,
    wf: WalkFindings<'_>,
) -> Result<BriefState, Box<InvalidTransition>> {
    let downstreams: &[NodeId] = walk_config
        .adjacency
        .get(reporter)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    if downstreams.is_empty() {
        return Ok(BriefState::Shipped);
    }

    for d in downstreams {
        let Some(node_cfg) = walk_config.node_configs.get(d) else {
            continue;
        };
        let gate = GateConfig {
            expected_roles: node_cfg
                .expected_inbound
                .iter()
                .map(|n| n.0.clone())
                .collect(),
            policy: node_cfg.policy.clone(),
        };
        let received_for_d: BTreeMap<String, EventVerdict> = new_evidence
            .iter()
            .filter(|(k, _)| node_cfg.expected_inbound.contains(k))
            .map(|(k, v)| (k.0.clone(), *v))
            .collect();
        match decide(&received_for_d, &gate) {
            Decide::Pass => {
                let next_run_data = if matches!(inherited_run_data, RunData::PrTracking { .. }) {
                    inherited_run_data
                } else {
                    RunData::None
                };
                return Ok(BriefState::Walking {
                    node_id: d.clone(),
                    evidence: new_evidence,
                    run_data: next_run_data,
                    retry,
                    prior_round_findings: wf.prior_round.to_vec(),
                    waived_findings: wf.waived.to_vec(),
                });
            }
            Decide::Wait => continue,
            Decide::Rework { detail: _ } => {
                let waived_owned = wf.waived.to_vec();
                return Ok(increment_or_fail(retry, |next| BriefState::Walking {
                    node_id: entry_node.clone(),
                    evidence: BTreeMap::new(),
                    run_data: RunData::None,
                    retry: next,
                    prior_round_findings: vec![],
                    waived_findings: waived_owned,
                }));
            }
            Decide::Reject { detail } => {
                return Ok(BriefState::Failed {
                    reason: Reason::AcceptanceFailed { detail },
                });
            }
        }
    }

    // No downstream advanced — stay at reporter with the updated
    // evidence and inherited run_data so a future RoleDone for one of
    // reporter's siblings can complete the gate.
    Ok(BriefState::Walking {
        node_id: reporter.clone(),
        evidence: new_evidence,
        run_data: inherited_run_data,
        retry,
        prior_round_findings: wf.prior_round.to_vec(),
        waived_findings: wf.waived.to_vec(),
    })
}

/// Late-event fence: a `RoleDone` for `reporter` while the walker's
/// current position is `current` is a "late event" when `reporter` is
/// strictly upstream of `current` in the adjacency (i.e., the walker
/// has already moved past it). In that case `handle()` returns the
/// state unchanged and the lifecycle_driver logs a warn.
///
/// Implementation: reachability from `reporter` to `current` in the
/// adjacency-forward direction. If `current` is reachable from
/// `reporter` (and they're not equal), `reporter` is upstream → late.
fn is_late_event(reporter: &NodeId, current: &NodeId, walk_config: &WalkConfig) -> bool {
    if reporter == current {
        return false;
    }
    // BFS forward from reporter; if we reach current, reporter is upstream.
    let mut frontier: Vec<NodeId> = walk_config
        .adjacency
        .get(reporter)
        .cloned()
        .unwrap_or_default();
    let mut visited: std::collections::HashSet<NodeId> = std::collections::HashSet::new();
    while let Some(n) = frontier.pop() {
        if &n == current {
            return true;
        }
        if !visited.insert(n.clone()) {
            continue;
        }
        if let Some(adj) = walk_config.adjacency.get(&n) {
            frontier.extend(adj.iter().cloned());
        }
    }
    false
}

// ---------------------------------------------------------------------------
// Additive gate-policy precursor (#396a) — types + pure `decide()`.
//
// These items are introduced ahead of the #396 FSM evidence migration. Today
// `handle()` transitions on the first matching event for each phase, which
// silently drops the 2nd and 3rd reports when a topology fans out multiple
// ac-verifiers or reviewers — a correctness bug, not just observability. The
// migration in 396b will replace the serial first-event arms in `Verifying`
// and `Reviewing` with evidence-based gating: BriefState carries the
// `received` verdict multiset and the per-phase `GateConfig`, and `handle()`
// only advances when `decide()` returns `Pass`. This brief lands the new
// types and the pure decision function additively; nothing in `handle()` or
// `BriefState` changes here.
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

/// Pure gate-fan-in decision. Folds the multiset of role-name → verdict
/// reports collected so far against the gate's policy and expected role
/// list. No I/O, no async, no allocation beyond the returned `Decide`
/// value (the `detail` strings).
///
/// `received` keys are full role names (`NodeId.0` values);
/// values are the verdict that role reported. `gate.expected_roles`
/// enumerates which role names must appear in `received` for the gate
/// to be satisfied.
#[must_use]
pub fn decide(received: &BTreeMap<String, EventVerdict>, gate: &GateConfig) -> Decide {
    match &gate.policy {
        GatePolicy::AllMustPass => decide_all_must_pass(received, &gate.expected_roles),
        GatePolicy::FailFast => decide_fail_fast(received, &gate.expected_roles),
        GatePolicy::Majority { threshold_pct } => {
            decide_majority(received, &gate.expected_roles, *threshold_pct)
        }
    }
}

/// First-pass scan: returns the first hard-rejection verdict (Rejected or
/// Escalated) found among `received`, or `None` if none present.
fn check_hard_failures(received: &BTreeMap<String, EventVerdict>) -> Option<Decide> {
    for (role, verdict) in received {
        if matches!(verdict, EventVerdict::Rejected) {
            return Some(Decide::Reject {
                detail: format!("verifier {role} rejected"),
            });
        }
        if matches!(verdict, EventVerdict::Escalated) {
            return Some(Decide::Reject {
                detail: format!("verifier {role} escalated"),
            });
        }
    }
    None
}

/// Second-pass scan: returns the first soft-failure verdict (Failed or
/// ReworkNeeded) found among `received`, or `None` if none present.
fn check_soft_failures(received: &BTreeMap<String, EventVerdict>) -> Option<Decide> {
    for (role, verdict) in received {
        if matches!(verdict, EventVerdict::Failed) {
            return Some(Decide::Rework {
                detail: format!("verifier {role} failed"),
            });
        }
        if matches!(verdict, EventVerdict::ReworkNeeded) {
            return Some(Decide::Rework {
                detail: format!("verifier {role} requested rework"),
            });
        }
    }
    None
}

fn decide_all_must_pass(received: &BTreeMap<String, EventVerdict>, expected: &[String]) -> Decide {
    if let Some(d) = check_hard_failures(received) {
        return d;
    }
    if let Some(d) = check_soft_failures(received) {
        return d;
    }
    if expected.iter().all(|r| {
        received
            .get(r)
            .is_some_and(|v| matches!(v, EventVerdict::Shipped))
    }) {
        Decide::Pass
    } else {
        Decide::Wait
    }
}

fn decide_fail_fast(received: &BTreeMap<String, EventVerdict>, expected: &[String]) -> Decide {
    for (role, verdict) in received {
        match verdict {
            EventVerdict::Rejected => {
                return Decide::Reject {
                    detail: format!("verifier {role} rejected"),
                };
            }
            EventVerdict::Escalated => {
                return Decide::Reject {
                    detail: format!("verifier {role} escalated"),
                };
            }
            EventVerdict::Failed => {
                return Decide::Rework {
                    detail: format!("verifier {role} failed"),
                };
            }
            EventVerdict::ReworkNeeded => {
                return Decide::Rework {
                    detail: format!("verifier {role} requested rework"),
                };
            }
            EventVerdict::Shipped => {}
        }
    }
    if expected.iter().all(|r| {
        received
            .get(r)
            .is_some_and(|v| matches!(v, EventVerdict::Shipped))
    }) {
        Decide::Pass
    } else {
        Decide::Wait
    }
}

fn decide_majority(
    received: &BTreeMap<String, EventVerdict>,
    expected: &[String],
    threshold_pct: u32,
) -> Decide {
    let n: u32 = u32::try_from(expected.len()).unwrap_or(u32::MAX);
    let mut s: u32 = 0;
    let mut soft_fail: u32 = 0;
    let mut hard_fail: u32 = 0;
    for verdict in received.values() {
        match verdict {
            EventVerdict::Shipped => s += 1,
            EventVerdict::Failed | EventVerdict::ReworkNeeded => soft_fail += 1,
            EventVerdict::Rejected | EventVerdict::Escalated => hard_fail += 1,
        }
    }

    if hard_fail > 0 {
        return Decide::Reject {
            detail: format!("majority gate hard fail count {hard_fail}"),
        };
    }

    let threshold_total = u64::from(threshold_pct) * u64::from(n);
    if u64::from(s) * 100 >= threshold_total {
        return Decide::Pass;
    }

    let received_count: u32 = u32::try_from(received.len()).unwrap_or(u32::MAX);
    let unreported = n.saturating_sub(received_count);
    let max_possible = unreported.saturating_add(s);
    let all_reported = s.saturating_add(soft_fail) == n;

    if all_reported && soft_fail > 0 {
        return Decide::Rework {
            detail: format!("majority threshold {threshold_pct} not reached, soft fails present"),
        };
    }

    if u64::from(max_possible) * 100 < threshold_total {
        return Decide::Reject {
            detail: format!("majority threshold {threshold_pct} unreachable"),
        };
    }

    Decide::Wait
}
