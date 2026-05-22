# Council target — per-trigger DiagnosticCrew composition & dispatch

**Scar:** surfaced by #608 (split-brain-hunter crew member). The
`Dreaming` bounded context declares a diagnostic crew that wakes on
triggers and writes `lessons::Lesson` records, but the mechanism by
which a `Trigger` (especially `RoutineTick`) **composes and runs a
selected crew** is undeclared and undogfooded. This concept governs
the implementation of #606 / #607 / #608 / #609; whatever the first
crew-member brief picks ad-hoc becomes the de-facto pattern the other
three copy. Per `feedback_spec_first_design`, that decision must be
locked in `specs/concepts/` prose, not buried in a brief.

**Output of this council is a PROSE EXTENSION to the existing
`specs/concepts/dreaming.md`** (the Dreaming context already OWNS this
concept — EXTEND, not CREATE). agentry's graph-specs dialect
(`specs/dialect.md`): every `##`/`###` heading must bind to a top-level
`pub struct|enum|trait|type`; design invariants are authored as `####`
prose sections explicitly marked "(not enforced by graph-specs)" — the
existing `#### Brief Composition Boundary` and `#### Trigger ingress and
reason-gating` sections are the template. **Lenses MUST NOT propose new
`##`/`###` headings unless they also name the backing pub type** — a
heading without a matching pub type breaks the zero-tolerance gate.

## §1 archaeology — what exists today (cite file:line)

- `crates/orchestrator-types/src/dreaming.rs:24` — `pub enum Trigger`
  (variants: `BriefFailed`, `GateViolation`, `FleetIdle`, `RoutineTick`).
- `:46` `pub struct MetaCaptain`; `:55` `pub struct DiagnosticCrew`.
- `crates/orchestrator-types/src/dreaming.rs` — `pub const
  SELF_DREAM_TOPOLOGY` (= `agentry-self-dream-v0`).
- `crates/orchestrator-runtime/src/meta_captain_dispatcher.rs:160`
  `route_trigger` — the routing table. `:167` `BriefFailed` arm composes
  a brief via `synthesize_meta_brief` (`:266`, a **pure**
  `(failed_brief_id, target_repo) -> Brief`) and XADDs `agentry:briefs`.
  `:214` `FleetIdle | RoutineTick | GateViolation` share an **empty-crew**
  arm — XADD a `{"crew":[]}` entry to `agentry:dreaming:dispatcher:log`,
  **no session spawn**.
- `seed/topologies/agentry-self-dream-v0.json` — single role
  `post-mortem-clusterer-agentry`, `terminal_role` = itself,
  `message_graph: []`, `max_retries: 0`.
- `seed/roles/post-mortem-clusterer-agentry-v1.json` — the one wired crew
  role-runner (template for new crew members).
- `specs/concepts/dreaming.md`:
  - `## DiagnosticCrew` (l.164) — "set of `AgentRole` values registered
    for `agentry-self-dream-v0`. Each role consumes one signal class and
    emits zero or more `Lesson` records." Crew catalog lists
    `split-brain-hunter` (l.184: runs `audit-split-brain`, emits
    `LessonKind::SplitBrain`). "Crew is additive-only. Adding a role lands
    in its own brief with the role's registry entry, the role-runner
    image, and a `LessonKind` variant if needed" (l.193-195).
  - `## MetaCaptain` (l.127) — "one event → one meta-captain session →
    zero or more Lesson records." Crew additions land "by adding match
    arms to the routing table; the routing logic stays a single match on
    the deserialized `Trigger` variant **until it grows complex enough to
    warrant a registry lookup**" (l.147-149).
  - `#### Brief Composition Boundary` (l.151) — composing a `Brief` from a
    trigger is the MetaCaptain's job, realized as a pure non-`async` fn;
    the listener never composes.
- `LessonKind::{SplitBrain,DriftFromSpec,BoyScoutDebt}` and
  `LessonStatus::Provisional` already exist (`lessons.rs`,
  `lesson_status.rs`) — REUSE.
- A topology runs a **fixed** role graph (`terminal_role` +
  `message_graph`); there is no per-invocation role selection within one
  topology.

## §2 the fork to resolve (do NOT pre-decide — argue from your lens)

How does `RoutineTick` compose and run its **multiple** registered sweep
crew members (cfdb-sweeper, graph-specs-checker, split-brain-hunter,
clean-arch-auditor), given a topology is a fixed role graph?

- **(A)** One single-role topology per crew member
  (`agentry-self-dream-<crew>-v0`); the `RoutineTick` arm composes and
  XADDs **one brief per registered routine-tick crew member**. Additive:
  a new member = new topology JSON + role-runner + one clause in the arm.
- **(B)** One shared multi-role sweep topology; `RoutineTick` composes
  **one** brief running the whole sweep crew as a graph.
- **(C)** A `Trigger → crew/topology` registry lookup (note: l.147-149
  explicitly defers a registry "until complex enough").

Settle, as prose invariants, at least:

1. Which option (or hybrid), and **WHY** from your lens.
2. **Partial-failure semantics** — one crew member failing must not sink
   the others or the tick.
3. **Lesson attribution** — each `Lesson` must trace to the crew member
   that wrote it.
4. **Where the crew roster lives** — topology JSON vs. routing-table
   match arm vs. registry — consistent with the deferred-registry stance.
5. **Consistency** with the existing `BriefFailed`/post-mortem-clusterer
   path and the **insulation discipline** (no shadow modules/crates;
   REUSE operational primitives, introduce no parallel surface).

## §3 verdict shape (write to council/crew-dispatch/<lens>.md)

- **§1 archaeology** — your lens's view of the existing surface, file:line.
- **§2 proposed spec contribution** — the exact `####` prose
  invariant(s) you'd add under `## DiagnosticCrew` / `## MetaCaptain` in
  `dreaming.md` (markdown fragments, each with a `**WHY:**` line). No new
  `##`/`###` headings unless you name the backing pub type.
- **§3 Non-negotiables** — rules you insist on; mark `CONTESTED` if you
  suspect another lens disagrees. (≥3 contested across lenses → second
  round.)

**Parallel isolation:** do NOT read other lenses' verdict files during
your run.
