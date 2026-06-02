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

## Round 2 (2026-06-03) — corrected RFC re-validation

**Verdict: RATIFY. OQ-R2: (a) DEFER. New revisions: none.**

All three round-2 deltas hold under DDD scrutiny:
- §1 delivery/SQLite/`:state` recovery via existing projector trace-replay is doctrine-correct
  — `brief_state_stream.md` INV-brief_state_stream-derived-projection makes the state stream a
  derived projection; `agentry:delivery:*` is a best-effort side-effect of the authoritative
  trace write. No new layer, no context blur.
- L1 team-only scope is a code fact, not a design gap: `save_role` (`redis_io.rs:418`) is plain
  `SET` (overwriting) with no NX twin; `register_team_strict` (`redis_io.rs:450`) is the atomic
  SET-NX variant. Verified.
- The EXTEND ledger documenting BOTH `seed/topologies/→team:*` and `seed/roles/→role:*` while
  reconciling only teams is doctrine-clean — the ledger records the full spec-first mapping
  surface (round-1 R4, now applied to `registry.md`); narrowing the runtime scope to teams is
  honest, not a split-brain.

**OQ-R2 (a):** team registry and role registry are separable sub-contexts within the Registry
H1 — `TeamTopology` is the dispatch aggregate (fetched at submit by `fetch_team`), `AgentRole`
is a catalog record referenced via `RoleRef`. Distinct lifecycles; the incident was a missing
team key with no role-heal motivation today. Folding a CREATE in would contradict the
council-ratified EXTEND-only decision. The asymmetry is a real ownership distinction.
