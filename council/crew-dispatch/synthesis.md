# Synthesis — per-trigger DiagnosticCrew composition & dispatch

Scar: #608 (split-brain-hunter) surfaced that the `Dreaming` context
declares a diagnostic crew but leaves undeclared **how a `Trigger`
(esp. `RoutineTick`) composes and runs a selected crew**. Lenses:
ddd, clean-arch, rust-systems, solid (the 4 architectural lenses;
the qbot trading lenses — quant-trader, business-domain — are N/A for
agentry, a fleet orchestrator with no money-path). Output: a prose
EXTENSION to `specs/concepts/dreaming.md` (the Dreaming context already
owns the concept; EXTEND, not CREATE — and agentry's graph-specs
dialect requires every `##`/`###` heading to bind to a pub type, so
invariants land as `####` prose, the existing
`#### Brief Composition Boundary` pattern).

## Convergence (unanimous across all four lenses)

- **Option A** — one single-role topology per crew member
  (`agentry-self-dream-<member>-v0`); a `RoutineTick` event composes +
  XADDs **one `Brief` per registered crew member**. Option B (shared
  multi-role sweep topology) REJECTED: a topology is a fixed role graph
  run by one session with one `max_retries` (`agentry-self-dream-v0`
  ships `max_retries: 0`), so co-located crew share a failure domain —
  one member's failure blocks the rest. Option C (registry) deferred per
  the existing `dreaming.md:147-149` stance.
- **Roster lives in the `route_trigger` match arm** — not a topology
  member list, not a seed manifest, not a runtime registry. The closed
  `Trigger` enum + `match` gives compile-checked exhaustiveness a
  registry would forfeit (silent no-op on an unregistered trigger).
- **Partial-failure isolation is structural** — separate brief lifetimes
  + per-topology retry budget; XADD failures logged WARN, never abort
  the roster loop.
- **Pure composer** — each crew brief composed by a pure non-`async`,
  no-`ConnectionManager` fn (extends the existing Brief Composition
  Boundary; mirrors `synthesize_meta_brief`).
- **Split a `Trigger` variant from the combined empty-crew arm when it
  gains crew** — `RoutineTick` splits first; `FleetIdle` /
  `GateViolation` stay in the shared empty-crew arm until they gain
  their own crew (`GateViolation`'s split must precede its first crew
  member — it reads envelope fields the others never carry). ISP.
- **No new pub types** — existing `DiagnosticCrew`, `MetaCaptain`,
  `Trigger` are sufficient; a `Trigger→crew` map type is registry shape,
  deferred.
- **Insulation** — REUSE operational primitives; no shadow modules /
  crates / parallel surfaces.

## Per-lens unique contributions

- **ddd** — aggregate-boundary framing (each crew member is an
  independent consistency boundary; co-location is a false aggregate);
  homonym sweep ("crew"/"sweep"/"dispatch"/"roster" — no split-brain,
  but "sweep" must stay under Dreaming if a type is ever coined);
  Context Mapping: dreaming is a *conformist* of brief_lifecycle's
  published `Brief`/FSM and a *published-language upstream* for lessons.
- **clean-arch** — composition-root discipline (the dispatcher stays a
  thin router; composition delegated to the pure fn); the Dependency
  Rule forbids one crew member's failure crossing into another's.
- **rust-systems** — `match` exhaustiveness as a stronger guarantee than
  a registry map; crate placement (new dispatch types → `orchestrator-
  types`, new behavior → `orchestrator-runtime`, no third crate);
  `DiagnosticCrew` is latent surface (defined, never instantiated by the
  dispatcher today).
- **solid** — SRP/blast-radius decisive against B (`max_retries: 0` +
  sequential graph); the match IS the OCP extension point the spec
  endorses; the `GateViolation` ISP split.

## Contested-resolution (no second round)

Mechanical contested-flag count was high, but on full read the genuine
deadlock count is **0** — the flags were mutual mispredictions (e.g.
ddd predicted clean-arch would push a registry; clean-arch chose the
match arm) plus mechanism-level differences that resolve by scoping:

1. **Lesson attribution mechanism** — `source_role` field on `Lesson`
   (clean-arch, rust-systems) vs. derive from the one-brief-per-member
   structure / `Lesson.evidence → Brief` (ddd, solid). All four agree
   attribution is *required*; they differ only on mechanism. `Lesson` is
   owned by the **Lessons** context (`lessons.md`), not Dreaming.
   **Resolution:** `dreaming.md` declares the *invariant* (every crew
   lesson must be attributable to its role) and **defers the mechanism**
   to `lessons.md` / the first crew brief. Dreaming does not dictate
   `Lesson`'s internal shape — bounded-context correctness (the DDD lens
   endorses this scoping). The 2-2 split is on a question outside this
   spec's context.
2. **Registry threshold** — clean-arch named "ten"; ddd + rust-systems +
   solid prefer prose-only. **Resolution:** keep the existing prose
   stance ("until complex enough"); a hard number is an unjustified
   magic constant. Majority + existing spec.
3. **Composer shape** — per-crew `synthesize_<crew>_brief` vs. one
   shared `synthesize_brief(role, trigger, envelope)`. All agree on the
   pure non-async no-ConnectionManager contract. **Resolution:** the
   spec mandates the *contract* (pure composer), not the function
   decomposition — that is an implementation detail for the first crew
   brief.

The ≥3-contested → second-round rule is a heuristic for genuine
deadlock; with the core unanimous and the three items resolved by
bounded-context scoping + majority, a second round would be ceremony.
Recorded here for the trail.
