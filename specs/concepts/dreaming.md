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

  - Emitter: `orchestrator_runtime::fleet_idle_tracker::run_fleet_idle_tracker`.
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

The `routine.tick` event is wired today by an emitter-only slice; the
consumer half lands in #604.

- Emitter: `orchestrator_runtime::routine_tick_scheduler::run_routine_tick_scheduler`.
  Spawned by `orchestratord` when `AGENTRY_DREAMING__ENABLED=true`.
- Default cadence: nightly at 02:00 UTC (override via
  `AGENTRY_DREAMING__ROUTINE_CRON` with a standard five-field cron spec
  interpreted in UTC).
- Events land on `agentry:dreaming:triggers` (MAXLEN ~ 1000) as
  `{"trigger":"routine_tick","at":"<RFC3339-UTC>"}` payloads.
- Consumer wiring (MetaCaptain dispatcher routing, crew composition per
  trigger) lands in #604 along with `Trigger::FleetIdle`. Missed ticks
  across daemon restarts are not backfilled — the scheduler computes
  "next occurrence after now" on every loop iteration, so a tick that
  fell during downtime is simply skipped.

Triggers are observed by a long-running listener registered with the
daemon at startup; the listener spawns one short-lived meta-captain
session per trigger event. The listener itself holds no per-event
state.

#### Trigger reason-gating (not enforced by graph-specs)

`Trigger::BriefFailed` fires only for **agent-execution** failures — a
brief that entered the FSM and failed while running. A terminal
`VerdictKind::Failed` whose brief `:state` records `Reason::IntakeRejected`
or `Reason::PreflightSmell` MUST NOT trigger a dream: those are
operator-authoring rejections (a malformed brief the daemon refused, or
a success-criteria smell), not failures a diagnostic crew can learn
from. `dream_listener` reads the brief's `BriefStateRecord` and gates on
the `Reason` **discriminant** (not a string match on the verdict
reason). A missing or unparseable `:state` falls through to dispatch
(fail-open) so a genuine execution failure is never silently dropped.

**WHY:** before this gate, every correct intake-rejection spawned a
wasteful post-mortem dream and polluted `lessons/` with a "post-mortem"
of correct enforcement; the #774 verifier fence made this acute (its
whole purpose is to reject misconfigured briefs).

Fence: unit test (intake-reject `:state` -> no dispatch; execution
failure -> dispatch); cfdb -- no hardcoded `"intake-reject:"` literal in
`dream_listener` (the gate derives from the `Reason` enum).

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
variant to a crew composition. v1 routing is empty-crew for
`FleetIdle`, `RoutineTick`, `GateViolation` — each trigger is logged
to `agentry:dreaming:dispatcher:log` for audit but no MetaCaptain
session is spawned yet. `BriefFailed` is NOT routed here; the
existing `dream_listener::run_dream_listener` handles that trigger
via the `agentry:verdicts` stream.

The dispatcher is spawned by `orchestratord` when
`AGENTRY_DREAMING__ENABLED=true`. Its cursor is persisted at
`agentry:dreaming:triggers:cursor` so a daemon restart resumes from
the last consumed entry. Crew additions land in future briefs
(#606-#609) by adding match arms to the routing table; the routing
logic stays a single match on the deserialized `Trigger` variant
until it grows complex enough to warrant a registry lookup.

## DiagnosticCrew

The set of `AgentRole` values registered for `agentry-self-dream-v0`.
Each role consumes one signal class and emits zero or more
`lessons::Lesson` records. v1 ships with:

- `post-mortem-clusterer` — folds session-save lessons across N
  failed briefs, classifies recurring root causes, emits
  `LessonKind::RepeatedFailure`.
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
- `fence-proposer` — consumes lessons without a `proposed_fence`,
  drafts cypher rule / lint / validator candidates, attaches them
  back to the lesson.

Crew is additive-only. Adding a role lands in its own brief with the
role's registry entry, the role-runner image, and a `LessonKind`
variant if needed.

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
