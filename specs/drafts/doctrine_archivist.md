---
status: draft
code_landing_pr: null
promote_into: specs/concepts/memory.md
promote_as: "## DoctrineArchivist (in the Memory bounded-context concept doc the doc-memory-doctrine promotion establishes) — hard-coupled to its backing pub type / role, landed in the same PR"
realizes: "#1479 (archivist homonym, doc-memory-doctrine precondition B2); promoted by the doc-memory-doctrine spec-promotion (RFC docs/rfc/RFC-doc-and-memory-doctrine.md, #1475)"
---

The L1 doctrine archivist. **Bounded context: Memory** (decomposed by
*authority*, not temperature — `docs/2026-05-28-memory-architecture.md`). This
concept is staged here, not in `specs/concepts/`, because the Memory bounded
context has no concept doc yet: the doc-and-memory-doctrine is still an RFC
(`docs/rfc/RFC-doc-and-memory-doctrine.md`, #1475), unpromoted. The realizing
promotion `git mv`s this draft into the Memory concept doc **with its backing
type / role** in the same PR (per `specs/dialect.md ### Drafts`).

It is staged here — rather than mis-homed under `captain_ground.md` — because
`captain ground` is a **consumer** of re-derived facts (`## SpecMatch` is its
crude substring-grep over the corpus), not the **owner** of the re-derivation
role. Ownership is a Memory-context question, and Memory owns it.

## DoctrineArchivist

An **L1 (derived-index)** memory role: it re-derives the canonical CONCEPT —
"what is the ratified meaning of a term, right now?" — from the
`specs/concepts/` corpus and the RFCs, **on demand**, and never stores a
curated digest. Per `docs/2026-05-28-memory-architecture.md ## Roles are the L1
operational mechanism`, a safe "memory" is not an accumulating store but a role
that re-derives from an authoritative source on demand and caches with a
re-derive-on-miss discipline. It is one of three L1 re-derivers in the Memory
architecture, alongside the backlog archaeologist (forge issues → INTENT) and
the git crawler (git history → HISTORY); the doctrine archivist is
specs + RFCs → CONCEPT.

### Invocation model

**Pull-driven, not scheduled.** Invoked when a consumer (captain ground, a
pre-dispatch FRAME-REVIEW, a dry-run coder confrontation) needs the ratified
meaning of a term and cannot answer from `specs/concepts/` alone — e.g. when
the term appears in multiple bounded contexts and disambiguation is required, or
when the governing RFC's rationale is needed beyond the spec prose.

It does NOT run on `RoutineTick`. A scheduled sweep would accumulate derived
facts with no invalidation trigger — that is cache pollution, not re-derivation.
The pull model means: derive when asked, cache the result with TTL = next merge
to `specs/concepts/`, serve from cache on repeat queries within that window.

### Output: ConceptDefinition

*(Pub-type declaration — spec-dialect requirement: `ConceptDefinition`,
`HomonymWarning`, `SpecSection`, and `RfcRef` are all top-level `pub` types.
Each requires its own `## <TypeName>` heading in the promotion PR's
`specs/concepts/memory.md`. They are prose-described here as a group for
readability; the realizing PR adds the individual H2 nodes.)*

Each invocation emits one `ConceptDefinition` per owning spec section found:

- `term: String` — the queried concept term, normalised to lowercase-kebab.
- `owner: SpecSection` — the `specs/concepts/*.md` H1 + H2 that owns this
  definition (`{file, h1, h2}`). A term with multiple owners is a **homonym**
  — the role emits one `ConceptDefinition` per owner and attaches a
  `HomonymWarning` listing all owners. **Never pick one owner silently:**
  silent homonym resolution is the split-brain defect the callout system
  exists to prevent.
- `prose: String` — verbatim H2 prose from the owning spec section. Verbatim,
  never paraphrased: re-derivation is L1-safe only when mechanical. Paraphrase
  reintroduces the authoring filter that makes memory L5.
- `rfc_citations: Vec<RfcRef>` — RFCs forward-referenced by the H2 or its H1
  parent. Present when the spec section is RFC-governed; absent when
  self-standing.
- `derived_at: Ts` — timestamp of this derivation. Consumers MUST treat this
  as a cache with TTL = next merge touching `specs/concepts/`. A definition
  derived before the latest such merge is stale — re-derive on the next demand.

### Invalidation

A cached `ConceptDefinition` is invalidated by any merge that touches
`specs/concepts/`. The signal is a git push webhook on the agentry repo (the
same event that fires `graph-specs check` in CI). The role does not run on
invalidation — it re-derives on the **next demand** after invalidation. Pull,
not push. A consumer that reads a stale definition pays a cache-miss penalty
(one re-derivation), not a corruption penalty (a stale assertion propagated
silently into a brief).

**Distinct from the discovery `archaeologist` role.** The built
`archaeologist-claude-agentry` role re-derives *per-brief discovery*
(`cfdb extract` + `graph-specs check` + seed query → `discovery.json`); the
doctrine archivist answers *term-meaning* queries against the doctrine corpus.
Both re-derive from sources (the L1 discipline); they serve different reads.

**Distinct from the #611 "archivist" — the homonym this resolves.** Same noun,
opposite ends of the authority/danger gradient; any spec or brief using the
word "archivist" MUST disambiguate which it means:

- The **doctrine archivist** (this concept) *re-derives* canonical concepts
  from reviewed source artifacts. **L1**: source-backed, re-derivable,
  fact-shaped. Safe.
- The **#611 archivist** *stores* Claude-curated session-digests, one per
  closed session. **L5**: authoritative, opaque, opinion-shaped — the disaster
  shape the Memory architecture designs against
  (`## The disaster we are designing against`).

Per `docs/2026-05-28-memory-architecture.md ## The L5 resolution — convert to
L1, never store`: **there is no L5 store.** The #611 session-digest store is
not built; strategic rationale is re-derived on demand from the L1/L2 sources
(issues, RFCs, git, reviewed artifacts). The #611 EPIC is re-scoped against
this resolution; the roadmap-preview "archivist as tier manager" (N5) inherits
the #611 lineage, not this one. Going forward, the canonical "archivist" is
this L1 doctrine archivist.

### What DoctrineArchivist is NOT

- **NOT a methodology scorer.** Scored methods — `(problem-class, procedure,
  scoreable-outcome)` triples — are the apex memory value per
  `docs/2026-05-28-memory-architecture.md ## Methodology is the apex memory
  value`, but they are not stored or scored by this role. A `specs/concepts/`
  H2 heading is a ratified contract, not a method. The method-scoring gap is
  open — see `## Open council questions Q2`.
- **NOT a lessons consumer.** `LessonKind` variants (`specs/concepts/lessons.md
  ## LessonKind`) are failure-fact patterns from the diagnostic crew. This role
  reads `specs/concepts/` and RFCs, never the lessons index.
- **NOT the N5 tier manager.** The roadmap N5 "archivist as tier manager"
  inherits the #611 session-digest lineage — L5-shaped. This concept is the
  L1 resolution of that lineage. The N5 tier-manager question remains open
  — see `## Open council questions Q1`.

## Open council questions

These are unresolved tensions this draft surfaces. The council must settle them
before this draft can promote into `specs/concepts/memory.md`.

**Q1 — N5 tier-manager shape: temperature vs. authority model.**
*(Council-resolved: authority is the primary axis; temperature is a valid
retrieval-access layer on top — not irreconcilable, wrong as the primary cut.)*

The roadmap N5 assumes a temperature model (Core / Recall / Archival from
`docs/roadmap/next-next-admiral-captain-hierarchy.md`, sourced from
MemGPT / Letta). `docs/2026-05-28-memory-architecture.md` argues authority is
the correct primary axis: temperature misapplies recency invalidation to facts
and methods whose staleness is governed by source-change or score, not age.

These are NOT irreconcilable — they operate at different abstraction levels.
Authority (L1–L5) is the organising principle: it determines whether a memory
is safe to store and how it is invalidated. Temperature (Core / Recall /
Archival) is a valid retrieval-access policy on top of authority buckets — an
optimisation for read latency, not a primary structural cut. The council
resolution: N5 ships the authority model as its primary axis; temperature tiers
may be applied as a retrieval-layer optimisation within L1/L2/L3 storage,
provided recency-based eviction is never applied to L1 facts or unscored
methods (where recency is the wrong invalidation signal). The N5 roadmap shape
is amended accordingly; this draft's L1 realisation is valid regardless.

**Q2 — Methodology home: where do scored methods live?**
*(Council-resolved: sequenced — start with LessonKind variant, graduate to
separate Memory context when scoring stabilises.)*

The lessons system is entirely failure-fact-shaped (`LessonKind` has 7 variants,
all failure-pattern-shaped; `LessonCouncil` ratifies facts; `fence-proposer`
promotes fact → fence). There is no method library keyed by problem-class, no
method scoring, no method → skill promotion bridge. This causes reflective role
cost to scale O(N): everything lands as a `Lesson` (undifferentiated) and
`LessonStore::relevant_for` scans the growing corpus regardless of relevance.

Council-resolved sequence:

**Step 1 (ship first):** Add `LessonKind::Methodology { problem_class: String,
score: MethodScore }` variant to the existing `LessonKind` enum. `MethodScore`
carries `wins: u32, attempts: u32`; a method graduates to a skill when
`wins / attempts ≥ GRADUATION_THRESHOLD` (configurable). `relevant_for` gains
a filter: `LessonKind::Methodology` entries that have graduated are excluded
from planning-time reads (they live as skills, not active lessons). This bounds
the active corpus to ungraduated methods — O(ungraduated) instead of O(all).
Minimal change: one LessonKind variant, one filter predicate, one graduation
check. No new role, no new bounded context.

**Step 2 (once scoring stabilises):** Promote the methodology layer into a
dedicated `Memory` bounded-context concept doc (the separate-context option),
once the scoring semantics are stable enough to warrant a standalone spec.
Step 2 does NOT retroactively invalidate Step 1's implementation — it is a
spec-organisation change, not a schema change.

**Q3 — ConceptDefinition cache location.**
*(Council-resolved: start with (b) in-process per-session; migrate to (a) Redis
empirically when per-session re-derivation cost becomes measurable.)*

Starting shape: **in-process, per-session re-derivation** — no new infra
surface, no Redis key, no webhook wiring. Each Captain wake re-derives any
`ConceptDefinition` it needs from `specs/concepts/`. Staleness is bounded by
session lifetime (a session started before the last `specs/concepts/` merge
pays at most one stale read before the next wake re-derives fresh). Migration
trigger: when Captain loop frequency produces measurable per-session derivation
latency overhead — empirically determined, not specced in advance. Migration
target: Redis key `agentry:doctrine:<term>`, invalidated by git push webhook on
the agentry repo (same event that fires graph-specs CI check).

**Promotion note:** this section (## Open council questions) MUST be removed
before the `git mv` promotion PR. It has no backing pub type and will produce
a graph-specs gate failure in `specs/concepts/`. Move deliberation outcomes to
the PR body at promotion time.
