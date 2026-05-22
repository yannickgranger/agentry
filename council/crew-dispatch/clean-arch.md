# Clean Architecture lens — crew-dispatch council verdict

## §1 Archaeology (file:line)

### Dependency direction

`crates/orchestrator-runtime/src/meta_captain_dispatcher.rs:17-26` imports:
`orchestrator_types::dreaming::SELF_DREAM_TOPOLOGY`, `orchestrator_types::{Brief, BriefId, Budget, EscalationMode, TaskShape, Trigger, VersionedRef}`, `orchestrator_infra::redis_io::redis_value_as_str`. Direction: outer layer (runtime) depends on inner types (orchestrator-types). This is correct — no Dependency Rule violation here.

`crates/orchestrator-types/src/dreaming.rs:13` imports `crate::{RoleName, TeamName}` — pure domain types. No infra leak. Port purity holds.

### Composition root discipline

`meta_captain_dispatcher.rs:266-296` — `synthesize_meta_brief` is `pub fn` (non-async, no `ConnectionManager`), returning `Brief` from `(failed_brief_id, target_repo)`. This is the existing composition-root-as-pure-fn discipline. The dispatcher (`run_meta_captain_dispatcher`) is the single composition root for brief construction.

`meta_captain_dispatcher.rs:160-256` — `route_trigger` is the routing table. It is `async` (because it XADDs to Redis), but it delegates composition to the pure `synthesize_meta_brief`. Routing and I/O are co-located; composition is delegated to the pure fn. The invariant at `dreaming.md:151-162` is honoured.

`meta_captain_dispatcher.rs:214` — the `FleetIdle | RoutineTick | GateViolation` arm XADDs a `{"crew":[]}` log entry but spawns nothing. This is the stub that the fork must fill.

### Topology structure

`seed/topologies/agentry-self-dream-v0.json:1-16` — single-role topology: `post-mortem-clusterer-agentry`, `message_graph: []`, `terminal_role` = itself, `max_retries: 0`. A topology is a **fixed** role graph; there is no mechanism for per-invocation role selection within one topology.

`seed/roles/post-mortem-clusterer-agentry-v1.json` — substrate class `podman`, runs `post-mortem-clusterer-runner` binary. No shared state between role runners — runners communicate only through Redis streams.

### Policy accretion risk

`dreaming.md:147-149` defers registry lookup "until complex enough." The current dispatcher is 256 lines with one match on four variants. Adding four crew-member arms for `RoutineTick` remains tractable without a registry. The complexity threshold is not crossed yet.

### Partial-failure isolation gap

No partial-failure boundary exists today for multi-member crew dispatch. `BriefFailed` dispatches exactly one brief (the post-mortem brief). If `RoutineTick` dispatches N briefs — one per crew member — and brief M of N fails, the existing mechanism (cursor advance, backoff loop) does not prevent cursor advancement from consuming the next trigger event. Failure of one crew member does not block the others today because they are separate XADD operations; this must be made explicit in doctrine.

---

## §2 Proposed spec contribution

The following are `####` prose invariants intended for insertion under `## DiagnosticCrew` in `dreaming.md`. Each carries a `**WHY:**` line.

---

#### RoutineTick crew dispatch — one brief per crew member (not enforced by graph-specs)

`RoutineTick` is dispatched as **one brief per registered routine-tick crew member**, each targeting a separate single-role topology (`agentry-self-dream-<crew>-v0`). The dispatcher's `RoutineTick` arm composes and XADDs one brief per member in sequence — first brief, advance cursor — before processing the next trigger event. No shared multi-role topology is used for the sweep crew.

**WHY:** Option B (one multi-role sweep topology) violates partial-failure isolation: a single topology run can only succeed or fail atomically at the brief level; if one role in the graph fails, the topology's `max_retries` governs the whole run and the other roles are retried unnecessarily. Option C (registry lookup) is explicitly deferred at `dreaming.md:147-149` — the routing table is still tractable with four additional arms and a registry introduces a new abstraction surface requiring its own type and spec heading. Option A preserves the composition-root discipline: each brief is composed by the same pure `synthesize_*_brief` pattern already in place for `BriefFailed`, the dispatcher remains a thin match router, and each crew member's failure/success is independently observable via `agentry:verdicts`.

---

#### Partial-failure isolation for multi-brief dispatch (not enforced by graph-specs)

When the `RoutineTick` arm composes multiple briefs, the failure of one crew member's brief MUST NOT prevent the other crew members' briefs from being dispatched in the same trigger window. The arm XADDs each brief independently; XADD failures for individual briefs are logged at WARN and do not abort the loop over the crew roster. Partial dispatch (some XADDs succeed, some fail) is acceptable — the next `RoutineTick` will re-run all registered members; idempotency is achieved by crew-member-level deduplication on the lesson side, not at the dispatch level.

**WHY:** The alternative — abort the whole arm on the first XADD failure — makes the sweep brittle: a transient Redis error kills all crew members for that tick. Lesson-side deduplication (a crew member that already ran since the last tick emits no new lesson) is the correct isolation boundary because lessons carry `submitted_at` and `LessonStatus`; the dispatcher should not reason about whether a crew member already ran.

---

#### Lesson attribution invariant (not enforced by graph-specs)

Every `lessons::Lesson` record written by a crew member MUST carry the `AgentRole` name of the crew member that produced it in a `source_role` field. The dispatcher's brief payload MUST include the crew member's role name so the crew member can propagate it into every lesson it emits. A lesson without a traceable `source_role` MUST NOT be accepted by the lesson writer.

**WHY:** When multiple crew members run against the same trigger event, aggregating lessons across crew members requires per-lesson attribution. Without it, a follow-on `fence-proposer` role cannot distinguish a `SplitBrain` lesson from `split-brain-hunter` vs. `clean-arch-auditor`, and the MetaCaptain reading lessons at the next authoring session cannot weight lessons by crew member reliability.

---

#### Crew roster lives in the routing-table match arm (not enforced by graph-specs)

The set of crew members dispatched for each `Trigger` variant is encoded as a literal slice in the corresponding match arm of `meta_captain_dispatcher::route_trigger`. No separate registry type or lookup table is introduced until the routing arm exceeds ten crew members or requires dynamic (runtime-configurable) membership. At that threshold, the registry is introduced via a new `pub struct CrewRegistry` in `orchestrator-types::dreaming` with its own spec heading and backing pub type.

**WHY:** The deferred-registry stance in the spec (`dreaming.md:147-149`) names the trigger for promotion: "grows complex enough." Defining "complex enough" in doctrine prevents a future implementer from introducing a registry prematurely (adding indirection before the payoff) or too late (allowing an arm with 15 clauses to remain ungoverned). Ten crew members is the operationalised threshold — it corresponds to the point where the match arm becomes longer than the surrounding boilerplate, making the registry a net simplification rather than added complexity. Below that threshold, a match arm is more readable and has zero indirection overhead.

---

#### Consistency with BriefFailed / synthesize_meta_brief pattern (not enforced by graph-specs)

Each `RoutineTick` crew member MUST have a corresponding pure non-`async` `synthesize_<crew>_brief(role_name: &str) -> Brief` function co-located with `synthesize_meta_brief` in `meta_captain_dispatcher`. The function mints a new `BriefId` (uuidv7), targets the crew member's single-role topology, embeds the `source_role` in the payload, and carries no `ConnectionManager`. The dispatcher arm calls the composer and then performs the XADD. No inline brief construction is permitted in the arm body.

**WHY:** Without this rule, implementers copy the brief construction inline into the arm (the path of least resistance), producing: (a) untestable brief shape (cannot assert without Redis), (b) brief shape drift between crew members (each arm evolves independently), (c) violation of the `#### Brief Composition Boundary` invariant. Naming the composer function pattern explicitly closes the "where does composition live" ambiguity for future crew additions.

---

## §3 Non-negotiables

**N1 — Option A (one topology per crew member) is non-negotiable.**
Option B couples all crew members' fate to a single topology run; Clean Architecture demands that a failure in one use case not propagate to an unrelated use case. A sweep crew member is an independently deployable use case (each can be added, removed, or replaced without touching the others). Putting them in a shared topology graph collapses that independence into a horizontal slice. This is the strongest architectural finding in the analysis.

**N2 — Pure composer function per crew member is non-negotiable.**
The `#### Brief Composition Boundary` invariant is already in the spec and is already realised for `BriefFailed`. Deviation from it for `RoutineTick` crew briefs would create two patterns in the same file, invalidating the invariant as a rule. Any argument that brief construction inline in the arm is "simpler" loses to the testability argument: the brief shape is untestable without Redis if composition is inside the async arm.

**N3 — Lesson attribution (`source_role` in payload) is non-negotiable.**
Without attribution the `fence-proposer` and the MetaCaptain reading lessons cannot distinguish lesson provenance. This is an information loss that cannot be recovered post-hoc because lessons from different crew members may have identical content (e.g., two tools detecting the same drift class). CONTESTED — other lenses may consider this a data-model detail rather than an architectural boundary. It is architectural because it determines whether the lesson surface is a usable port or a write-only sink.

**N4 — Deferred registry threshold must be operationalised (ten crew members).**
Leaving "complex enough" undefined in doctrine is a deferred decision that becomes a future split-brain: each implementer applies their own threshold and the match arm / registry boundary drifts. Naming ten is a stake in the ground, not a sacred number. CONTESTED — other lenses may prefer leaving it undefined on the grounds that the council cannot predict the shape of future crew growth.

**N5 — Partial-failure isolation is non-negotiable.**
Aborting the `RoutineTick` arm on the first XADD failure is a dependency violation: it makes the dispatch of crew member M depend on the dispatch success of crew member M-1. Each crew member is an independent use case; their dispatch paths must be independent. This is directly derivable from the Dependency Rule applied to the dispatch sequence.
