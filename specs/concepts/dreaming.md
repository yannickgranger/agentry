# Dreaming

The bounded context that owns *the self-improvement loop*. When the
operational fleet is idle or has just failed a brief, a meta-captain
wakes, dispatches a crew of diagnostic roles against the trace stream
and the codebase, and produces `lessons::Lesson` records that the
operational captain reads at the next brief authoring.

REUSES every operational primitive: `briefing::Brief`,
`registry::AgentRole`, `registry::TeamTopology`, `outcome::Verdict`,
`review::ReviewFinding`, `trace_metric::TraceMetric`,
`agent_contract::AssertionAnchor`. Introduces only the topology
`agentry-self-dream-v0`, the meta-captain role, the diagnostic crew
catalog, and the trigger contract below. No new Brief shape, no
parallel verdict surface, no shadow registry — the dream pipeline is
a topology that consumes operational primitives, not a fork of them.

Distinct from `monitoring`, which observes the live fleet in real
time and feeds the watchdog. Dreaming consumes monitoring's outputs
(trace streams, `AgentRow` snapshots) but operates offline against
historical evidence. Distinct from `review`, which runs
synchronously during a brief's execution. Dreaming runs
asynchronously between briefs.

## Trigger

The closed set of events on which the meta-captain wakes:

- `brief.failed` — terminal `VerdictKind::Failed` recorded for any
  brief on `agentry:verdicts`.
- `gate.violation` — a `ReviewFinding` with `severity = Blocker`
  lands on a brief's outbox.
- `fleet.idle` — no in-flight briefs for `idle_threshold_seconds`
  (default 600, env-overridable via `AGENTRY_DREAMING__IDLE_SECONDS`).
  Yields capacity to operational work; uses slack time for proactive
  sweeps.

  - Emitter: `orchestrator_runtime::fleet_idle_tracker::run_fleet_idle_tracker`
    (file: `crates/orchestrator-runtime/src/fleet_idle_tracker.rs`).
    Spawned by `orchestratord` when `AGENTRY_DREAMING__ENABLED=true`.
  - Probes brief-state records every 30 seconds (or `idle_seconds` if
    smaller); a brief is "in-flight" while its `BriefStateRecord.state.kind`
    is `submitted` or `walking`.
  - Emits exactly ONE FleetIdle event per idle window via the
    `agentry:dreaming:fleet_idle_pending` `SET NX EX` flag plus an
    in-process dedup latch.
  - Flag clears automatically when any in-flight brief is observed
    again (and on TTL fallback).
  - Events land on `agentry:dreaming:triggers` (same stream as
    `routine.tick` from #603) as
    `{"trigger":"fleet_idle","at":"<RFC3339-UTC>","idle_seconds_observed":<u64>}`
    payloads.

- `routine.tick` — bounded cron cadence for proactive sweeps that
  must run even when the fleet is busy (e.g. nightly `cfdb extract`
  diff). Cadence env-overridable via
  `AGENTRY_DREAMING__ROUTINE_CRON`.

- `captain.tick` — per-`(captain_instance, target_repo)` scheduler tick;
  the mission-driven loop's wake signal (P2, #475). Routes into its OWN
  arm → a brief into the `agentry-captain-mission-v0` topology.
  NOT `agentry-self-dream-v0` (forward operational dispatch must not ride
  the offline/retrospective dreaming context); NOT the `fleet.idle` path
  (a dispatch cancels it). `captain_instance` and `target_repo` ride in
  the trigger envelope alongside the `trigger` tag (the unit variant
  carries no fields) and are copied verbatim into the composed brief
  payload. The arm is unreachable in production until the scheduler
  emitter lands (no emitter exists yet — #1728 follow-up slices); the
  arm itself is the clean intermediate state. Per
  `specs/drafts/mission.md ## The loop WAKE`.

The `routine.tick` event is wired today: the emitter (below) plus a
consumer arm in the MetaCaptain dispatcher that routes `RoutineTick` to
an empty-crew log on `agentry:dreaming:dispatcher:log`. No MetaCaptain
session is spawned for it yet — per-trigger crew composition is the
remaining work (#606-#609).

- Emitter: `orchestrator_runtime::routine_tick_scheduler::run_routine_tick_scheduler`.
  Spawned by `orchestratord` when `AGENTRY_DREAMING__ENABLED=true`.
- Default cadence: nightly at 02:00 UTC (override via
  `AGENTRY_DREAMING__ROUTINE_CRON` with a standard five-field cron spec
  interpreted in UTC).
- Events land on `agentry:dreaming:triggers` (MAXLEN ~ 1000) as
  `{"trigger":"routine_tick","at":"<RFC3339-UTC>"}` payloads.
- MetaCaptain dispatcher routing is implemented: `RoutineTick` (like
  `FleetIdle` / `GateViolation`) routes to an empty-crew log on
  `agentry:dreaming:dispatcher:log`; per-trigger crew composition is the
  remaining work (#606-#609). Missed ticks across daemon restarts are not
  backfilled — the scheduler computes "next occurrence after now" on every
  loop iteration, so a tick that fell during downtime is simply skipped.

Triggers are observed by a long-running listener registered with the
daemon at startup; the listener spawns one short-lived meta-captain
session per trigger event. The listener itself holds no per-event
state.

#### Trigger ingress and reason-gating (not enforced by graph-specs)

The five `Trigger` variants are one closed set with **one** ingress:
`meta_captain_dispatcher::run_meta_captain_dispatcher` is the only
component that composes and dispatches a meta-captain brief. The
published-language direction is preserved (see `brief_lifecycle.md`
Context Mapping):

- `dream_listener` is the **anti-corruption relay** on
  `agentry:verdicts` — it reads brief_lifecycle's published `Verdict`
  stream, never a dreaming-owned stream. Its sole output is a
  `brief_failed` trigger carrying `failed_brief_id` + `target_repo` in
  the envelope (the `Trigger::BriefFailed` discriminant is a unit
  variant; the data rides alongside, as `fleet_idle` carries
  `idle_seconds_observed`) onto `agentry:dreaming:triggers`. It
  composes nothing. **WHY:** brief composition is the MetaCaptain's
  job; a listener that mints + XADDs `agentry:briefs` is a
  composition-root bypass.
- `meta_captain_dispatcher` routes **all five** variants (no skipped
  arm) — `BriefFailed` composes + dispatches the post-mortem dream
  brief; `FleetIdle` composes + dispatches an ops-dispatcher brief;
  `CaptainTick` composes + dispatches a captain-mission brief into
  `agentry-captain-mission-v0`; `RoutineTick` and `GateViolation` log
  empty-crew dispatcher events. **WHY:** a `Trigger` variant the
  dispatcher always skips is a dead, misleading surface (ISP).
- **Reason-gating.** `BriefFailed` fires only for agent-execution
  failures. A terminal `VerdictKind::Failed` whose brief `:state`
  records `Reason::IntakeRejected` or `Reason::PreflightSmell` MUST NOT
  trigger a dream — those are operator-authoring rejections, not
  failures a diagnostic crew can learn from. The predicate derives from
  the `Reason` discriminant, not a string match on the verdict reason.
  A missing or unparseable `:state` falls through to emit (fail-open)
  so a genuine execution failure is never silently dropped.

**WHY (reason-gating):** before this gate, every correct
intake-rejection spawned a wasteful post-mortem dream and polluted
`lessons/` with a "post-mortem" of correct enforcement; the #774
verifier fence made this acute (its whole purpose is to reject
misconfigured briefs).

Fences: arch-check — no `agentry:briefs` XADD in `dream_listener` (it
emits a `brief_failed` trigger; the dispatcher composes); unit test —
intake-reject/preflight `:state` -> no trigger, execution failure ->
trigger; cfdb — no hardcoded `"intake-reject:"` literal (the gate
derives from the `Reason` enum).

## MetaCaptain

The captain role assigned to `agentry-self-dream-v0`. Functionally
identical to the operational captain (`captain dispatch`,
`captain ground`, `captain freshness`); the only difference is which
topology it dispatches into and which crew it composes. Sessions are
short-lived per trigger — one event → one meta-captain session → zero
or more `Lesson` records written → session ends. Rotation between
sessions hands off via `mcp__memory__save_state`, same mechanism the
operational captain uses (#228).

A MetaCaptain session is spawned by the long-running dispatcher
`orchestrator_runtime::meta_captain_dispatcher::run_meta_captain_dispatcher`,
which reads from `agentry:dreaming:triggers` and routes per `Trigger`
variant to a crew composition. Current routing: `BriefFailed` composes + dispatches a post-mortem dream brief (reading `failed_brief_id` + `target_repo` from the trigger envelope and minting the brief via the pure composer — see Brief Composition Boundary); `FleetIdle` composes + dispatches an ops-dispatcher brief (reading `idle_seconds_observed` from the envelope); `CaptainTick` composes + dispatches a captain-mission brief into `agentry-captain-mission-v0` (reading `captain_instance` + `target_repo` from the envelope); `RoutineTick` / `GateViolation` are logged to `agentry:dreaming:dispatcher:log` for audit but spawn no session yet. `dream_listener` no longer composes: it is the anti-corruption relay that translates terminal `Failed` verdicts on `agentry:verdicts` into `brief_failed` trigger events on `agentry:dreaming:triggers` (see Trigger ingress).

The dispatcher is spawned by `orchestratord` when
`AGENTRY_DREAMING__ENABLED=true`. Its cursor is persisted at
`agentry:dreaming:triggers:cursor` so a daemon restart resumes from
the last consumed entry. Crew additions land in future briefs
(#606-#609) by adding match arms to the routing table; the routing
logic stays a single match on the deserialized `Trigger` variant
until it grows complex enough to warrant a registry lookup.

#### Crew roster lives in the routing table (not enforced by graph-specs)

The set of crew members dispatched for each `Trigger` variant is the
match arm for that variant in `meta_captain_dispatcher::route_trigger` —
not a topology-JSON member list, not a seed manifest, not a runtime
registry. Each arm produces zero or more calls to a pure brief composer
(see Brief Composition Boundary); the match arm is the single
authoritative answer to "which crew runs on this trigger?". **WHY:** the
`Trigger` enum is closed, so a `match` compile-checks that every variant
is handled; a registry would silently no-op on an unregistered trigger —
a trigger that fires but spawns nothing, invisible until log review.
Topology JSON is role-graph data with no knowledge of which trigger
fires it; putting crew membership there forks the source of truth. The
registry stays deferred (above) until crew composition is open-ended or
runtime-configurable, which a closed four-variant enum is not.
Fence: cfdb ban-rule, landing with the first crew brief (#606) — no
`Trigger`-keyed crew map nor `*CrewRegistry*` pub type in
`orchestrator_types::dreaming`; the closed-`match` exhaustiveness is the
compiler-side positive guarantee.

#### A Trigger variant gets its own arm once it gains crew (not enforced by graph-specs)

The combined `FleetIdle | RoutineTick | GateViolation` empty-crew arm
MUST split a variant into its own arm when that variant gains a crew
member. `RoutineTick` splits first (it gains the proactive sweep crew);
`FleetIdle` and `GateViolation` stay in the shared empty-crew arm until
they gain their own crew. `GateViolation`'s split MUST precede its first
crew member — it reads envelope fields (`gate_violation_id` or
equivalent) the other two never carry. **WHY:** ISP at the `Trigger`
interface — a shared arm whose body reads optional envelope fields that
two of its three variants never set forces every variant through a
dependency it does not use, and folds the distinct "is this trigger
handled?" gating into one pattern. While all three are empty-crew the
shared arm is correct (identical behavior); behavioral divergence is the
trigger to split.
Fence: review-backed only — the `match` exhaustiveness check forces
every variant to be *handled*, but a variant sharing an arm with others
of divergent behavior still compiles; the split is a review invariant,
not structurally enforced.

#### Brief Composition Boundary (not enforced by graph-specs)

Composing a `Brief` (id, topology, payload, budget, escalation,
evidence) from a trigger is the MetaCaptain's responsibility, realized
as a **pure** function — `(failed_brief_id, target_repo) -> Brief` —
with no `ConnectionManager` and no `async`. The dispatcher invokes the
composer; the listener never composes. **WHY:** SRP — "whether to
dream" (storm guards, reason-gating, the verdict->trigger relay) and
"what to dispatch" (brief shape) are separate change axes; folding
them into one function made the brief shape untestable without Redis.
Fence: arch-check — the composer is a non-`async` `fn` taking no
`ConnectionManager`.

## DiagnosticCrew

The set of `AgentRole` values registered for `agentry-self-dream-v0`.
Each role consumes one signal class and emits zero or more
`lessons::Lesson` records. v1 ships exactly one wired role:

- `post-mortem-clusterer` — folds session-save lessons across N
  failed briefs, classifies recurring root causes, emits
  `LessonKind::RepeatedFailure`. The only role registered in the
  `agentry-self-dream-v0` topology and dispatched (for `BriefFailed`).

The remaining roles are the planned crew catalog — specced but not yet
registered in the topology; each ships in its own brief:

- `cfdb-sweeper` — runs `cfdb extract` against agentry, diffs against
  the prior extract on `agentry:cfdb:snapshots`, emits
  `LessonKind::DriftFromSpec` on uncovered structural drift.
- `graph-specs-checker` — runs `graph-specs check --specs
  specs/concepts/ --code .` against agentry, emits
  `LessonKind::DriftFromSpec` on any non-zero result.
- `split-brain-hunter` — runs `audit-split-brain` against the
  agentry workspace, emits `LessonKind::SplitBrain`.
- `clean-arch-auditor` — runs `audit-crate` against each agentry
  crate on a rotating schedule (one crate per `routine.tick`), emits
  `LessonKind::BoyScoutDebt`.
- `crystallizing-drift-hunter` — runs static heuristics over
  `crates/**/src/**/*.rs`, `.toml`, `.json`, and sibling forge issue
  bodies to detect fence-emission attenuations (Severity Warn on a
  fence-emission rule, baseline/allowlist/ceiling files, deferral
  language such as 'ratchet later', 'Slice N tightens', 'demoted
  until'). Emits `LessonKind::CrystallizingDrift` per finding.
- `fence-proposer` — consumes lessons without a `proposed_fence`,
  drafts cypher rule / lint / validator candidates, attaches them
  back to the lesson.

Crew is additive-only. Adding a role lands in its own brief with the
role's registry entry, the role-runner image, and a `LessonKind`
variant if needed.

### OpsDispatcher

The `ops-dispatcher-agentry` role (#692) mediates the transition from a
`fleet.idle` trigger to an operational backlog brief. It is the single
authorised path from a `FleetIdle` event to a submitted operational coder
brief; the `meta_captain_dispatcher` arm for `FleetIdle` spawns exactly one
`ops-dispatcher` session per idle window. It is distinct from crew dispatch
(`RoutineTick`), which fans the diagnostic crew out rather than draining the
operational backlog one coder brief at a time. Crew dispatch is deferred and
unbuilt — its concept is staged at `specs/drafts/crew_dispatch.md` until the
RoutineTick crew scheduler lands (#606 / P3); `RoutineTick` currently shares
the empty-crew arm (see `## DiagnosticCrew`).

**Trigger.** `fleet.idle` only. The runner reads `idle_seconds_observed`
from the trigger envelope and is a no-op for all other trigger variants.

**Idle gate.** Before composing any brief the ops-dispatcher re-checks
fleet state via `BriefStateRecord` snapshots. If any brief has transitioned
to `walking` since the trigger was emitted the runner exits cleanly —
in-flight operational work takes priority over a proactive backlog drain.

**SETNX lock.** Exactly one ops-dispatcher session may be active at a time.
On entry the runner attempts `SET agentry:autoloader:in_flight NX EX <ttl>`.
A non-OK response signals a concurrent session; the runner exits without
dispatching. TTL is `idle_seconds_observed * 2` (minimum 120 s) so the lock
outlives the expected session wall-time without requiring an explicit
release.

**Backlog selection.** The dispatcher reads the forge open-issue list and
selects exactly one issue to author a brief for. Eligibility: open, not
labelled blocked, zero unmet `blocked by` dependencies, and no brief already
dispatched for that `issue_number` (cross-checked against the
`agentry:briefs` stream). Among eligible issues it scores defect (`fix:`)
over feature (`feat:`) over fence (`fence:`), then smallest estimated LOC
first. If no issue is eligible the runner exits cleanly with a
`no eligible open issues; idle` log line.

**Autonomous-by-default.** The ops-dispatcher runs with
`escalation: "autonomous"` and never surfaces a HITL confirmation before
dispatching the operational brief. Per `CLAUDE.md ## HITL discipline` the
only valid pause points are irreversible shared-state mutations; brief
submission is fully reversible. The runner exits after the brief is XADDed;
it does not await the brief's verdict outcome.

Bootstrap discipline: the `agentry-self-dream-v0` topology, the
meta-captain role, and the diagnostic crew are themselves built by
the operational `agentry-self-host-v0` pipeline. No pipeline boots
itself. The tracer-bullet sequence — one trigger event, one diagnostic
role (`post-mortem-clusterer` is the canonical first slice), one
lesson written, one operational planning read — runs through
`agentry-self-host-v0` before `agentry-self-dream-v0` is registered
as a live topology.

Insulation discipline: the dreaming topology shares the agentry crate
workspace and the operational types — no shadow modules, no parallel
crates. Insulation is a doctrine property enforced by graph-specs
and the spec-first review process, not a code-level partition.

## ForgeIssue

A single open forge issue surfaced by the ops-dispatcher for backlog
selection (per `### OpsDispatcher — Backlog selection`). Carries the
fields the eligibility filter and scoring function consume: the issue
number, title (used for the `fix:` / `feat:` / `fence:` priority tier),
labels (used to detect the `blocked` label), body (parsed for `blocked by
#N` dependency references), and an optional estimated LOC (used as the
secondary sort key, smallest first). All fields are pre-populated from the
forge open-issue list by the I/O layer before the pure
`select_backlog_issue` call; the pure function does no I/O.

Distinct from `MissionObjective` (`mission.md`): `MissionObjective` is a
Captain-authored, operator-reviewed seed pointer; `ForgeIssue` is a
raw forge surface consumed by the ops-dispatcher during autonomous backlog
selection. No conversion between the two is defined — the ops-dispatcher
reads forge directly, not through the mission seed.

Implemented as `agentry_role_runtime::ops_dispatcher::ForgeIssue`. Consumer
site: `select_backlog_issue` in the same module.

## PostMortemPayload

Structured payload emitted by post-mortem-clusterer summarizing N
consecutive brief failures with similar root cause. Consumed by
`Trigger::PostMortem` to dispatch fence-proposer / lesson-writer crew.
Distinct from `RepeatedFailure` `LessonKind`: `PostMortemPayload` is the
input; `RepeatedFailure` is one possible `Lesson` output.

Implemented as `orchestrator_types::PostMortemPayload`. Producer site:
`crates/agentry-role-runtime/src/post_mortem_clusterer.rs`.

## LessonCouncil

Typed deliberation surface for the `Provisional → Accepted | Rejected` lesson
state transition. Members are lens-roles (ddd, clean-arch, solid, rust-systems)
following the precedent in council/verb-coverage-harvest/ and
council/drift-audit-cadence/. Distinct from MetaCaptain: LessonCouncil is
ratification-oriented (Provisional → terminal state); MetaCaptain is
dispatch-oriented (Trigger → crew composition).

The council's terminal outcome is a `LessonStatus`, owned by
`lessons.md ## LessonStatus` — `Accepted` on unanimous Accept, `Rejected {
rationale }` on any dissent. The dreaming context defines NO parallel verdict
vocabulary for this transition: per `## DiagnosticCrew` INV-dreaming-no-parallel-primitives,
dreaming consumes the operational `LessonStatus` primitive rather than shadowing
it. `LessonCouncil::verdict` carries the deliberation's `Option<LessonStatus>`.

## DreamBrief

The brief shape that dreaming-crew members author and dispatch. Distinct from a regular Captain-authored Brief in three ways:

1. **Origin** — sweep-found (auto-detected by a crew member from cfdb / trace stream) rather than operator-directed.
2. **Evidence semantics** — sweep-origin permits empty `evidence` Vec when the trigger fires on absence rather than presence (e.g. crystallizing-drift-hunter finding no drift is itself the evidence).
3. **Default severity** — Warn for inventory-mode crew members (god-fn detector, drift hunter), Blocker only when the crew member explicitly upgrades.

Distinct from `Brief`: same dispatch path through agentry-self-dream-v0 topology, different authoring contract. Owned by the dreaming bounded context (see ## DiagnosticCrew above).

## EvidenceItem

A single piece of evidence attached to a DreamBrief. Pairs a free-form `kind` discriminator (e.g. "cfdb-qname", "trace-finding", "file-line") with a free-form `anchor` string (the actual qname, finding id, or path:line citation). Held by reference inside DreamBrief.evidence: Vec<EvidenceItem>; the contained DreamBrief owns its evidence list.

## CrewComposition

The mapping from a Trigger to the list of crew members MetaCaptain dispatches against. Parameterized by composition policy: today the mapping is hard-coded in meta_captain_dispatcher.rs, future versions read it from data. The priority field orders multiple crew members for the same trigger when MetaCaptain needs to break ties.

Distinct from MetaCaptain: CrewComposition is the data of the mapping; MetaCaptain is the dispatcher that consumes it. Distinct from DiagnosticCrew: DiagnosticCrew is the catalog of available crew members, CrewComposition is which crew members fire on which trigger.

#### Operational invariants

- INV-dreaming-no-parallel-primitives: **The dream pipeline introduces NO new operational primitives — no new Brief shape, no parallel verdict surface, no shadow registry.** Per H1: the dream pipeline is a topology that consumes operational primitives, not a fork of them. It reuses `briefing::Brief`, `registry::AgentRole`, `registry::TeamTopology`, `outcome::Verdict`, `review::ReviewFinding`, `trace_metric::TraceMetric`, `agent_contract::AssertionAnchor`.
  [enforced-by: prose-only — type imports from operational crates; no `dreaming::Brief`, `dreaming::Verdict`, or `dreaming::Registry` types exist; retire-when: arch-ban-dreaming-parallel-primitive — when a cypher rule can detect any new pub type in the dreaming context that shadows an operational primitive's name, promote]

- INV-dreaming-async-vs-monitoring: **Dreaming runs ASYNCHRONOUSLY between briefs; Monitoring runs SYNCHRONOUSLY during a brief's execution.** Per H1: Dreaming consumes Monitoring's outputs (trace streams, AgentRow snapshots) but operates offline against historical evidence; Monitoring observes the live fleet in real time and feeds the watchdog. The two contexts run on different cadences and against different data lifetimes.
  [enforced-by: prose-only — Dreaming triggers fire on idle / post-failure cadence (not per-tick); behavioural coverage in dream-trigger integration tests; retire-when: never — temporal-context boundary is doctrine]
