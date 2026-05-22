# DDD Lens Verdict — per-trigger DiagnosticCrew composition & dispatch

## §1 Archaeology

### Bounded Context Map

Three bounded contexts are load-bearing for this decision:

**Dreaming** (`specs/concepts/dreaming.md`, `crates/orchestrator-types/src/dreaming.rs`)
— owns `Trigger`, `MetaCaptain`, `DiagnosticCrew`, `SELF_DREAM_TOPOLOGY`. This is the
self-improvement loop context. Its ubiquitous language is "crew", "trigger", "meta-captain
session", "lesson". The aggregate root for the dispatch unit is `MetaCaptain` — one trigger
event → one MetaCaptain session → zero or more Lessons. `DiagnosticCrew` is the crew
catalog; it names which roles exist but does NOT own the composition decision (that belongs
to `MetaCaptain`'s dispatcher).

**Brief Lifecycle** (`specs/concepts/brief_lifecycle.md`)
— owns `Brief`, `BriefState`, `BriefEvent`, `WalkConfig`, `TeamTopology`, `Verdict`.
Relationship to Dreaming: `brief_lifecycle` is the **published language** upstream;
dreaming is a **conformist consumer** that runs briefs through the same FSM without
translating `BriefState` into a private state type. Confirmed at
`brief_lifecycle.md:532-548` ("Context Mapping — brief_lifecycle → dreaming: pattern:
published_language").

**Lessons** (`specs/concepts/lessons.md`)
— owns `Lesson`, `LessonKind`, `LessonStatus`, `LessonStore`. Dreaming PRODUCES lessons;
the operational captain CONSUMES them. This is a **published language** boundary in the
other direction: lessons are the outputs of the dream arc.

### Homonym / Synonym Report

**"crew"** — the term appears in:
- `dreaming.rs:55` as `pub struct DiagnosticCrew { pub roles: Vec<RoleName> }` (the
  catalog of diagnostic agent roles)
- `meta_captain_dispatcher.rs:219` as `"crew": Vec::<String>::new()` (the empty-crew log
  payload field, a JSON annotation)
- `dreaming.md:166` prose ("set of `AgentRole` values")

These are three uses of the same concept — no homonym split-brain. `DiagnosticCrew` is the
type; `crew` in the log payload is an informal annotation. The concept is owned solely by
Dreaming.

**"sweep"** — appears in target.md §2 prose ("routine-tick sweep crew members"). Does NOT
appear as a `pub` type anywhere in the codebase. The word is informal; there is no
`Sweep` type, no `SweepCrew` type. This is a NAMING RISK: if implementers coin a `Sweep`
struct or `SweepTopology`, it must live under Dreaming, not as a parallel context.

**"dispatch"** — appears in `meta_captain_dispatcher` (the routing component) and also
informally in the captain CLI (`captain dispatch`). These are two distinct uses:
- Dreaming's `dispatch` = XADD a `Brief` onto `agentry:briefs`
- Operational `dispatch` = captain CLI sends a brief to the captain topology

Not a split-brain (different bounded contexts with the same verb), but worth noting for
ubiquitous language hygiene. The dispatcher's naming is clear enough.

**"roster"** — used only in target.md's option framing, not in any pub type or spec prose.
Resolving where the roster lives is the core question.

### Topology Constraint (load-bearing structural finding)

`seed/topologies/agentry-self-dream-v0.json:1-16` reveals the critical structural
constraint: a topology is a **fixed role graph** (`terminal_role` + `message_graph: []` +
`max_retries: 0`). There is no per-invocation role selection. A single multi-role sweep
topology (option B) requires the topology's `message_graph` to enumerate all crew
members statically. Adding crew member N+1 means editing the topology JSON — this is a
**shared kernel** smell if every crew member's brief must update the same topology file.
It couples the addition of one role to the presence of all others.

### Aggregate Boundary Finding

From a DDD aggregate-boundary lens:
- `MetaCaptain` is one aggregate root per trigger event. "One event → one meta-captain
  session" (`dreaming.md:134`). This is the invariant boundary.
- Each `RoutineTick` crew member (cfdb-sweeper, graph-specs-checker, split-brain-hunter,
  clean-arch-auditor) represents an **independent** consistency boundary. A cfdb-sweeper
  and a graph-specs-checker have no shared state, no cross-member invariant, and no
  cross-member failure coupling. They are independent aggregates of work.
- Running them inside a single topology would co-locate independent aggregates, violating
  the DDD principle that an aggregate is the smallest unit of consistency enforcement.

---

## §2 Proposed Spec Contribution

### Option chosen: A (one topology per crew member, N briefs per RoutineTick)

**WHY (from DDD lens):** Independent aggregates must not share a consistency boundary.
Each routine-tick crew member (cfdb-sweeper, graph-specs-checker, split-brain-hunter,
clean-arch-auditor) operates on independent data (different audit tools, different input
streams), produces independent `Lesson` records, and has no cross-member invariants. They
are separate aggregates of diagnostic work. Option B (single multi-role topology) would
co-locate independent aggregates, creating false coupling: one crew member's topology
registration change bleeds into all others' brief composition, and failure of one node
in the walk can gate or fail the whole sweep when no cross-member invariant justifies
that coupling.

Option C (registry lookup) is correctly deferred — `dreaming.md:147-149` records "until
it grows complex enough to warrant a registry lookup." From a DDD lens, a registry is
warranted when the mapping from trigger to crew cannot be expressed as a flat match arm
(i.e., when the set of possible compositions is open or dynamically configured). With 4
known crew members and a closed `Trigger` enum, a match arm is the right primitive. A
registry at this stage would be an abstraction prematurely promoted to a bounded context.

**Exact `####` prose fragments to add under `## DiagnosticCrew` in `dreaming.md`:**

```markdown
#### RoutineTick crew dispatch — one brief per member (not enforced by graph-specs)

When `Trigger::RoutineTick` fires, the MetaCaptain dispatcher composes
and XADDs **one `Brief` per registered routine-tick crew member**, each
targeting its own single-role topology (`agentry-self-dream-<member>-v0`).
Crew members are dispatched independently: cfdb-sweeper,
graph-specs-checker, split-brain-hunter, and clean-arch-auditor each run
as a separate `agentry:briefs` entry. **WHY:** each crew member is an
independent diagnostic aggregate — no cross-member invariant, no shared
state, no reason a cfdb failure should gate a graph-specs check. A
single multi-role sweep topology would co-locate independent aggregates
and create false coupling at the topology-registration layer (adding
crew member N+1 would require editing the shared topology file, making
the addition of one role structurally dependent on all others).

Adding a new routine-tick crew member follows the same additive brief
path as `DiagnosticCrew` at large: one brief adds the topology JSON,
the role-runner, and one new `synthesize_<member>_brief` pure composer
fn; the `RoutineTick` arm in `route_trigger` gains one `xadd` call.
The routing table remains a flat match arm — a registry lookup is
deferred until the set of compositions is open or dynamically configured,
which the current closed `Trigger` enum does not warrant.
```

**Exact `####` prose fragments to add under `## DiagnosticCrew` in `dreaming.md`:**

```markdown
#### Partial-failure isolation (not enforced by graph-specs)

One crew member failing its brief MUST NOT prevent other routine-tick
crew members from running or completing. Because each member dispatches
as an independent `Brief` with its own lifecycle, failure isolation is
structural: the `RoutineTick` arm XADDs N independent `agentry:briefs`
entries; each runs through its own FSM independently. The dispatcher
does not wait for any member's outcome before XADDing the next. A
post-mortem for a failed crew member's brief is handled by the
`BriefFailed` arm, same as any operational brief. **WHY:** a routine
sweep whose insight delivery depends on every crew member succeeding
would degrade to the weakest crew member's reliability; structural
independence eliminates that coupling.
```

**Exact `####` prose fragments to add under `## DiagnosticCrew` in `dreaming.md`:**

```markdown
#### Lesson attribution (not enforced by graph-specs)

Every `Lesson` emitted by a routine-tick crew member MUST carry the
emitting role's name as the `submitted_by` field of the brief that
produced it (the brief is the attribution carrier). A `Lesson` without
traceable crew authorship is opinion, not fleet-evidence — the same
invariant as `Lesson.evidence: Vec<BriefId>` being non-empty. The
attribution chain is: `Lesson.evidence[i]` → `Brief.submitted_by` →
crew member role name. No separate attribution field is needed; the
existing `Lesson.evidence` + `Brief.submitted_by` carry it.
**WHY:** lessons are consumed by `captain ground` at planning time;
a lesson claiming "split-brain found" must be attributable to the
`split-brain-hunter` role, not to an anonymous sweep, so the captain
can assess the evidence quality and the fence-proposer can target the
right tool.
```

**Exact `####` prose fragment to add under `## MetaCaptain` in `dreaming.md`:**

```markdown
#### RoutineTick roster ownership (not enforced by graph-specs)

The crew roster for `RoutineTick` lives in the `route_trigger` match
arm — the same single match on `Trigger` variant that owns all other
routing decisions. It is NOT a registry, NOT a topology-level member
list, NOT a dynamic config key. Each crew member is a named call to
a pure `synthesize_<member>_brief(at: &str) -> Brief` composer fn
(same pattern as `synthesize_meta_brief` for `BriefFailed`). The match
arm is the single source of truth for which crew runs on which trigger.
**WHY:** the `Trigger` enum is closed; the routing is a closed match
on that enum; adding a new crew member is one brief (topology JSON +
role-runner + one pure composer + one XADD call in the match arm).
Hoisting this into a registry or a topology-level member list before
the match arm grows unmanageable is premature indirection that
multiplies surfaces without adding consistency enforcement.
```

---

## §3 Non-negotiables

1. **Option A only — independent brief per RoutineTick crew member.**
   Option B (single multi-role sweep topology) is forbidden by the aggregate-boundary
   principle: independent aggregates must not share a consistency boundary. A topology
   is a consistency envelope; co-locating independent crew members inside one topology
   creates false coupling at the registration layer.
   **(CONTESTED — the Rust Systems lens may prefer B for operational simplicity and
   reduced topology proliferation. The DDD counter: topology proliferation is the
   correct structure when the work units are genuinely independent.)**

2. **Roster ownership stays in the match arm, not a registry or topology-level list.**
   The `Trigger` enum is closed. `dreaming.md:147-149` explicitly defers the registry
   "until complex enough." A registry is a bounded context primitive warranted by
   open-ended composition; a closed 4-variant enum routing table is not open-ended.
   Premature registry introduction = premature bounded context promotion.
   **(CONTESTED — the Clean Arch lens may push for a registry as the correct
   abstraction boundary. DDD counter: the correct boundary is the match arm on a closed
   type, same as how `handle()` in brief_lifecycle routes on closed `BriefEvent` variants
   without a registry.)**

3. **Partial failure is structural, not contractual.**
   Isolation must be enforced by separate `Brief` lifetimes, not by try/catch wrapping
   in a shared topology node. A spec invariant that says "member failures are isolated"
   without a structural mechanism is unenforceable. Option A provides the mechanism
   for free.
   *(Not contested — any option that dispatches independent briefs satisfies this.)*

4. **Lesson attribution MUST use existing `Lesson.evidence` + `Brief.submitted_by`.**
   No new attribution field, no parallel provenance surface. The `LessonStore` spec
   (`lessons.md:82-86`) already names `evidence: Vec<BriefId>` as non-negotiable.
   Adding a separate `crew_member: RoleName` field on `Lesson` would be split-brain
   against `Brief.submitted_by`.
   *(Not contested — REUSE over CREATE; no new pub type needed.)*

5. **`synthesize_<member>_brief` pure fns are the Brief Composition Boundary extension.**
   Each new RoutineTick crew member gets its own pure `(at: &str) -> Brief` composer fn
   in `meta_captain_dispatcher`, following the established `synthesize_meta_brief` pattern
   (`meta_captain_dispatcher.rs:266`). No async, no `ConnectionManager`. The dispatcher
   invokes them and XADDs; the listener never composes. This is a REUSE of the existing
   Brief Composition Boundary invariant (`dreaming.md:151-161`), not a new contract.
   *(Not contested — this is the existing invariant applied additively.)*
