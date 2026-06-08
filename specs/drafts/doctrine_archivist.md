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
