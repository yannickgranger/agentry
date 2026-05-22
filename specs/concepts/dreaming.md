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

The four `Trigger` variants are one closed set with **one** ingress:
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
- `meta_captain_dispatcher` routes **all four** variants (no skipped
  arm) — `BriefFailed` composes + dispatches the post-mortem dream
  brief; the other three log empty-crew dispatcher events. **WHY:** a
  `Trigger` variant the dispatcher always skips is a dead, misleading
  surface (ISP).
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
variant to a crew composition. v1 routing composes + dispatches a post-mortem dream brief for `BriefFailed` (reading `failed_brief_id` + `target_repo` from the trigger envelope and minting the brief via the pure composer — see Brief Composition Boundary), and is empty-crew for `FleetIdle` / `RoutineTick` / `GateViolation` — each of those is logged to `agentry:dreaming:dispatcher:log` for audit but no MetaCaptain session is spawned yet. `dream_listener` no longer composes: it is the anti-corruption relay that translates terminal `Failed` verdicts on `agentry:verdicts` into `brief_failed` trigger events on `agentry:dreaming:triggers` (see Trigger ingress).

The dispatcher is spawned by `orchestratord` when
`AGENTRY_DREAMING__ENABLED=true`. Its cursor is persisted at
`agentry:dreaming:triggers:cursor` so a daemon restart resumes from
the last consumed entry. Crew additions land in future briefs
(#606-#609) by adding match arms to the routing table; the routing
logic stays a single match on the deserialized `Trigger` variant
until it grows complex enough to warrant a registry lookup.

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
