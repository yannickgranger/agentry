# Rust Systems lens — crew-dispatch pre-council verdict

## §1 Archaeology (file:line)

**Trigger enum** (`orchestrator-types/src/dreaming.rs:24-38`)
Four unit variants: `BriefFailed`, `GateViolation`, `FleetIdle`, `RoutineTick`. Closed, additive-only.
No fields on any variant — envelope data (`failed_brief_id`, `target_repo`) rides alongside the
tag in the JSON object, not inside the enum. This is an intentional design: the variant is the
discriminant; the envelope is the payload.

**The combined empty-crew arm** (`orchestrator-runtime/src/meta_captain_dispatcher.rs:214`)
```
Trigger::FleetIdle | Trigger::RoutineTick | Trigger::GateViolation => { /* log empty crew */ }
```
This is the scar. All three variants share one arm with identical behavior (log `{"crew":[]}`).
From a Rust exhaustiveness standpoint the `match` is complete and the compiler is silent. The
ISP smell is not type-system-visible; it is behavioral: `RoutineTick` on a full fleet has a
different *intent* than `FleetIdle` (proactive sweep vs. opportunistic sweep), yet at dispatch
time both are no-ops producing the same log entry. When crew members are added, the divergent
behaviors WILL need to split. The combined arm is a deferred tech-debt placeholder, not a design
statement.

**`DiagnosticCrew` struct** (`orchestrator-types/src/dreaming.rs:55-57`)
`pub struct DiagnosticCrew { pub roles: Vec<RoleName> }`. Zero call sites in orchestrator-runtime;
used only in lib.rs re-export (`orchestrator-types/src/lib.rs:36`). The struct exists in types but
is never instantiated in the dispatcher. The dispatcher composes `Brief` directly. `DiagnosticCrew`
is latent surface — it is the correct type for documenting a crew, but the dispatcher doesn't
currently build one before dispatching.

**`synthesize_meta_brief`** (`meta_captain_dispatcher.rs:266-296`)
Pure fn, `(failed_brief_id, target_repo) -> Brief`. Hardwires `SELF_DREAM_TOPOLOGY` const. No
per-crew-member topology name appears here — there is a single topology for the BriefFailed path.

**Existing topology** (`seed/topologies/agentry-self-dream-v0.json`)
One role (`post-mortem-clusterer-agentry`), `message_graph: []`, `terminal_role` = itself.
Topology is a fixed role graph; there is no per-invocation role selection — the runner that boots
the topology runs exactly that role.

**Role-runner pattern** (`seed/roles/post-mortem-clusterer-agentry-v1.json`)
A podman-substrate role that mounts a compiled binary. Each new crew member = new role JSON +
compiled runner binary + `just <name>-runner-binary` after merge.

**Crate boundary**: `orchestrator-types` is pure data (no async, no Redis). `orchestrator-runtime`
depends on it and holds all dispatch logic. No third crate exists for dreaming-specific types. Any
new pub types for crew dispatch belong in `orchestrator-types`; any new dispatch behavior belongs
in `orchestrator-runtime`. There is no orphan-rule or cross-crate coherence issue here because
both crates are in the same workspace and the dispatch logic owns both sides.

---

## §2 Proposed Spec Contribution

The following prose fragments extend `specs/concepts/dreaming.md` under `## DiagnosticCrew` and
`## MetaCaptain`. They are `####` invariant sections (not enforced by graph-specs) per the
existing template. No new `##`/`###` headings are proposed because no new top-level pub types are
required; the existing `DiagnosticCrew` struct and `Trigger` enum are sufficient.

---

#### Crew composition and per-trigger dispatch (not enforced by graph-specs)

Each `Trigger` variant dispatches to a **distinct set of crew members** selected by the
`route_trigger` routing table in `meta_captain_dispatcher`. The routing table is the single
authoritative map from variant to brief composition — no second map, no per-crew registry, no
dynamic lookup. Each arm produces zero or more calls to a pure brief-composer function; the
compositor for each crew member accepts the trigger envelope and returns a `Brief` pointing at
that member's single-role topology.

**WHY:** A registry lookup defers the compiler's exhaustiveness guarantee to runtime. A `match`
on `Trigger` fails to compile when a new variant is added without a routing arm, forcing the brief
author to consciously decide what that trigger dispatches. A registry lookup silently does nothing
for an unregistered trigger — the failure mode is a trigger that fires but produces no crew work,
invisible until ops review the dispatcher log. The spec explicitly defers a registry "until complex
enough" (l.147-149); that threshold is not met by four variants.

#### Per-trigger topology isolation (not enforced by graph-specs)

Each `RoutineTick` crew member dispatches its own `Brief` referencing its **own single-role
topology** (`agentry-self-dream-<crew>-v0`). One `RoutineTick` event produces N briefs, one per
registered routine-tick crew member. `FleetIdle` follows the same pattern when its crew is
registered. `BriefFailed` retains the existing single-topology model (`agentry-self-dream-v0`)
because the post-mortem crew always runs as one unit against one failed brief.

**WHY (compilation and partial-failure semantics):** A topology is a fixed role graph executed by
a single session. If N crew members share one multi-role topology, a failure in any one role
poisons the topology session for all others — there is no per-role isolation without a topology
boundary. Separate single-role topologies give each crew member an independent session, an
independent failure domain, and an independent retry budget (`max_retries` per topology JSON). A
partial tick failure (cfdb-sweeper crashes) does not prevent the graph-specs-checker from
completing. Compositing N briefs from one tick arm is a two-line loop in `route_trigger`; the
cost is zero.

**WHY (additive growth):** Adding a crew member to `RoutineTick` means: new topology JSON file +
new role JSON file + new compiled runner binary + one clause added to the `RoutineTick` arm. The
arm grows linearly with crew size but never branches on crew identity — it is a flat fan-out, not
a nested match. Removing a member is the reverse. No existing arm changes. This is the same
additive model the spec establishes for `BriefFailed` / `post-mortem-clusterer`.

#### Lesson attribution per crew member (not enforced by graph-specs)

Every `Lesson` emitted by a crew member MUST carry a `source_role: RoleName` field identifying
the crew member that produced it. The brief composer for each crew member embeds the role name in
the `Brief.payload` alongside the trigger envelope fields; the crew member runner extracts it and
stamps each `Lesson` before writing. No post-hoc attribution by the dispatcher is permitted —
attribution happens at lesson creation, not at aggregation time.

**WHY:** Multiple crew members may emit the same `LessonKind` (e.g. both `cfdb-sweeper` and
`graph-specs-checker` may emit `LessonKind::DriftFromSpec`). Without `source_role`, a consumer
cannot distinguish them, cannot filter by crew member, and cannot correlate a lesson back to the
runner log. Attribution at creation is a one-field cost; retroactive attribution requires a join
across stream cursors.

#### Crew roster lives in the routing table, not in seed data (not enforced by graph-specs)

The set of crew members registered for each `Trigger` variant is declared as match arms in
`meta_captain_dispatcher::route_trigger`, not in a topology JSON file, a seed manifest, or a
runtime registry. Topology JSON files declare the role graph for **one** single-role topology;
they do not enumerate which other topologies fire on a given trigger. The routing table is the
authoritative answer to "which crew runs on `RoutineTick`?".

**WHY:** Topology JSON is role-graph data consumed by the session runner. It has no knowledge of
which trigger fires it — that coupling belongs in the dispatcher. Placing crew membership in seed
data would create a second source of truth: the routing arm would still need to know which
topologies to XADD briefs for. The routing table alone, with a `match` + loop, keeps the
answer in one place and compile-checks it.

#### Consistency with the BriefFailed / post-mortem-clusterer path (not enforced by graph-specs)

New routine-tick crew members follow the same operational pattern as `post-mortem-clusterer`:
one role JSON, one topology JSON with `terminal_role` = that role and `message_graph: []`,
one compiled runner binary installed via `just <role>-runner-binary`. The brief composer for
routine-tick crew members mirrors `synthesize_meta_brief` in structure (pure fn, no
ConnectionManager, no async) but is named per crew member and receives the `RoutineTick` envelope
instead of `failed_brief_id` + `target_repo`. The `brf_dream_` id prefix is shared across all
dream briefs regardless of trigger.

**WHY:** Insulation discipline (dreaming.md l.197-210) — no shadow modules, no parallel crates,
no parallel surfaces. A parallel composer hierarchy or a dispatcher-level "strategy" abstraction
would introduce shadow surface. Flat, named pure functions in the same module reuse the
established pattern without branching the type tree.

---

## §3 Non-negotiables

1. **Option A (one single-role topology per crew member, N briefs per tick).** CONTESTED: option B
   (one shared multi-role topology) may appear more economical in session overhead. The partial-
   failure isolation argument against B is architectural: a shared topology couples N crew members
   into one failure domain with no per-member retry. Until the topology runner supports per-role
   retries within one session, B is a correctness hazard masquerading as an efficiency gain.

2. **The Rust `match` on `Trigger` must remain exhaustive with distinct arms for each variant.**
   The combined `FleetIdle | RoutineTick | GateViolation` arm MUST be split when any of those
   variants gains a crew member. The combined arm is a placeholder; merging distinct behaviors
   into it is an ISP violation that silences the compiler's exhaustiveness check. CONTESTED:
   other lenses may prefer keeping the combined arm and dispatching per-member inside it. That
   is acceptable for the arm body but not for the arm pattern — `RoutineTick` and `FleetIdle`
   must not share an arm once their crew diverges, because each arm is the gating condition for
   "is this trigger handled?", not just a loop body.

3. **No new pub types needed in `orchestrator-types`.** The existing `DiagnosticCrew`,
   `MetaCaptain`, and `Trigger` are sufficient. `DiagnosticCrew` does not need to grow to a
   `HashMap<TriggerVariant, Vec<RoleName>>` — that is registry shape and the spec defers registry.
   If a future brief author adds a `TriggerCrew` mapping type, it belongs in `orchestrator-types`
   (no new crate needed); but the council should not mandate it now.

4. **Lesson attribution is a hard invariant, not a convention.** `source_role: RoleName` on
   `Lesson` (or inside `Lesson.metadata`) is non-negotiable. Without it the lesson stream is
   unattributable at aggregation time. This may require a `Lesson` struct field change — if so,
   the brief that registers the first routine-tick crew member must land that field. CONTESTED:
   another lens may argue `LessonKind` already implies the source. It does not when two crew
   members share a `LessonKind`.

5. **Pure brief composers per crew member — no async, no ConnectionManager.** This is the
   existing `Brief Composition Boundary` invariant (dreaming.md l.151-162) applied to all new
   crew members, not just `post-mortem-clusterer`. CONTESTED if another lens proposes inline
   brief construction inside `route_trigger` rather than named pure functions. Inline construction
   is acceptable for trivial cases but violates the testability invariant: the peer test suite
   drives `synthesize_meta_brief` directly without Redis; new crew composers must be testable the
   same way.
