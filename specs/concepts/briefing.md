# Briefing

The bounded context that owns the concept of *work being requested*. A
`Brief` is the unit of work submitted to the orchestrator — it names a team,
carries a payload and a budget, declares how it may escalate, and optionally
points at a parent brief for chain-trigger semantics. Briefing does not know
how work is executed, only how work is described. A Rust role binary
receives its brief as a single-field stdin envelope — `{"brief": { ... }}` —
so the on-wire shape stays stable as future fields (e.g. team-level
overrides) join.

## BriefId

Opaque identifier for a single brief. Prefixed (`brf_…`) so it is
distinguishable at a glance from agent ids (`agt_…`) and permit ids
(`prm_…`). Unique across the lifetime of the orchestrator.

## EscalationMode

Declares what the agent team is allowed to do when blocked: stay autonomous,
pause for supervisor input, or escalate immediately. Set per-brief; the
default is the most conservative reading.

## Budget

Per-brief limits: max tokens, max wall-clock seconds, max USD. Lifted into
each role's `WorkPermit` at dispatch time so the spawner and the permit
broker share the same numbers.

## BudgetSize

Rich enum (`S` | `M` | `L`) on the brief's budget — never a bare string or
integer at the contract layer. Resolved to `max_wall_seconds` by intake via a
const table; the reaper and every other downstream consumer only ever read
`max_wall_seconds`, never `size`.

- `S` → 1200 s — one-seam mechanical change, gated on READ surface, not diff
  LOC (a 10-LOC fix in a tangled chain is an `M`).
- `M` → 2400 s — the daemon default (`DEFAULT_WALL_CLOCK_SECONDS`,
  two-boot-aware: recon boot + write boot per attempt); also the meaning of
  size-absent.
- `L` → 3600 s — REQUIRES a non-empty `Budget.size_rationale` naming why the
  split-the-slice test does not apply. Intake rejects `L` without rationale —
  the guardrail that keeps presets from becoming budget-up-instead-of-split.

`size` and an explicit `max_wall_seconds` are mutually exclusive; intake
rejects a brief carrying both. Distinct from the per-attempt reaper accounting
(`brief_retry_budget.md`) — this is the SUBMIT-side shorthand; the reaper
never sees `size`, only the resolved seconds.

## Payload

Free-form JSON attached to the brief. The team's entrypoint role is
responsible for parsing it. Orchestrator does not interpret payload content —
it is Published Language between the submitter and the team.

## Brief

The full record: id, project (optional), topology ref, payload, budget,
escalation mode, parent brief (optional), submitter, submission timestamp.
Persisted on `agentry:briefs` as the XADD entry that starts the workflow.

A brief may also carry `cohort_labels`: an optional list of free-form strings
propagated to every agent the brief spawns. Set by the dispatching authority
(captain, officer, or human submitter); the orchestrator does not assign or
interpret them. Monitoring selectors use cohort labels to address subsets of
the agent fleet — "every coder in the self-host topology", "every agent in
phase X" — without the orchestrator having to know what those subsets mean.

A brief may also carry `redeploy_required`: a list of `RedeployTarget` values
indicating which binaries must be rebuilt after the brief merges. Empty (and
omitted on the wire) for briefs that don't touch redeployable code.

#### Brief.contract field

Optional field on Brief.Payload. When
`Brief.payload.kind.requires_contract()` is true and
`Brief.payload.contract.is_none()`, the daemon logs a WARN at intake
(B3 of the captain-doctrine slices). Existing briefs without the field
deserialize via `#[serde(default)]` with `contract: None`. A later
slice (B6) will switch the WARN to a REJECT, after evidence accrues
that captains author contracts when expected.

## RedeployTarget

Names a binary that must be redeployed after a brief merges. Variants:
`Daemon`, `OrchestratorCli`, `CaptainCli`, `RoleRunner`. Carried on
`Brief.redeploy_required` as data only — F8a defines the schema; the captain
CLI's `redeploy` subcommand (F8b) is what reads the field and runs the rebuild.
Wire form is snake_case (`daemon`, `orchestrator_cli`, `captain_cli`,
`role_runner`).

`RoleRunner` is the coarse target for any brief that touches a role-runner
binary (coder, reviewer, auditor, shipper, …). It is deliberately not
per-runner: `just redeploy` rebuilds the daemon and all role-runner binaries
atomically from one git HEAD (see `## Redeploy after merge` in the project
rules), so per-runner granularity would buy nothing while inviting a brief to
under-state which runners it touched. A runner-touching brief that omitted this
target previously had to over-state with `Daemon` to keep the operator redeploy
trigger; `RoleRunner` removes that distortion.

The data gains a second consumer with #1834 (pending-redeploy admission
hold, `orchestration.md ## BriefSequencer`): the pending-redeploy marker
carries the union of `redeploy_required` targets from the landed briefs
that requested it, so the eventual notification names what the redeploy
is for. The captain CLI's `redeploy` subcommand remains the only
executor; the marker schedules WHEN, never WHAT.

## PendingRedeploy

The pending-redeploy marker record, persisted at a single well-known
state-redis key with a canonical accessor (no hand-formatted key
literals — the `arch-ban-brief-key-literal` discipline applies to this
namespace from birth). Carries:

- the requesting session (opaque identifier, mirrors
  `Brief.submitted_by`),
- the merged base SHA the redeploy must build from,
- the union of `RedeployTarget` values from the landed briefs that
  requested it (`briefing.md ## RedeployTarget`),
- the request timestamp.

Created by a captain CLI request subcommand (the captain REQUESTS, the
daemon schedules); cleared on redeploy completion or explicit captain
cancel. While present: sequencer admission holds, in-flight briefs run
to terminal, and on `scan_inflight` quiescence the daemon emits the
notify trace event + log line naming the SHA and target union. The
daemon never executes the redeploy and never restarts itself in v0 —
the self-restart handoff is #1834's explicitly deferred hard part.

**Distinct from `## RedeployTarget`** — that names WHICH binaries a
single brief touches (per-brief data); this marker is the fleet-level
aggregation of those requests into one pending obligation.
