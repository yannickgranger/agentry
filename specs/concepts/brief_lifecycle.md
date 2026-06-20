# Brief lifecycle

> Status: **ratified, post-#495-beta-b**. The phase-enum FSM has been
> collapsed to a generic topology walker. The pure FSM types live in
> `crates/orchestrator-types/src/lifecycle.rs`; the `handle` transition
> function and the `decide` gate fan-in live in the `orchestrator-fsm`
> crate (audit cluster 2 extraction). Daemon wiring, the
> projection on Redis streams, and the persisted state-stream substrate
> live alongside this spec in `specs/concepts/brief_state_stream.md`.

The bounded context that owns *the position of a brief inside its
end-to-end shipping pipeline*. A brief is a single record that travels
from submission, through whatever per-team topology the operator
dispatched it into, to one of two terminals. The lifecycle captures
only what is *observable about the brief itself* — the topology node
whose role most recently reported, the accumulated multiset of
sibling verdicts that drives gate decisions, the retry counter, the
per-node run-data payload (a coder's agent id while it runs, the
PR number/head SHA once a shipper produces one, a coder-flagged
disagreement payload when a brief is parked for captain decide).
Per-agent execution detail (token usage, transcript paths, watchdog
signals) is not part of this concept; it lives in the agent contract
and event streams.

The FSM is a pure transition table: `handle(state, event,
walk_config, entry_node) -> new_state`. Wall-clock time, persistence,
agent dispatch, and human notification are layered by the daemon
caller. Keeping the table free of I/O is what makes the entire flow
replayable: the same event log projected against the same starting
state, the same `WalkConfig`, and the same `entry_node` will always
produce the same sequence of `BriefStateRecord`s. The L.2 brief
introduces an `EventSource` and `StateProjector` that consume this
FSM.

Crate placement: the data types ride in `orchestrator-types` (the
shared kernel — every crate sees `BriefState`/`BriefEvent`); the
engine — `handle`, its crate-internal walker/rework helpers, and the
pure `decide` gate fan-in — rides in the dedicated `orchestrator-fsm`
crate, whose only dependency is `orchestrator-types` and whose only
production consumer is the daemon's lifecycle driver. This is the
operator-directed re-adjudication of the earlier types/engine
colocation (audit cluster 2): colocation was originally kept on the
argument that a transition tweak almost always reshapes a state or
event variant, so cleaving would not relieve dependents — but a
logic-only engine change under colocation recompiled every dependent
of the shared kernel, and the engine's test suite (the FSM property
tests) paid that cascade on every run. The split keeps the concept
whole at the spec level (this doc owns both halves) while bounding
an engine change's rebuild to `orchestrator-fsm` + the daemon. The
preserved property is purity — no I/O, no clock, no subprocess ever
enters the engine crate; the types crate stays free of *behavior*
and of volatile policy (lookup tables, classification maps —
`docs/rfc/RFC-role-classification-inversion.md`).

## BriefStateRecord

Persisted projection of one FSM step. Wraps a `BriefState` with the
`BriefId` it belongs to, the wall-clock `at` the daemon stamped when
the transition was processed, and two optional composition fields used
by planner-spawned children (`parent_brief_id`, `composition_role`)
to re-link a child brief to the parent it was authored under. The
projector writes one record per `handle` call; the dashboard streams
records and the resume path replays them in `at` order to rebuild the
in-memory state.

## BriefState

The position a brief occupies in the lifecycle. Sum type with **four**
variants: one entry state (`Submitted`), one workhorse non-terminal
state (`Walking`), and two terminals (`Shipped`, `Failed`).

`Walking` is the only non-terminal state after the collapse. It carries:

- `node_id: NodeId` — the role-name of the topology node whose most
  recent `RoleDone` shaped the current state. This doubles as the
  late-event fence reference: the lifecycle driver detects late
  events (a `RoleDone` for a node that is strictly upstream of
  `node_id` in the topology) by comparing the reporter to this field
  via `is_late_event`.
- `evidence: BTreeMap<NodeId, EventVerdict>` — the accumulated
  multiset of per-node verdicts across the entire walk. Every
  `RoleDone` folds its verdict into this map; `advance_walker`
  consults it on each step to decide whether each downstream node's
  gate (per `WalkConfig.node_configs[d]`) is satisfied by the
  evidence collected so far.
- `run_data: RunData` — the per-node variant payload. See `RunData`
  below for the variants and their lifetimes.
- `retry: RetryBudget` — the brief's retry counter. Rework-class
  outcomes (soft fails, CI failure) call `increment_or_fail` to
  bump `attempt` and either rebuild a fresh `Walking` at the entry
  node or short-circuit to `Failed{RetryExhausted}`.

`Shipped` and `Failed` are the two terminals. `Shipped` carries no
payload — every shipped brief is a shipped brief. `Failed` carries a
`Reason` so dashboards can render a typed badge per failure mode
without parsing prose.

The legacy phase-specific variants (`Authoring`, `Verifying`,
`Reviewing`, `Reworking`, `Shipping`, `Watching`, `Extension`,
`AwaitingCaptainDecision`) were deleted in beta-b. Phase names are
now metadata on the topology (the role-name itself), not enum
variants.

#### FSM transition flow

After the collapse the FSM is no longer a fixed phase chain. The
shape of the walk is whatever the brief's `WalkConfig` adjacency
declares. The illustrative `agentry-self-host-v0` happy path:

```
Submitted
  → Walking{coder, run_data: Coder}          (CoderStarted)
  → Walking{verifier_n, run_data: None}      (RoleDone Shipped from coder, AllMustPass on ac-verifier-*)
  → Walking{reviewer_n, run_data: None}      (RoleDone Shipped from each ac-verifier, gate Pass)
  → Walking{shipper, run_data: PrTracking}   (RoleDone Shipped from reviewer-*, gate Pass — shipper's RoleDone carries PrTracking)
  → Walking{ci-watcher, run_data: PrTracking}(advance_walker forwards PrTracking)
  → Shipped                                  (CiResult Success)
```

`Walking{ci-watcher}` is a self-loop on `CiResult Pending`.
`Walking{ci-watcher} + CiResult Failed` rewinds to the entry coder
node and bumps `retry` (or short-circuits to `RetryExhausted`).
`Walking{coder, run_data: Coder} + CoderDoneNoOp` short-circuits
straight to terminal `Shipped`.

The "phases" the legacy FSM hard-coded (`Authoring`, `Verifying`,
`Reviewing`, `Shipping`, `Watching`) survive only as role-name
prefixes inside `WalkConfig.node_configs` keys. A topology that
declares no `verifier-*` role simply has no verifier nodes in its
adjacency, and the walker advances coder → reviewer directly.

#### Operational invariants

- INV-brief_lifecycle-no-silent-fsm-drops: FSM rejects no events silently. The lifecycle driver translates
  `InvalidTransition` into `BriefState::Failed { reason: DaemonError }`
  instead of WARN-and-skip. WHY: silent drops were the root cause of
  #396 — the 2nd and 3rd reports of an ensemble verifier were lost
  when the FSM model assumed serial transitions but the runtime fanned
  out roles in parallel. The structural fence is: every (state, event)
  pair either transitions or fails the brief; there is no third path.
  [prose-only: runtime contract — `lifecycle_driver::handle` translates every `InvalidTransition` (raised by the FSM `handle` fn in the `orchestrator-fsm` crate) into `BriefState::Failed { reason: DaemonError }`; behavioural coverage in `crates/orchestrator-runtime/tests/lifecycle*.rs`; retire-when: cfdb-translator-site-tracking — when cfdb can express "this fn call site converts variant X into variant Y", convert to a cypher rule asserting the InvalidTransition→Failed translation exists at every driver invocation site]

- INV-brief_lifecycle-late-event-no-op-warn: **Late-event fence.** A `RoleDone` for a node that is strictly
  upstream of the walker's current `node_id` (in the
  `WalkConfig.adjacency` forward direction) is a "late event". The
  FSM returns the state unchanged on these; the lifecycle driver
  detects the no-op transition via `is_late_event` and emits a
  `tracing::warn` rather than propagating an `InvalidTransition`.
  Replaces the legacy "first matching event wins" silent-drop
  behaviour with explicit observability.
  [prose-only: control-flow presence on `lifecycle_driver::is_late_event` + the `tracing::warn` emit at the call site; behavioural coverage in `crates/orchestrator-runtime/tests/groups/lifecycle_fsm/lifecycle_no_op_short_circuit.rs`; retire-when: B2-verb-anchoring (#1145) — when graph-specs can anchor `## LateEventFence` H2 to `pub fn lifecycle_driver::is_late_event`, the verb-anchoring equivalence (#1145) becomes the permanent fence]

- INV-brief_lifecycle-derived-entry-node: **Topology root is derived, not configured.** The unique
  entry-vertex `NodeId` is computed once by
  `lifecycle_driver::derive_entry_node` from `WalkConfig` at
  dispatch/reattach time and threaded into every `handle()` call.
  Topologies with zero or multiple roots fail the brief with
  `Reason::TopologyInvalid` — there is no "first node by hash order"
  fallback.
  [prose-only: convention — `lifecycle_driver::derive_entry_node` is the sole canonical constructor today; behavioural coverage in the all-topology-shapes contract test (`crates/orchestrator-runtime/tests/groups/lifecycle_fsm/fsm_entry_all_topologies.rs`); retire-when: tier0-entry-node-newtype-lands — a Slice 1d Rust refactor introducing a `pub struct EntryNodeId(NodeId)` newtype constructible only by `derive_entry_node` makes the invariant structurally unrepresentable and retires this waiver]

- INV-brief_lifecycle-single-walker: **One brief, at most one walker.** A brief whose persisted
  `:state` is non-terminal `Walking` with a live walk MUST NOT acquire a
  second concurrent driver. Walk entry asserts ownership through an
  atomic, Redis-side claim (acquired at walk start, released at
  terminal) — not an in-process check, because duplicate-delivery
  defects arrive path-agnostically (intake re-delivery, barrier races,
  future resume paths). A refused second walk leaves a structured trace
  event naming the refused path and leaves the live walk untouched.
  WHY: brf_work_1863_frame_anchor_existence_v1 — a duplicate walk
  started from the graph root (`attempt=1`, empty evidence) mid-flight,
  interleaved its state records with the live walk, and its
  non-idempotent ship leg verdicted a healthy, converged,
  subsequently-merged brief `acceptance_failed` (#1920; RCA
  `docs/rca/brf_work_1863_frame_anchor_existence.md`).
  [prose-only: pre-implementation — realizing slice is #1920; behavioural coverage lands with it (concurrent walk attempt → exactly one driver proceeds, state_log never interleaves two attempt-streams); retire-when: the claim type lands and graph-specs anchors its heading]

- INV-brief_lifecycle-terminal-reaps-agents: **Terminal verdict tears down live agents.** When a brief
  transitions to a terminal (`Shipped` or `Failed`), every still-live
  agent container spawned for that brief is reaped (or, at minimum,
  fenced from acting on shared forge/state surfaces). An agent acting
  after its brief's terminal produces a record that contradicts
  reality. WHY: in the same #1920 incident the live rail's ci-watcher
  — orphaned when the duplicate walk's 409 verdicted the brief
  `Failed` — kept polling post-terminal and merged PR #1897: the
  recorded verdict said Failed while the forge said merged (#1898,
  rescoped).
  [prose-only: realizing slice #1898b — `lifecycle_driver::projector_task` calls `ReaperSink::kill_containers` after every terminal transition (Ok and Err paths); behavioural coverage in `crates/orchestrator-runtime/tests/groups/lifecycle_fsm/terminal_reap.rs` (no sleeps, no polls); retire-when: the reap call site is cfdb-expressible at every terminal-transition arm]

- INV-brief_lifecycle-empty-downstream-sink: **Empty-downstream sink.** A node with no entries in
  `WalkConfig.adjacency` is a terminal sink: when a `RoleDone` for
  it folds into `evidence` and `advance_walker` finds no
  downstreams, the brief transitions to terminal `Shipped`. This
  replaces the per-phase auto-skip that the legacy FSM used to
  bridge leaner topologies (e.g. `agentry-bugfix-v0` with no
  verifier); now leaner topologies just have fewer DAG nodes, and
  the walker reaches the sink correctly without any phase-enum-
  specific short-circuit.
  [prose-only: control-flow presence on `advance_walker`'s empty-adjacency branch; behavioural coverage in the all-topology-shapes contract test (`crates/orchestrator-runtime/tests/groups/lifecycle_fsm/fsm_entry_all_topologies.rs`); retire-when: cfdb-control-flow-arm-counting — when cfdb can count match-arm presence ("the empty-vec → terminal-Shipped arm exists in advance_walker"), promote to a cypher rule]

## RunData

Per-node run-data carried by `BriefState::Walking` and (optionally)
by `BriefEvent::RoleDone`. Five variants tagged `kind` + snake_case:

- `none` — stateless node (verifier, reviewer, ci-watcher mid-poll).
- `coder { agent_id }` — coder container is alive at the current
  node. Set on `Submitted + CoderStarted` (entry to `Walking`) and
  on rework re-spawn (`Walking + CoderStarted` at the entry node).
- `pr_tracking { pr_number, head_sha }` — set by the shipper's
  `RoleDone` payload; the walker propagates it forward across the
  ci-watcher node so rebase plumbing can update `head_sha` via
  `Rebased { new_head_sha }`.
- `operator_decision { disagreements }` — coder reported a
  deliberate disagreement (`self_review_disagreed`) and the brief
  is parked waiting for one of the three captain decisions:
  `CaptainAccepted` (ship the disagreed form), `CaptainRejected`
  (fail the brief), or `CaptainRework` (re-run the coder with
  corrective directives). This is the post-collapse home of what the
  legacy FSM called the `AwaitingCaptainDecision` BriefState variant
  — it's a RunData discriminant now, not a top-level state.
- `extension { data: serde_json::Value }` — free-form JSON escape
  hatch for downstream-extension nodes. `Eq` is intentionally not
  derived on `RunData` because the `Extension` variant carries
  `serde_json::Value`, which blocks structural equality.

Helper accessors on `RunData` (`agent_id`, `pr_number`, `head_sha`,
`disagreements`) yield `Option<&T>` for the relevant variant so call
sites stay type-safe without matching exhaustively.

- depends on: DisagreementSummary

#### F6 autonomous resolution (auto-accept RETIRED — #1388)

The original F6 design synthesized a `CaptainAccepted` (accept-all
policy v0) whenever an autonomous brief parked at
`Walking{run_data: OperatorDecision{..}}`, so no human was in the
loop. **That synthesis was removed in #1388 and the code is the
ground truth this section now records:**

- A `CoderDisagreed` park on an `EscalationMode::Autonomous` brief
  parks **exactly like a supervised one** — the daemon emits a
  warn-level record ("autonomous brief parked on coder disagreement —
  auto-accept disabled (#1388)") and waits for `captain decide
  accept | reject | rework`.
- WHY the accept-all policy was retired: an auto-blessed
  disagreement is a decision nobody made — the park exists so a
  captain adjudicates the tension, and rubber-stamping it
  structurally launders tensions instead of deciding them (the same
  rationale as `agent_contract.md #### Two-lane disagreement
  resolution` lane 2: the park queue is pure judgment).
- The autonomous path forward is NOT a revived auto-accept: when the
  embedded Commandant role lands (#612), the park escalates to the
  in-fleet captain tier for an actual decision; until then the
  operator decides via the captain CLI or dashboard.
- `EscalationMode::Supervised` and `EscalationMode::Manual` semantics
  are unchanged.

## BriefEvent

The discrete inputs the FSM accepts. Tagged `kind` + snake_case.
Each variant carries the minimal data needed to compute the next
state.

The events split into three groups:

**Specialised events** that the FSM still routes through dedicated
arms in `handle()`:

- `CoderStarted { agent_id, role_name, started_at }` — coder
  container spawned. From `Submitted` it transitions the brief into
  `Walking` at the entry node (`NodeId(role_name)`) with
  `RunData::Coder { agent_id }`; from `Walking` at the entry node
  it is the rework re-spawn (reset evidence + run_data, preserve
  retry).
- `RoleStarted { agent_id, role_name, started_at }` — a non-coder
  topology entry node spawned. From `Submitted` it transitions the
  brief into `Walking` at the entry node (`NodeId(role_name)`) with
  `RunData::None`. The spawn-side symmetry of the generic `RoleDone`;
  emitted by the translator only for a non-coder entry node (a coder
  entry node still emits `CoderStarted`).
- `CoderDoneNoOp { reason }` — coder reported terminal `Shipped`
  but produced no diff against base (acceptance passed against work
  already on the base branch). Short-circuits `Walking{coder} →
  Shipped`, bypassing every downstream node. Only legal at the
  entry coder node.
- `CoderDisagreed { disagreements }` — coder's self-review found
  unapplied verbs but every miss carries `applied_form` +
  `rationale` (deliberate disagreement, not failure). Flips the
  coder's `Walking{run_data: Coder{..}}` to
  `Walking{run_data: OperatorDecision{disagreements}}`; `node_id`,
  `evidence`, and `retry` are preserved. The brief is parked until
  `CaptainAccepted` / `CaptainRejected` fires.
- `CiResult { state: CiState, head_sha }` — CI watcher reports
  success / failure / pending. Routed through its own arm in
  `handle()` because the rebase/CI loop has a distinct retry
  policy (failure rewinds to the entry node and bumps `retry`;
  pending stays).
- `RebaseStarted` — no-op stay (observability marker for the
  state log).
- `Rebased { new_head_sha }` — when the current `run_data` is
  `PrTracking`, updates `head_sha`; otherwise no-op.
- `CaptainAccepted` — operator endorses the disagreed-form output.
  Treats the coder's contribution as `EventVerdict::Shipped` in
  `evidence` and calls `advance_walker` so the brief continues
  downstream as if the coder had shipped normally.
- `CaptainRejected { reason }` — operator rejects. Fails the brief
  with `Reason::CaptainRejectedDisagreement { reason }`.
- `PreflightSmellDetected { smell_id, criterion, baseline }` —
  preflight-criterion-agentry detected a blocking smell heuristic
  on the brief's `success_criteria`. Only legal at the entry coder
  node; fails the brief with `Reason::PreflightSmell`.

**Universal events** that are handled at the top of `handle()`
against every non-terminal state:

- `AbortRequested { actor, message }` — fails the brief with
  `Reason::AbortRequested { actor, message }` from any non-terminal
  state.
- `BudgetExhausted` — fails the brief with
  `Reason::BudgetExhausted` from any non-terminal state. Emitted
  by the wall-clock reaper (token / wall-clock caps). The
  FSM-internal retry exhaustion does not use this event — the rework
  transitions short-circuit directly to `Failed{RetryExhausted}`.

**The generic per-node completion event**:

- `RoleDone { node_id, verdict, findings, run_data }` — the single
  generic role-completion event after the collapse. The translator
  emits this for every `EventKind::Done` regardless of role family
  (coder, ac-verifier, reviewer, shipper, ci-watcher). Carries the
  reporter node id, its verdict, any review findings the role
  produced, and an optional `RunData` payload. The shipper's emit
  carries `Some(RunData::PrTracking { pr_number, head_sha })` so
  the walker's next state (the ci-watcher node) inherits PR
  identifiers; other roles emit `run_data: None`.

The coder's `self_review_disagreed` cause path now flows through
`CoderDisagreed → Walking { run_data: OperatorDecision }`. Pre-collapse
this routed through `Authoring → AwaitingCaptainDecision`.

`RetryRequested { actor, reason }` is handled on the terminal
`Failed` state and transitions back to `Submitted` (operator-driven
retry of a failed brief, re-running the whole walk).

#### Role-name → kind mapping

The spawner emits the full role name on each agent's spawn event
(`role_name: "coder-claude-agentry"`, `"shipper-agentry"`, …). The
translator's `role_by_agent` memo must store the SHORT kind that the
`Done`-branch match arms compare against — otherwise the lookup
returns the full name, no arm fires, and the FSM never advances out
of the entry node. The mapping table:

| Spawned role-name shape           | Short kind     | Done-branch BriefEvent                              |
|-----------------------------------|----------------|-----------------------------------------------------|
| `coder-*`                         | `coder`        | `CoderStarted` (on spawn), `RoleDone` (on done)     |
| `ac-verifier-*`                   | `ac-verifier`  | `RoleDone`                                          |
| `verifier-*`                      | `verifier`     | `RoleDone`                                          |
| `reviewer-*`                      | `reviewer`     | `RoleDone { findings: [...] }`                      |
| `shipper-agentry` (exact)         | `shipper`      | `RoleDone { run_data: Some(PrTracking{..}) }`       |
| `ci-watcher-agentry` (exact)      | `ci-watcher`   | `CiResult { state: <verdict→CiState> }`             |
| `preflight-criterion-*`           | `preflight`    | (none — preflight emits its own typed BriefEvent)   |

CI-watcher verdict mapping: `EventVerdict::Shipped → CiState::Success`,
`EventVerdict::Failed → CiState::Failed`. `EventVerdict::ReworkNeeded`
is **cause-routed** (brf_work_1762_v4 RCA): with a stay cause
(`infra_ci`, `ci_runner_pending`, `ci_runner_unreachable` — the
non-code conclusions) it maps to `CiState::Pending`, keeping the brief
at the ci-watcher `Walking` node for the driver to respawn the watcher;
with no cause (the watcher's code-red CI verdict) it maps to
`CiState::Failed` — the budget-consuming rework rewind, the only
budget-consuming CI rework per `brief_retry_budget.md
INV-InfraBlockerNoBump`. `Escalated` and `Rejected` keep the `Pending`
fallback. The pre-fix unconditional `ReworkNeeded → Pending` mapping
was a black hole: `Walking + CiResult(Pending)` is an FSM no-op while
the driver counted the verdict as rework, so the `await_fsm_settled`
barrier waited on a `retry.attempt` bump that never came and the brief
died as an opaque `fsm_settled barrier timeout`. The loop-side
counterpart of this routing is `outcome.md ## ReworkRoute` — the two
sides MUST stay in agreement.

The `RoleDone { findings: [...] }` in the reviewer row is realized by
per-agent accumulation in the translator: every `EventKind::Finding`
an agent emits between its spawn and its `Done` is accumulated and
attached to that agent's `RoleDone` on the rewind verdicts
(`ReworkNeeded` / `Failed`) — on every other verdict the `RoleDone`
stays lean and the findings remain informational trace data (the same
attach rule as the spawner's loop-side `Verdict`). The accumulation
drains on `Done`, so a respawned agent's next round starts fresh.
These attached findings are what the FSM's rewind transition carries
into `prior_round_findings` — the comparison substrate for
`brief_retry_budget.md INV-ConvergingRoundNoBump`; without the
attachment that invariant is unreachable (every round compares
against an empty prior and consumes the topology budget).

Unrecognised role names are NOT memoized — the `Done` lookup falls
through to the catch-all (no `BriefEvent` emitted), preserving the
"unknown role is invisible" invariant rather than silently
mis-classifying a future role family.

#### Entry-transition invariant

The "unknown role is invisible" rule above holds for **non-entry**
nodes only: downstream spawns emit no `BriefEvent` and the walker
advances on each node's `RoleDone`. The **entry node is different** —
it MUST emit an entry event on spawn, or the brief never leaves
`Submitted`.

Before this slice the only entry event was `CoderStarted`, emitted
only for `coder-*` roles. A topology whose entry node is not a coder
(e.g. `agentry-self-dream-v0`, sole node `post-mortem-clusterer-agentry`,
`message_graph: []`) emitted nothing on spawn, stranded in `Submitted`,
and its first `RoleDone` was rejected as `InvalidTransition` ->
`DaemonError`. That was the root of every `brf_dream_*` terminal-Fail.

- **L-1 (entry event).** Every brief leaves `Submitted` via exactly
  one entry event before any `RoleDone`: `CoderStarted` for a
  coder-family entry node, `RoleStarted { agent_id, role_name,
  started_at }` for any other entry node. A `RoleDone` received in
  `Submitted` is always `InvalidTransition`. **WHY:** `Walking.node_id`
  is set only by the entry transition; without it the walk has no
  origin and every subsequent event is invalid.
- **L-2 (topology-gated, role-kind-free FSM).** The translator selects
  which entry event to emit by **entry-node identity** (the spawned
  `NodeId` is the topology's derived `entry_node` / first spawn), NOT
  by `role_kind == "coder"`. It picks the variant by role kind —
  `CoderStarted` (-> `RunData::Coder { agent_id }`) for a coder entry,
  `RoleStarted` (-> `RunData::None`) otherwise — but the FSM's
  `Submitted` arms stay free of any `role_kind` call. **WHY:** gating
  the entry signal on a role family is an OCP violation (each new
  entry-capable role family would edit the translator); and a
  `role_kind` call inside the pure FSM re-introduces the
  coder/non-coder split at the type layer. `RunData::Coder` stays
  coder-only so the `CoderDisagreed` / `CoderDoneNoOp` /
  `PreflightSmellDetected` guards never misapply to a non-coder entry.

> See `docs/context-map.md` § Brief Lifecycle → Dreaming for the cross-context relationship of this concept (extracted 2026-05-23).

## Reason

Why a brief landed in `BriefState::Failed`. Tagged enum (discriminator
`kind`). Variants:

- `BudgetExhausted` — the daemon raised `BudgetExhausted` from a
  token / wall-clock cap (the reaper's terminal). Distinct from
  `RetryExhausted`; see `brief_retry_budget.md` for why the two
  limiters carry distinct reasons.
- `RetryExhausted` — the FSM's retry counter exceeded
  `RetryBudget.max` (non-converging rework repeat) or the
  `MAXIMUM_ATTEMPT_CAP` backstop (converging rounds). Internal to
  the rework transitions; never produced by the reaper.
- `AbortRequested { actor, message }` — a human or supervising
  agent issued an abort.
- `AcceptanceFailed { detail }` — a gate (per `WalkConfig` per-node
  `policy`) returned a non-rework hard failure verdict
  (`Rejected` / `Escalated`). Details carry the reporting node and
  the verdict family.
- `PreflightSmell` — `preflight-criterion-agentry`'s smell
  heuristics fired on the brief's `success_criteria`; see below.
- `DaemonError { detail }` — an internal substrate failure. The
  lifecycle driver also synthesises this on `InvalidTransition`
  (every (state, event) pair either transitions or fails the brief
  — silent drops are forbidden).
- `IntakeRejected { kind }` — the daemon rejected the brief at
  pre-mint intake (TargetRepo parse failure or allowlist denial).
  The brief never enters the FSM; this variant exists so the
  terminal `:state` record can be written from the intake-reject
  path, making cleanup and orphan-detection treat intake-reject
  uniformly with FSM-terminal failures. `kind` carries the
  `IntakeError` discriminant string (e.g. `"MissingTargetRepo"`,
  `"OwnerNotAllowed"`).
- `DaemonRestartedDuringExecution` — the daemon's boot-time resume
  scan found a brief in a non-terminal `:state` whose container is
  gone (or whose reattach setup failed).
- `ContainerSHAStaleness { daemon_sha, runner_sha }` — the daemon's
  spawn-time pre-check found the role-runner binary's embedded SHA
  (`runner_sha`) differs from the daemon's build-provenance marker
  (`daemon_sha`, the `MARKER_KEY` in
  `orchestrator_types::build_provenance`). The brief is failed
  pre-spawn before any work runs; the operator action is to rebuild
  the runner binary via `just <name>-runner-binary` so the container
  ships with the matching SHA.
- `CaptainRejectedDisagreement { reason }` — captain explicitly
  rejected a coder-flagged disagreement via `captain decide reject`.
  The reason carries the captain's prose explanation.
- `TopologyInvalid { detail }` — **NEW in beta-b.** Fires when
  `lifecycle_driver::derive_entry_node` cannot identify a unique
  topology root (zero or more than one node has empty
  `expected_inbound`). A topology-data bug — the brief fails with
  this so the operator fixes the topology rather than the daemon
  silently routing through an arbitrary node.

`PreflightSmell` fires when preflight-criterion-agentry detects that
the operator-authored `success_criteria` matches one of the blocking
smell heuristics (a count-zero `wc -l` filter against a baseline >100;
a literal `grep -v 'mod tests'` filter that does not exclude
`#[cfg(test)]` scopes — see the runner for the current rule set). It
is distinct from `AcceptanceFailed` along an authoring-vs-execution
axis: `AcceptanceFailed` means the work itself missed the bar
(coder/ac-verifier/reviewer rejected the diff); `PreflightSmell`
means the bar itself is malformed before any work runs. Per the
brief-84b grill-me transcript (Q4), there is no operator-override
mechanism — the smell heuristics ARE the contract, and refining them
is a code-level PR against the runner. The operator's response is to
rewrite the criterion to be more specific (e.g. swap `wc -l` for a
Rust-aware tool like `ra-query` or `cfdb`) and resubmit. Smell details
(which smell-id fired, criterion text, baseline value) ride in the
`BriefEvent::PreflightSmellDetected` payload that triggers the
transition; the variant itself carries no payload so dashboards
surface a typed badge per smell-class without re-parsing prose.

## GatePolicy

The rule applied at a node fan-in to fold a multiset of inbound
verdicts into a single `Decide` outcome. Three variants:

- `AllMustPass` — every entry in `expected_roles` must report
  `Shipped`; any other verdict triggers `Rework` (soft fails:
  `Failed` / `ReworkNeeded`) or `Reject` (hard fails: `Rejected` /
  `Escalated`).
- `FailFast` — same short-circuit verdicts but evaluated as
  evidence arrives, without waiting for siblings; the first
  non-`Shipped` verdict transitions the brief immediately.
- `Majority { threshold_pct }` — the `Shipped` count must reach
  the threshold percentage of expected roles to `Pass`; soft fails
  after the threshold is unreachable trigger `Rework`; hard fails
  always `Reject`.

## GateConfig

Pairs a `GatePolicy` with the list of full role-names the gate waits on.
`expected_roles` enumerates the full role-name strings (the `.0` of each
`NodeId` in the per-node `expected_inbound`) — not the short role-kind —
that must appear in the evidence multiset for the gate to reach a
terminal `Pass` outcome. The shape is generic —
`agentry-self-host-v0`'s verifier fan-in carries three `ac-verifier-*`
names, but `GateConfig` accepts any list. Constructed on the fly by
`advance_walker` from each downstream node's `NodeConfig`, which
projects the per-node `expected_inbound: Vec<NodeId>` into
`expected_roles: Vec<String>` by taking each `NodeId.0` verbatim.

- depends on: GatePolicy

## Decide

The return value of the pure `decide` function that folds a node's
collected verdicts against its `GateConfig`. Four variants: `Wait`
(collect more evidence), `Pass` (gate satisfied — advance to this
downstream), `Rework { detail }` (soft failure — rewind to the
entry node and bump retry), `Reject { detail }` (hard failure —
fail the brief with `Reason::AcceptanceFailed`). `Decide` is a
transient return value; it is not persisted, not serialized, and
does not appear in `BriefStateRecord`.

## CiState

The CI status carried by a `BriefEvent::CiResult`. Three variants —
`Pending`, `Success`, `Failed` — matching the gitea poller's coarse
view. `Success` transitions a `Walking` brief to terminal `Shipped`;
`Failed` rewinds to the entry node and bumps `retry` (or
short-circuits to `RetryExhausted` when the bump would breach the
cap); `Pending` is a no-op that keeps the brief at its current
`Walking` state so the projector still records the poll for
observability.

## NodeConfig

Per-node walker config carrying the node's `NodeClass`, the
deduplicated upstream `NodeId`s that must report before the node is
considered ready (`expected_inbound`), and the `GatePolicy` used to
fold inbound verdicts. Loaded-bearing post-collapse: the walker reads
this on every advance step to construct the per-node `GateConfig`
fed to `decide()`.

- depends on: NodeClass
- depends on: NodeId
- depends on: GatePolicy

## WalkConfig

Adjacency map plus per-node configs for the lifecycle DAG walker.
Built from `TeamTopology` by the runtime helper `build_walk_config`
(in `crates/orchestrator-runtime/src/lifecycle_driver.rs`), which
groups `MessageEdge`s by `from` to populate adjacency and walks
`team.roles` cross-referenced against `team.node_classes` to populate
`node_configs`. The per-edge `GatePolicy` (`MessageEdge.gate_policy`)
overrides the default `AllMustPass` when the topology declares one.

Load-bearing post-collapse: every `handle()` call consumes a
`&WalkConfig`. The projector builds it once per brief at dispatch
(or reattach) time and threads it on every step.

`derive_entry_node(walk_config) -> Result<NodeId, Reason>` computes
the topology root — the unique node whose `expected_inbound` is
empty. Zero roots or more than one are surfaced as
`Reason::TopologyInvalid` so the brief fails cleanly rather than
routing through an arbitrary node.

- depends on: NodeId
- depends on: NodeConfig

## InvalidTransition

Returned by `handle` when an event is not legal in the current state.
Carries an owned snapshot of both the offending state and the event
that triggered the rejection so the daemon can log the pair without
re-borrowing the originals. Marked `Clone + PartialEq` so tests can
compare the rejection shape and the daemon can attach the value to a
trace event. Boxed at the `Result` boundary because `BriefState +
BriefEvent` cross clippy's `result_large_err` threshold.

## BriefInventory

Read port for the wall-clock reaper. Yields every in-flight brief's
latest `BriefStateRecord` plus that brief's declared
`budget.max_wall_seconds`. Production scans `agentry:brief:*:state`;
tests inject deterministic fixtures. Decoupled from the
`StateProjector` write port so the reaper does not need a per-brief
projector instance to enumerate orphans. An async read port; every
method is fallible against the event-source error type. The contract:

- **`list_state_records`** — enumerate the latest persisted
  `BriefStateRecord` for every in-flight brief (production: a scan of
  `agentry:brief:*:state`). The reaper's primary sweep input.
- **`read_max_wall_seconds`** — given a `BriefId`, read that brief's
  declared `budget.max_wall_seconds`; yields nothing when the brief
  carries no declared budget (the daemon-level fallback then applies).
- **`last_trace_event_age`** — given a `BriefId` and the current time,
  the seconds elapsed since the brief's most recent trace event;
  yields nothing when no trace event is observable. The stale-trace
  sweep's freshness signal.
- **`body_age_seconds`** — given a `BriefId` and the current time, the
  age in seconds of the brief's `:body` key; yields nothing when no
  body is observable. The fallback age signal for a brief whose state
  was never projected.
- **`list_no_state_orphan_ids`** — enumerate the `BriefId`s that have a
  `:body` but no `:state` projection (the no-state-orphan candidates).
- **`observed_no_state_age`** — given a `BriefId` and the current time,
  the age the no-state-orphan sweep gates on. Has a default that
  returns `last_trace_event_age` when present, else falls back to
  `body_age_seconds`; the production adapter overrides it (see below).
- **`throttled_seconds`** — given a `BriefId` and a `since`/`now`
  window, the seconds the brief spent throttled within that window (the
  throughput-throttle discount input). Has a default that returns zero
  (no discount), so a double that does not model throttling leaves the
  predicate at today's contention-blind behaviour.
- **`verdict_emitted`** — given a `BriefId`, whether a verdict has
  already been recorded for the brief. Has a default that returns
  false.
- **`container_liveness`** — given a coder `agent_id`, probe the backing
  container and yield a `ContainerLiveness` (`Alive` / `Gone` /
  `Uncertain`) rather than a bare boolean. Has a default that returns
  `Alive`, keeping test doubles that do not model containers out of the
  container-orphan sweep; only the production adapter overrides.

`observed_no_state_age` is the clock the no-state-orphan sweep gates on
(#1964). The production `RedisInventory` `SET NX`es a server-side
first-seen stamp at `agentry:brief:{id}:reaper_first_seen` on first
sighting of a `:body` without `:state` and ages from that stamp, so the
clock starts at zero when the reaper itself first observes the orphan.
Neither a client-supplied `submitted_at` (forged-by-default — a brief
drafted an hour before submission was born "81 minutes old" and reaped
28 seconds after submit) nor a stale inherited trace stream can age a
body the reaper has not actually watched sit unstated for the full
threshold window. The trait default preserves the pre-#1964 signals
(trace age, else body age) so test doubles that model those continue to
exercise the sweep; only the production adapter overrides. The stamp is
part of the brief's residual key-set and dies with the orphan it aged.

`container_liveness` probes the container backing a coder `agent_id` and
returns a `ContainerLiveness` — `Alive`, `Gone`, or `Uncertain` — rather
than a bare `bool`. The production `RedisInventory` shells `podman ps
--filter name=<container>` and classifies the result with
`ContainerLiveness::from_ps_probe(spawned, exit_success, listed)`: a clean
exit listing the container is `Alive`, a clean exit listing nothing is
`Gone`, and a spawn failure or non-zero exit is `Uncertain`. The reaper may
reap ONLY on `Gone` (`ContainerLiveness::reapable`); `Uncertain` fails
closed to "do not reap". This is the deliberate inverse of the boot-time
reattach probe (`daemon_resume::container_alive`), which fails open to dead
so it never re-spawns a maybe-live container — sharing one `bool` helper
across the two opposite fail-safe directions was the #1559 split-brain that
SIGKILLed three live, under-budget coders. The default `Ok(Alive)` keeps
test doubles that do not model containers out of the container-orphan
sweep; only the production `RedisInventory` overrides it. See `#### Container-orphan probe`.

## ContainerLiveness

The reaper's verdict on a coder container's liveness, returned by
`BriefInventory::container_liveness`. A three-state enum — `Alive`, `Gone`,
`Uncertain` — rather than a bare `bool`, because the reaper SIGKILLs on
"gone" and an errored probe is absence of evidence, not evidence of absence.

`ContainerLiveness::from_ps_probe(spawned, exit_success, listed)` classifies
the raw signals of a running-set probe: a clean exit listing the container is
`Alive`, a clean exit listing nothing is `Gone`, and a spawn failure or
non-zero exit is `Uncertain`. `ContainerLiveness::reapable` returns true ONLY
for `Gone`, so `is_container_orphan` never fires on an `Uncertain` probe. The
`podman ps` invocation itself is the adapter's
(`spawner.md ## RunningCheck` / `check_container_running`, the port form is
`Executor::observe`), which returns
the raw `(spawned, exit_success, listed)` signals; `from_ps_probe` is the
daemon's fail-CLOSED CLASSIFICATION of them — execution detail lives only in
the adapter (RFC-orchestration-substrate §6), the daemon keeps the policy.

This is the structural fence for #1559: the reaper's container-orphan path
SIGKILLed three live, under-budget coders 5–8 min into a 1200 s budget
because the `bool`-returning boot-reattach probe it reused collapsed
`Uncertain` into "gone" under a host-load spike that was also timing out the
projector. The boot-reattach probe (`daemon_resume::container_alive`) keeps
its fail-open-to-dead `bool` — its safe default is "do not re-spawn a
maybe-live container" — and the reaper now owns a separate
`ContainerLiveness` probe with the opposite, fail-closed default. Two
consumers with opposite fail-safe directions must not share one `bool`.

## ReaperSink

Write port for the wall-clock reaper. An async write port whose
effects are the reaper's terminal actions on an orphaned brief:

- **`push_event`** — append a `BriefEvent` to the brief's trace stream
  (keyed by `BriefId`) so the per-brief lifecycle FSM driver picks it
  up and transitions. Fallible against the event-source error type;
  correctness-critical because it is what drives the FSM (the reaper's
  `BudgetExhausted` enters the FSM through this path).
- **`kill_containers`** — tear down the orphan's containers so it stops
  burning tokens. The `ps`-by-label + `kill` shape lives in the Execution
  adapter (`execution-podman`), reached through the injected `Executor` port —
  enumerate the brief's run set by its `agentry.brief={id}` label
  (`Executor::list_runs`) and `signal` each (`spawner.md ## RunSignal`,
  `Retire`) — rather than a crate-named free function
  (`RFC-orchestration-substrate §10` D-2; the reap surface moves out of
  `provisioning-podman` with the keystone). The port passes the pre-formed
  `agentry.brief={id}` label (single-sited in the spawner) and the daemon logs
  the brief-level result. Best-effort: infallible at the port (no error
  surfaced) — a missing container is a no-op, not a failure.
- **`delete_orphan_keys`** — remove the brief's residual Redis keys for
  the given `BriefId` (the no-state-orphan GC effect).
- **`terminate_orphan`** — write the terminal `:state` directly for the
  given `BriefId` and `Reason` (used by the container-orphan and
  stale-trace fire paths before the `BudgetExhausted` push). Has a
  default that is a no-op, so a double need not model direct terminal
  writes.

#### Wall-clock reaper transition

The daemon's wall-clock reaper closes the orphan-without-Failed class
documented in `docs/forensics/orphan_pattern.md` (Cases 2/3/4 — PRs
#374, #381, #382 from session 2026-05-04, where containers died
silently before emitting their terminal `Done` event).

Every 30 seconds the reaper sweep runs against every
`agentry:brief:{id}:state` record. For each non-terminal record (any
`BriefState` variant other than `Shipped` or `Failed`) whose `now() -
record.at` exceeds the brief's `budget.max_wall_seconds` (with a
30-minute daemon-level fallback when absent), the reaper pushes
`BriefEvent::BudgetExhausted` into the brief's trace stream and
best-effort `podman kill`s any container labeled
`agentry.brief={id}`. The push lands as
`EventKind::Event { payload }` carrying the serialised `BriefEvent`;
`RedisEventSource::next` translates it back to the typed event so the
FSM driver applies the existing universal-aborts arm of `handle()`,
which transitions the brief to `BriefState::Failed { reason:
BudgetExhausted }` from any non-terminal state.

Boundary semantics for the reaper's `is_orphan` predicate are strict
greater-than: a record exactly at the budget is NOT yet orphan (avoids
double-fire on a freshly-stamped boundary), one second over is.
Terminal states are never orphan regardless of elapsed time; clock
skew that places `record.at` in the future is also not-orphan.

#### Throttle-aware wall-clock accrual

The wall-clock ceiling prices *work*, but the pipeline pays in *token
throughput*, which is shared mutable state across concurrent agent
sessions (the provider's rolling usage window). Pricing wall-clock as
if throughput were constant produces contention-blind kills: the same
work costs 1× or 5× wall-clock depending on what else shares the
window (#1772; RCA `docs/rca/brf_work_1741b1_lane1_reviewer_transport.md`
— a converging pipeline that fits the ceiling with margin at nominal
throughput was reaped during a ~5× throughput collapse).

**Invariant (INV-brief_lifecycle-throttle-discount): a brief is never
reaped for wall-clock it spent throttled.** The `is_orphan` predicate
prices *effective* elapsed — wall elapsed minus the throttled seconds
observed on the brief's trace stream since `record.at` — against
`budget.max_wall_seconds`. Strict greater-than semantics are unchanged
and apply to the discounted value.

Throttled seconds are derived from **throughput-throttle trace
events** already on the wire: the agent runner forwards the provider's
rate-limit signal onto `agentry:brief:{id}:trace` (today's producer is
the claude runner's `rate_limit_event` payload, carrying
`rate_limit_info` with `status`, `overageStatus`, and `resetsAt`; the
concept is brand-agnostic and a future runner brand supplies its own
producer). A throttle window OPENS at an event whose rate-limit info
signals rejection (`status` or `overageStatus` = `rejected`), and
CLOSES at the first subsequent event whose info signals `allowed` —
bounded above by the window's carried `resetsAt` timestamp, so a
stream whose last signal is "rejected" cannot accrue an unbounded
discount and no brief is immortal. Only events at or after the current
attempt's `record.at` count: each `Walking` re-stamp resets the
attempt window exactly as it resets the wall-clock itself.

The discount applies ONLY to the wall-clock `is_orphan` predicate.
The stale-trace sweep and the container-orphan probe are unchanged —
throttle events are themselves trace entries, so a throttled-but-alive
session keeps its trace fresh, and a dead container stays reapable on
direct evidence regardless of throttle state.

Fail direction: if the throttled-seconds read errors, the discount is
zero — the predicate degrades to today's contention-blind behavior
rather than blocking the reap backstop on a failing read. The
throttled-seconds reader lands on `BriefInventory` beside
`last_trace_event_age` (same per-brief read shape); its trait-fence
update lands with the realizing slice per `specs/dialect.md`.

#### Stale-trace sweep and exemptions

Alongside the wall-clock budget, the reaper runs a stale-trace sweep
(`is_trace_orphan`): a non-terminal brief whose trace stream has been
silent longer than `STALE_TRACE_THRESHOLD_SECONDS` is treated as an
orphan, because a healthy in-flight brief emits trace events as it
works. Two `Walking` run-data variants are exempt because they are
*expected* to be trace-quiet without being stuck:

- `OperatorDecision` — the brief is parked awaiting a human decision and
  emits no trace events by design.
- `PrTracking` — the brief is handed to the ci-watcher, which polls the
  forge for CI status and emits no trace events while CI runs. Reaping
  it on trace-silence would kill a brief whose CI is legitimately still
  pending.

The wall-clock `is_orphan` budget above remains the backstop for both:
a brief that exceeds `budget.max_wall_seconds` is reaped regardless of
the trace-quiet exemption, so neither exemption can produce an immortal
brief.

#### Container-orphan probe

The stale-trace sweep buys a long grace (`STALE_TRACE_THRESHOLD_SECONDS`,
10 min) because a healthy coder can be legitimately trace-quiet through a
cold cargo build. When the coder *container itself* is gone, that grace
is unnecessary: a dead container plus a quiet trace is direct evidence
the process died. The container-orphan probe (`is_container_orphan`)
exploits this to fire faster.

For each non-terminal record carrying a coder `agent_id` (a
`Walking { run_data: Coder { agent_id }, .. }` state) whose trace has
been silent longer than the short `CONTAINER_ORPHAN_QUIET_THRESHOLD_SECONDS`
(1 min) window, the reaper calls `BriefInventory::container_liveness(agent_id)`.
The probe is gated behind the cheap `agent_id`-present and quiet-window
checks so a healthy coder brief never shells out to podman every tick.
The reaper reaps ONLY on a positive `ContainerLiveness::Gone`; an
`Uncertain` probe (a `podman ps` that could not be launched or exited
non-zero — typical under the host-load spikes that also stall Redis) fails
closed and is treated as alive, so a flaky probe never SIGKILLs a live,
under-budget coder (#1559). The four corners (`alive` below means `Alive`
OR `Uncertain`):

- container **alive**, trace **active** — healthy, no fire.
- container **gone**, trace **active** (within the quiet window) — a
  terminal event may still be landing; no fire.
- container **alive**, trace **quiet** — left to the stale-trace sweep at
  its own 10-min threshold (a slow build, not a dead process); an
  `Uncertain` probe lands here too rather than firing.
- container **gone**, trace **quiet** — the canonical orphan; fire now.

On fire the effects are identical to the wall-clock and stale-trace
paths — `terminate_orphan` writes terminal `:state` directly, then
`BudgetExhausted` is pushed and containers killed — but the warn log
carries a distinct `kind = "container_orphan"` signature so operators can
tell the fast container signal from the slow stale-trace fallback. The
probe sits between the wall-clock and stale-trace gates in
`process_record`: the wall-clock budget still takes precedence, and a
record that fires here short-circuits before the stale-trace check. Only
`Coder` records reach the probe — the `OperatorDecision` and `PrTracking`
exemptions carry no `agent_id`, so they are doubly excluded.

#### Operator abort

`orchestrator abort <brief_id>` is the canonical surgical-shutdown path.
The CLI looks up the brief's `agentry:brief:{id}:state` record and, when
the state is non-terminal, pushes a
`BriefEvent::AbortRequested { actor: "operator", message: "orchestrator
abort cli" }` onto the brief's `:trace` stream as
`EventKind::Event { payload: <BriefEvent JSON> }`. The per-brief
lifecycle driver consumes the event through `RedisEventSource`, the
universal aborts arm of `handle()` transitions any non-terminal
`BriefState` to `Failed { AbortRequested }`, and the projector writes
the resulting `BriefStateRecord` to `:state` and `:state_log`. On a
terminal `:state` the CLI is idempotent: it prints
`status: "already_terminal"` and exits cleanly without re-pushing.
A missing `:state` key falls to the no-state-orphan path: if the brief
still has a `:body` key it is a body-without-state orphan (an intake
whose state was never projected before a daemon restart/reseed, #1425),
and the CLI GCs the residual `:body` (plus `:trace`/`:state_log` unless
`--keep-trace`; the `:walker_claim`/`:reaper_first_seen` bookkeeping keys
are removed in both modes — they are never forensic) and prints
`status: "no_state_orphan_cleaned"` — the
manual operator counterpart to the daemon's `reap_no_state_orphans`
auto-sweep (#748). Only a brief with neither `:state` nor `:body`
returns `no such brief: {id}` with exit code 1.
The legacy `orchestrator abort --all` path (kill every
`agentry.brief`-labelled container) is preserved byte-for-byte for
operator muscle memory.

`--keep-workspace` preserves the brief's workspace dir under
`<root>/briefs/{brief_id}/` for forensics; without the flag the abort
path `rm -rf`s the dir after the FSM transition. `--keep-trace`
preserves the `:trace` stream and `:state_log`; without the flag the
CLI sleeps briefly so the per-brief driver consumes `AbortRequested`
and writes the terminal `:state`, then `XTRIM`s `:trace` to `MAXLEN 0`
and `DEL`s `:state_log` — the verdict has already been recorded in
`agentry:verdicts` at that point and the trace stream is no longer
load-bearing for the FSM. NOTE: the per-brief abort assumes a live
driver; if the daemon restarted pre-471b reattach, the
`AbortRequested` event sits in `:trace` unconsumed. The operator
should fall back to the future #471b reattach OR a direct redis
`:state` patch as the hard escape.

## RedisInventory

Production `BriefInventory` adapter. SCAN-pages
`agentry:brief:*:state`, GETs each match, and parses the JSON
`BriefStateRecord`. Body lookups GET `agentry:brief:{id}:body` and
walk the JSON to `payload.budget.max_wall_seconds` — bypassing
`serde_json::from_str::<Brief>` keeps the reaper insensitive to
future Brief-shape changes outside the budget field.

## RedisReaperSink

Production `ReaperSink` adapter. Pushes lifecycle events to the trace
stream as `EventKind::Event { payload: <BriefEvent JSON> }` — the
`RedisEventSource` translator recognises this shape and yields the
carried `BriefEvent` to the per-brief FSM driver. `podman kill`
shells out via `tokio::process::Command`.

#### Redeploy in-flight preflight

`just redeploy` swaps the daemon binary via `just dev-down`, which
hard-kills the daemon + agent containers and bypasses the
`DaemonRestartedDuringExecution` reattach path — so any brief still
in flight when the swap fires is orphaned, not resumed. Before
quiescing, the recipe asks the fleet whether it is safe to swap. A
brief is **in flight** for this gate when EITHER its `:state` is
non-terminal (`reaper_ports::is_non_terminal` — the same
terminal/non-terminal partition `is_orphan` gates a budget on top of)
OR it has a `:body` but no `:state` yet and that body is young
(`reaper_ports::is_no_state_inflight`, the exact complement of
`is_no_state_orphan`). The second arm closes the orphan-class window
the historical `KEYS agentry:brief:*:state` scan was blind to: a brief
accepted at intake whose first FSM projection has not landed (the
`#1476` / `#1477` orphaning family; the spawn-side is `#1514`). The
freshness threshold is `reaper_ports::NO_STATE_ORPHAN_THRESHOLD_SECONDS`
— the single constant partitions every no-state `:body` into exactly
one of two disjoint sets: young → in flight (block the swap), old →
debris the reaper GCs (must NOT block, or un-collected residue would
wedge every redeploy). `redeploy_preflight::scan_inflight` walks a
`BriefInventory` (production: the reaper's `RedisInventory`) and folds
both arms into the report; the `orchestrator inflight` subcommand wires
it for the recipe and exits non-terminal when any brief is in flight.

## InflightBrief

One brief the redeploy preflight found in flight: its `BriefId` plus
the `InflightReason` that classified it. The unit
`redeploy_preflight::scan_inflight` returns; `orchestrator inflight`
serialises one per line so the operator sees exactly what a swap would
orphan.

## InflightReason

Why a brief counts as in flight for the redeploy preflight.
`NonTerminalState` — the brief has a `:state` record in a non-terminal
lifecycle position. `FreshNoState` — the brief has a `:body` but no
`:state` yet and the body is young enough to be a live intake still
being projected (`#1517`). Carried on each `InflightBrief` so the gate
output is self-describing.

## ResumeReport

#### Daemon resume on boot

Every `orchestratord` boot runs an orphan scan before the wall-clock
reaper starts: `crate::daemon_resume::resume_orphans` SCANs every
`agentry:brief:*:state` key, deserializes each as a
`BriefStateRecord`, and for every record still in a non-terminal
position checks whether the named container (`agentry-{agent_id}`) is
still alive via `podman ps`. The scan is non-blocking SCAN, never
`KEYS`, so the cost is bounded on a populated production Redis.

Each non-terminal record lands in exactly one of three buckets, all
exposed on `ResumeReport`:

- **Live container, reattach OK** → `kept_alive`. The daemon re-spawns
  `lifecycle_driver::projector_task` for the brief: it reads the brief
  body from `agentry:brief:{id}:body`, fetches the team topology via
  `redis_io::fetch_team`, builds the `WalkConfig` with
  `lifecycle_driver::build_walk_config`, derives the entry node with
  `lifecycle_driver::derive_entry_node`, and hands the resulting
  `EventSource` / `StateProjector` (constructed via the same factories
  the original dispatch used) to a fresh `projector_task`. The
  projector resumes reading the brief's trace stream and observes any
  subsequent terminal event the agent container produces. The `:state`
  record is left untouched — the brief is genuinely still in flight.
- **Live container, reattach setup failed** → `reattach_failed`. The
  body GET, body deserialization, team fetch, `WalkConfig` build, or
  entry-node derivation failed (most commonly: the body key was
  evicted or never written; or the topology was malformed and
  `derive_entry_node` returned `Reason::TopologyInvalid`). The brief
  is marked `Failed { DaemonRestartedDuringExecution }` exactly as
  if the container were dead, so the FSM lands cleanly terminal and
  the operator can resubmit. The container itself is intentionally
  NOT killed — operator may want to inspect.
- **Dead container** → `failed_dead`. The named container is gone (or
  the record's state has no `agent_id` to probe). The resume path
  writes a fresh
  `BriefStateRecord { state: Failed { reason: DaemonRestartedDuringExecution } }`
  back to the `:state` key and appends it to `:state_log`, so the FSM
  lands in a consistent terminal state and the operator can resubmit.

Terminal records (`Shipped`, `Failed`) are skipped silently and are
NOT counted in `scanned`, so re-running the scan is idempotent and
never re-writes or duplicates `state_log` entries for already-finished
briefs. The invariant `scanned == kept_alive + failed_dead +
reattach_failed` holds for the records the scan touched.

After the state-key scan, a second pass fails **stranded claims**
loudly → `stranded_failed` (#1965). A brief with a `:body` AND a
`:walker_claim` but NO `:state` was consumed from the intake stream
(the claim is written at dispatch, and the persisted intake cursor is
already past its entry — "never replay") and then lost when the daemon
died before its `:state` was minted; no future intake will ever admit
it. Each such brief gets a terminal
`Failed { DaemonRestartedDuringExecution }` written through the same
`mark_failed` path, so the loss surfaces as a real dashboard verdict
instead of a silent body-without-state limbo the no-state reaper later
GCs, and the captain re-dispatches a fresh version deliberately.
Bodies WITHOUT a walker_claim are left alone: they are either queued
ahead of the cursor (intake will consume them normally) or pre-claim
residue, which stays the reaper GC's property. `stranded_failed` is
counted separately from `scanned` (the pass walks `:body` keys, not
`:state` keys), so the three-bucket invariant above is unchanged.

**Reattach limitation (v0).** The reattach path only re-spawns the
per-brief lifecycle driver — the projector that consumes the trace
stream and writes the terminal verdict. It does NOT re-spawn the
daemon's role chain (the in-process `handle_brief` outbox-watching
loop). The role chain's transient state — polling cursors, in-memory
retry budgets, semaphores — is gone at restart and is not
reconstructed here. Concretely: a reattached brief whose coder is
still running WILL ship the coder's work and emit the terminal verdict
via the projector; it will NOT auto-progress to the next role in the
chain (e.g., the reviewer is not spawned after the coder ships
post-reattach). A v2 reattach can re-spawn the role chain via a
follow-up brief; for v0 this is the acceptable cost for not losing all
in-flight work on every daemon redeploy.

**Trace cursor on reattach.** The new `RedisEventSource` constructed
by the reattach factory begins reading at `"0-0"` (the spec invariant
matches the original-dispatch cursor). The projector therefore replays
every past trace event for the brief through `handle()`. FSM
transitions are pure so the final state is deterministic, but the
projector's `:state_log` XADDs are NOT idempotent — replay produces
duplicate `:state_log` entries for transitions that already landed
pre-restart. The terminal verdict is only emitted when the FSM
actually reaches a terminal state, so it is NOT double-emitted at
reattach time for in-flight briefs (their pre-restart events are not
terminal by definition). This is the v0 cost of the cursor-from-zero
reattach; a future slice can land a real
`agentry:brief:{id}:state_projector_cursor` cursor in the trace-stream
id space (the existing `:state_projector_cursor` key today carries a
synthetic `step-N` counter, not a redis stream id, and so cannot be
fed to `XREAD` directly).

**Race: container exits between scan and projector spawn.** The boot
scan runs `podman ps` then schedules the `projector_task` spawn; the
container can exit in the gap. If the container produced its terminal
trace event before exiting, the projector observes it on first
`XREAD` and writes the verdict — same happy-path code as a normal
shipping brief. If the container exited without emitting a terminal
event (e.g., crashed mid-execution), the projector blocks on `XREAD`
until the wall-clock reaper fires `BriefEvent::BudgetExhausted` into
the trace stream, at which point the FSM's universal-aborts arm
transitions the brief to `Failed{BudgetExhausted}` and the projector
emits the verdict and exits. So the worst-case behaviour is "projector
waits up to one wall-clock budget interval before terminating," not
"projector loops forever."

The pre-471a behaviour — the FSM staying in a non-terminal state
forever and the dashboard showing phantom "running" briefs
indefinitely — is closed by the failed-bucket paths. The pre-471b
behaviour — every operator-initiated daemon redeploy killing all
in-flight work even when the containers were still running — is
closed by the reattach (kept_alive) path. If the operator needs
orphaned work redone, they can resubmit with the same brief id; the
new run will be a fresh trip through the FSM.

Briefs whose `Walking.run_data` is `OperatorDecision{..}` (the
post-collapse home of the legacy `AwaitingCaptainDecision` state)
also reattach on boot — `projector_task` is re-spawned to consume
the eventual `CaptainAccepted` or `CaptainRejected` event the
operator will push via captain decide CLI. No agent-container check
is needed for this shape; the brief is operator-gated, not
container-gated. Other non-entry-coder `Walking` records (verifier,
reviewer, shipper, ci-watcher nodes) continue to be marked
`Failed{DaemonRestartedDuringExecution}` on boot — closing that gap
requires the role-chain re-spawn story which lives in a future brief.

## DisagreementSummary

One coder-flagged disagreement with a brief verb. The struct carries
`verb` (the literal verb the coder did not apply), `applied_form`
(the variant the coder emitted instead), and `rationale` (the coder's
reason for the substitution). F6a (PR #443) added these fields to the
role-runtime `UnappliedVerb` shape; F6b (this brief + 449b) lifted
them into orchestrator-types so the FSM can carry disagreements
without a role-runtime dependency. Wire-equivalent to
`UnappliedVerb` at the JSON level; `serde(deny_unknown_fields)` so
extra keys are a hard error rather than silently dropped.

The optional `spec_ref` field carries a `SpecSliceRef`
(`spec_slice_ref.md ## SpecSliceRef`) — the position-free successor to
`verb` as the dispute key. `None` for legacy verb-keyed disagreements;
populated when the coder resolved toward an enforced authority (lane-1
grounded self-adjudication, `agent_contract.md ## DisagreementLane`).

The `lane` field (`DisagreementLane`, `agent_contract.md ## DisagreementLane`)
is the wire-level two-lane discriminator. Defaults to `Park` on
deserialization for backward compatibility with records emitted before
#1741a — those records carry the existing park semantics unchanged.
`GroundedSelfAdjudication` records carry a non-null `spec_ref` and ride
the `Done(Shipped)` wire with cause `self_review_lane_1` (no captain park;
reviewer verifies the citation post-hoc via #1741b).

A `DisagreementSummary` is raised from two sources, both routing to the same
captain-mediated park: the coder's self-review (a deliberate disagreement with
a brief verb), and a **no-op rework** — when the coder, on a rework iteration,
produces zero changes against the reviewer's blocker findings. The latter
cannot satisfy the finding (it is non-actionable — e.g. a position-less
`file: None` cheap-model blocker — or the coder disagrees), and re-running the
rejecting verifier against the unchanged tree re-emits the same finding, so the
rework loop would spin to `Failed{RetryExhausted}` and discard the prior
pass's gate-passing commit. Parking the disagreement instead is budget-neutral
(see `brief_retry_budget.md ## RetryBudget`, INV-CaptainRework). A
first-attempt no-op (no prior findings) is a legitimate ship, not a
disagreement.

Post-collapse, `DisagreementSummary` rides on the
`BriefEvent::CoderDisagreed` payload and is then carried in
`BriefState::Walking { run_data: RunData::OperatorDecision
{ disagreements } }` until the captain decides. The flow is
captain-mediated: when the coder's self-review reports
`all_applied=false` but every miss carries `applied_form` +
`rationale` (deliberate disagreement, not failure), the FSM transitions
from `Walking { run_data: Coder { .. } }` to `Walking { run_data:
OperatorDecision { disagreements } }` with `node_id`, `evidence`, and
`retry` preserved. The brief is parked indefinitely — no timeout, no
automatic retry — waiting for an explicit captain decision. The
preserved retry budget means semantics are preserved if the captain
rejects and the operator resubmits.

`CaptainAccepted` treats the disagreed-form output as morally
equivalent to `RoleDone { verdict: Shipped }` from the coder node.
The brief proceeds through the downstream nodes using the work
already in the brief workspace, exactly as if the coder had emitted
the literal verb. Topologies with no downstreams (or whose walker
reaches a sink) terminate cleanly at `Shipped` just like the regular
coder-shipped path.

The accept is **durable** (INV-DurableAccept,
`brief_retry_budget.md`): the accept transition captures the
park-round Blocker identities from `prior_round_findings` as the
brief's waived findings, threaded through every subsequent `Walking`
state. A downstream reviewer re-flagging a waived identity does not
re-open the rework loop — findings matching a waived identity are
discarded before the rewind classification, and a
`RoleDone(ReworkNeeded)` whose Blockers are all waived advances as
`Shipped`. Without the waiver a deterministic fence re-flags the
unchanged work product by construction, and the accept→review path
instant-kills the brief on a retry budget already at `max` — the
brf_work_1787c death (#1857).

`CaptainRejected` fails the brief with reason
`CaptainRejectedDisagreement` carrying the captain's prose
explanation. The operator can resubmit a fresh brief id with a
corrected verb after seeing the captain's reason on the terminal
verdict.

#### F6 escalation — coder disagreement → captain decide

When the coder's self-review reports `all_applied=false` but every
miss carries `applied_form` + `rationale` (deliberate disagreement,
not failure), the daemon's trace translator detects the
`cause = "self_review_disagreed"` payload on the coder's `Done`
event and emits `BriefEvent::CoderDisagreed { disagreements }`.

`handle()`'s CoderDisagreed arm flips the coder node's `run_data`:

```text
Walking { node_id: coder_node,
          evidence,
          run_data: RunData::Coder { agent_id },
          retry }
    + CoderDisagreed { disagreements }
=>
Walking { node_id: coder_node,
          evidence,                      // preserved
          run_data: RunData::OperatorDecision { disagreements },
          retry }                        // preserved
```

The brief is now parked indefinitely — no timeout, no automatic
retry — waiting for an explicit captain decision. `node_id`,
`evidence`, and `retry` are all preserved so when the captain
accepts, the walk can resume from where the coder left off.

`captain decide accept <brief_id>` pushes `BriefEvent::CaptainAccepted`
onto the brief's trace stream; the FSM's CaptainAccepted arm
records the coder's contribution as `EventVerdict::Shipped` in
`evidence` and calls `advance_walker` so the brief proceeds to the
post-coder downstream nodes using the work already in the brief
workspace, exactly as if the coder had emitted the literal verb.
The `run_data` resets to `None` on the next node (the agent_id is
no longer known — the operator-decision park is post-coder-exit).

`captain decide reject <brief_id> --reason '...'` pushes
`BriefEvent::CaptainRejected { reason }`; the FSM fails the brief
with `Reason::CaptainRejectedDisagreement { reason }`.

`captain decide list` shows currently parked briefs as one JSON
object per line, `{"brief_id":"…","disagreements":N,"parked_at":"…"}`.
The captain CLI identifies parked briefs by scanning `:state` records
for the `Walking{run_data: OperatorDecision{..}}` shape — the
post-collapse home of what was previously the
`BriefState::AwaitingCaptainDecision` variant.

All three subcommands push their event onto
`agentry:brief:<id>:trace` with `agent` set to `captain-cli`, where
the per-brief lifecycle driver consumes it like any other FSM event.

The dashboard surfaces parked briefs in the standard in-flight list
with a prominent AWAITING CAPTAIN DECISION badge and the
disagreements rendered inline (verb, what the coder did instead,
rationale). The badge derives from the `run_data: OperatorDecision`
shape, not from a dedicated BriefState variant.
