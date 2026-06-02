# DDD lens — RFC-data-protection-layer

**Verdict: RATIFY-WITH-REVISIONS**

## Bounded-context / classification
- Correct: `agentry:team:*`/`agentry:role:*` → DERIVED (registry.md H1: registry owns shape, not persistence; projection of version-controlled `seed/`). `agentry:brief:{id}:trace` → AUTHORITATIVE. `agentry:delivery:*` + monitoring SQLite → DERIVED (projections of trace).
- **R1 (blocking) — mis-classification:** `agentry:brief:{id}:state` + `:state_log` + `:state_projector_cursor` are **DERIVED**, not authoritative — `brief_state_stream.md` INV-brief_state_stream-derived-projection: `(trace + cursor)` rebuilds them. Only `:trace` is authoritative. Draft §1 lumped "per-brief `:state`" under AUTHORITATIVE → implementers would back up the wrong keys.
- **R2 (blocking) — gap:** `agentry:lessons:*` is AUTHORITATIVE (`lessons.md ## LessonStore` — sole port, cross-brief synthesized patterns, no regeneration path) and entirely absent from the RFC. L3 must cover it. Also name `agentry:verdicts` (authoritative, `outcome.md`) explicitly.

## Homonyms
- "persistence adapter" (registry.md:7) — unnamed concept, prose-only, single reference. Not yet a split-brain; an unspecced seam.
- "seed" used in two senses (the `orchestrator seed` CLI op vs the `seed/` source dir) — precision gap the L1 EXTEND should resolve.

## OQ#1 — EXTEND vs CREATE: **EXTEND.**
A standalone `persistence.md` would own no H1 of its own, reference registry.md + brief_state_stream.md throughout = the "two specs owning persistence" split-brain spec-first forbids. Map: EXTEND `registry.md` (reconcile invariant: seed authoritative, Redis projection), `brief_state_stream.md` (durability policy on `:trace`), `lessons.md` (`agentry:lessons:*` AUTHORITATIVE). None blurs its host context.

## Revisions
R1 (blocking): move `:state`/`:state_log`/`:cursor` to DERIVED; only `:trace` authoritative; add `agentry:verdicts` to AUTHORITATIVE.
R2 (blocking): add `agentry:lessons:*` to AUTHORITATIVE + L3 scope.
R3: resolve §3 as EXTEND with the per-spec invariant mapping above.
R4 (advisory): L1 EXTEND specify `seed/topologies/ → agentry:team:*`, `seed/roles/ → agentry:role:*`.
