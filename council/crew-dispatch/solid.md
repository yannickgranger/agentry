# SOLID / Component Principles Lens — DiagnosticCrew composition & dispatch

## §1 Archaeology (file:line)

**SRP — current state:**

`meta_captain_dispatcher.rs:160-255` (`route_trigger`) currently conflates three
distinct responsibilities within the `RoutineTick | FleetIdle | GateViolation`
arm (`:214`):

1. **Trigger classification** — deciding which crew members respond to this trigger
   variant. Today that decision is implicit in the shared arm: all three variants
   get `{"crew":[]}`. When crew members are registered, this decision expands.
2. **Crew roster enumeration** — knowing the set of `RoleName` values bound to
   a given trigger variant.
3. **Brief composition and dispatch** — calling `synthesize_meta_brief` (`:266`)
   and XADDing `agentry:briefs`.

For `BriefFailed` (`:167-212`), responsibilities 2 and 3 are merged in one arm:
envelope parsing, crew selection (implicit — always `post-mortem-clusterer`), and
dispatch happen inside `route_trigger` with no boundary between "which crew" and
"what to dispatch." This works today because there is exactly one crew member for
`BriefFailed` and zero for the others. Adding multiple members exposes the
conflation.

**OCP — additive growth analysis:**

- Option A (one topology per crew member, one clause per arm): each new crew
  member adds a clause to the `RoutineTick` arm inside `route_trigger`. That IS
  modification of `route_trigger`. Whether this violates OCP depends on where the
  "closed" boundary is drawn. If `route_trigger` is the extension point (a
  switch/match that grows by design), this is permissible additive modification —
  the match arm IS the extension mechanism the spec at `dreaming.md:147-149`
  explicitly endorses ("adding match arms to the routing table"). The spec document
  explicitly calls this the intended growth path. OCP is not violated if the
  match is the declared extension point.
- Option B (one shared multi-role topology): adding a crew member to the topology
  graph requires modifying `agentry-self-dream-v0.json` — its `roles` and
  `message_graph` arrays. This is also modification, but at a data level rather
  than code level. However, the topology graph is a fixed execution sequence; it
  cannot express "run all roles independently and isolate failures."
- Option C (registry): open for extension at the call site, closed for
  modification of `route_trigger`. But `dreaming.md:147-149` explicitly defers
  this: "until it grows complex enough to warrant a registry lookup."

**ISP — combined arm analysis:**

`route_trigger` at `:214` uses one arm `FleetIdle | RoutineTick | GateViolation`.
These three variants have meaningfully different crew signatures:

- `FleetIdle` — runs opportunistic sweeps (cfdb-sweeper, graph-specs-checker,
  split-brain-hunter) when no active work blocks.
- `RoutineTick` — runs scheduled proactive sweeps (all four routine crew members)
  regardless of fleet load.
- `GateViolation` — reacts to a specific `ReviewFinding`; the remediation crew is
  structurally distinct (it needs the `failed_brief_id` or `gate_violation_id`
  from the envelope, not a static roster).

Collapsing these into one arm is an ISP smell at the `Trigger` interface: consumers
of `Trigger::GateViolation` need envelope fields that `RoutineTick` and `FleetIdle`
do not carry. Keeping them merged will force the shared arm to conditionally inspect
envelope fields, violating the principle that each variant's handler depends only on
the fields that variant carries.

**LSP — crew member substitutability:**

`dreaming.rs:50-57` (`DiagnosticCrew`) and `dreaming.md:166` define each crew member
as "consumes one signal class and emits zero or more `Lesson` records." This is the
LSP contract. The five planned crew members in `dreaming.md:177-191` all fit this
contract: each takes a trigger-bound input, runs a tool, and emits
`LessonKind::*`. The `post-mortem-clusterer-agentry-v1.json` role confirms: it
reads from Redis (the signal), writes Lessons, and has no output back into `agentry:briefs`.
LSP is not threatened by adding crew members — they are all substitutable as "a
role that consumes one signal and emits Lessons." The topology graph is fixed
(`message_graph: []`), so each crew member is already isolated from the others.

**CRP / CCP — roster vs dispatch:**

The crew roster (which `RoleName` values respond to which `Trigger` variant) and
the dispatch mechanism (composing + XADDing a `Brief`) are currently co-located in
`route_trigger`. They change for different reasons:
- The crew roster changes when a new brief (#607/#608/#609) ships a new crew member.
- The dispatch mechanism changes when the `Brief` struct, signing requirements, or
  stream topology changes.
These are separate change axes. CCP says they should not be in the same function if
they change independently. However, the current impl has zero dispatch for three of
four variants — so the split has not materialized yet.

**Partial-failure concern (SRP / blast-radius):**

Option B (one multi-role topology) processes crew members in a fixed role graph
sequence. A panic or Redis failure in crew member N blocks crew members N+1 through
M. Topology's `max_retries: 0` (confirmed in `agentry-self-dream-v0.json:13`) means
no recovery at the topology level. This is the decisive SRP / blast-radius argument
against B.

Option A (one topology per crew member, one brief per invocation) gives each crew
member its own `max_retries`, its own supervisor budget, and its own brief lifecycle.
A failure in `split-brain-hunter` does not prevent `cfdb-sweeper` from completing.
This is hard SRP alignment: each brief has exactly one reason to fail.

**Lesson attribution:**

Under Option B, lessons from multiple crew members land on the same stream (or at
best on separate streams but under one brief `id`). Tracing a lesson back to the
crew member requires inspecting the lesson body, not the brief envelope. Under Option
A, each lesson is written under a brief that was dispatched for exactly one crew
member — attribution is structural, not content-dependent.

---

## §2 Proposed spec contribution (#### prose fragments)

The following two `####` invariants extend `## DiagnosticCrew` and `## MetaCaptain`
in `dreaming.md`. Both are `####` (not enforced by graph-specs). No new `##`/`###`
headings are proposed; the existing `DiagnosticCrew` and `MetaCaptain` headings
bind to `pub struct DiagnosticCrew` (`:55`) and `pub struct MetaCaptain` (`:46`),
which are the correct backing pub types.

---

### Fragment A — under `## DiagnosticCrew`

```
#### Crew-to-trigger binding and one-brief-per-member dispatch (not enforced by graph-specs)

Each `DiagnosticCrew` role is bound to exactly one `Trigger` variant. The binding
is declared as a clause inside the `route_trigger` match arm for that variant (the
match IS the extension point per `## MetaCaptain`). A new crew member landing in its
own brief (#607-#609) adds exactly one clause to the arm for its target variant; it
never touches other arms.

**WHY (SRP):** each brief has exactly one reason to fail. Dispatching one brief per
crew member means a failure in one sweep tool (e.g. a `cfdb extract` panic) cannot
cancel or corrupt the lesson output of another (e.g. `graph-specs check`). Blast
radius is one crew member per brief.

**WHY (Lesson attribution):** a lesson's `brief_id` is its structural attribution.
One crew member per brief makes attribution derivable from the brief envelope alone,
without inspecting the lesson body.

The `RoutineTick` arm in `route_trigger` composes and XADDs one `Brief` per
registered routine-tick crew member (one XADD per role), each brief targeting a
distinct single-role topology (`agentry-self-dream-<crew>-v0`). Partial-failure
isolation is topology-level: each crew-member topology carries its own `max_retries`
and supervision budget.

The deferred-registry stance (see `## MetaCaptain`) applies: the match arm IS the
crew roster until the roster grows complex enough to warrant a registry lookup.
```

---

### Fragment B — under `## MetaCaptain`

```
#### GateViolation crew isolation (not enforced by graph-specs)

`Trigger::GateViolation` MUST be split from the `FleetIdle | RoutineTick` arm
before any crew member is registered for it. `GateViolation` requires an envelope
field (`gate_violation_id` or equivalent) that `FleetIdle` and `RoutineTick` do
not carry; keeping them merged forces the shared arm to conditionally read optional
envelope fields that two of its three variants never set — an ISP violation at the
`Trigger` interface.

**WHY (ISP):** a handler that tests for an envelope field that its trigger variant
never carries has acquired a dependency it does not use. Each arm in `route_trigger`
must depend only on the fields and invariants of the trigger variant it handles.

When a `GateViolation` crew member is first registered (#606 or a successor), the
split MUST precede the crew registration in the same brief or a precursor brief.
Before that brief, the three-way shared arm is acceptable because the behavior
("log empty-crew event, no spawn") is identical regardless of which variant fired.
```

---

## §3 Non-negotiables

1. **Option A (one topology per crew member, one brief per invocation).**
   Option B (shared multi-role topology) is REJECTED on SRP / blast-radius grounds:
   `max_retries: 0` plus a sequential role graph means one crew member's failure
   blocks all subsequent members. This is not a style preference — it is a
   structural guarantee that must hold before any crew member is wired. Option C
   (registry) is deferred per spec (`dreaming.md:147-149`); it is not foreclosed
   but is not required today.

2. **`GateViolation` MUST be separated from the `FleetIdle | RoutineTick` arm
   before any `GateViolation` crew member is registered.** The current three-way
   shared arm is acceptable only while all three produce identical behavior
   (empty-crew log). Leaving them merged when `GateViolation` needs envelope fields
   is an ISP violation that will corrupt both the arm's interface and the crew
   dispatch logic. **CONTESTED** — a DDD or clean-arch lens might defer this
   split until the envelope field is actually needed, on YAGNI grounds. My
   position: the split is cheap now and the cost of leaving it merged is structural
   technical debt on a published trigger contract.

3. **Each `RoutineTick` crew member MUST produce its `Lesson` records under a
   brief id that is unique to that crew member's invocation.** No shared brief
   ids across crew members. Attribution must be structural (brief envelope), not
   content-dependent (parsing lesson body). This follows from LSP — all crew members
   are substitutable as "emits Lessons under a brief id" — and the one-brief-per-
   member rule in Non-negotiable 1.

4. **No new `pub` type beyond the crew-member topology JSON seed files and
   matching role-runner registrations.** The `DiagnosticCrew` struct at
   `dreaming.rs:55` already holds `Vec<RoleName>` — it is the correct runtime
   carrier of the crew roster. No parallel `RoutineCrewRegistry` struct, no new
   trait, no new enum. Adding a type here would be a CRP violation: consumers of
   the dreaming module depend on `DiagnosticCrew`; a parallel registry type forces
   them to depend on something they do not reuse.

5. **The composer for routine-tick briefs MUST be a pure non-`async` function with
   the same shape as `synthesize_meta_brief` (`dreaming.rs` function or sibling
   in `meta_captain_dispatcher.rs:266`).** The Brief Composition Boundary invariant
   (`dreaming.md:151-162`) applies to all crew dispatch paths, not just
   `BriefFailed`. A pure composer guarantees the brief shape is testable without
   Redis. **CONTESTED** — a Rust-systems lens might argue for a shared
   `synthesize_brief(crew_member: &RoleName, trigger: &Trigger, envelope: &Value) -> Brief`
   to reduce repetition across the arms. I endorse that shape; what I insist on is
   the non-`async`, no-`ConnectionManager` contract.
