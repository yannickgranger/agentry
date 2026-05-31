# 2026-05-31 Documentation & Memory Doctrine — Two Planes, One Authority Axis, Chinese Walls

> **Status: DRAFT — NOT RATIFIED.**
>
> Working capture of a settled operator + Captain conversation
> (2026-05-31). It is NOT a `specs/concepts/` canonical concept —
> promoting any part of this into binding doctrine requires a council
> and a spec PR (per `CLAUDE.md ## Spec-first discipline`). Until then
> nothing here binds brief dispatch, gates, or code. Treat it as a
> reasoned proposal to argue with.
>
> **Companion to** `docs/2026-05-28-memory-architecture.md` — that doc
> establishes the **authority axis (L1–L6)** for *memory*. This doc's
> first claim is that, for an agent, **memory and documentation are the
> same substrate**, so the authority axis is also the documentation
> doctrine — and then adds the three cuts the memory doc did not cover:
> the **human plane**, the **chinese-wall multi-tenancy**, and the
> **agentry-as-tenant-#0** unification.
>
> **Relation to the roadmap.** `docs/roadmap/next-next-admiral-captain-hierarchy.md`
> already ratifies **per-target-repo doctrine ownership** (operator,
> 2026-05-25) and re-specs N5 memory by authority. This doc does not
> amend the roadmap; it generalises the same axis from memory to all
> docs and hardens per-target ownership into substrate-enforced walls.

## Position

"Memory" and "documentation" are two words for one thing **as far as an
agent is concerned**: both are *knowledge fetched in order to act*. An
agent does not read a `spec` differently from a `lesson`; it fetches
what it needs by **authority** — who is the source of truth, and who
curates it. Therefore the authority model already written for memory
(`2026-05-28-memory-architecture.md`) **is** the documentation doctrine
for the agent.

For a **human**, the two are *not* the same. A human needs narrative
orientation — *what → why → how* — not an authority-layered substrate
of facts and contracts. So documentation splits at the top into **two
planes by consumer**, and only the agent plane is governed by the
authority axis. The human plane is a **narrative projection** over the
agent plane's reviewed truth, kept honest by a consistency gate.

The operator's pillar — **"limit the sources, don't prune later"** — is
a corollary of the authority axis: you never store what is *derivable*
(it becomes a query, not a file) and you never store *opinion* (it is
banned, not archived). Pruning is the tax you pay for having stored
derivable or opinion content as if it were durable truth. The authority
cut removes the tax instead of paying it — which is the structural
answer to the defrag/age-out problem that general-purpose agent-memory
features fight.

Finally, agentry is **open-source and multi-project**: it runs many
fleets against many target repos in parallel, and it is itself one of
those projects. That forces two more invariants — **chinese walls**
between tenants, and **agentry-self as tenant #0** held to the same
template as every other tenant.

## §1 — The two planes (the top cut)

| | **Agent plane** | **Human plane** |
|---|---|---|
| Consumer | commandant / captain / officers / coder / reviewer | operator · OSS adopter · contributor |
| Identity | **memory ≡ documentation** | documentation only |
| Organising principle | **authority** (L1–L6) | **narrative altitude** (what → why → how) |
| Shape | minimal, derivable, gated, fact/contract/method | orientation prose, examples, rationale |
| Home | `specs/concepts/` · `.cfdb/` · Redis/Meilisearch | `README` · `docs/*.md` |
| Truth relation | *is* the source of truth (L2) or derives from it (L1) | a **projection** over the agent plane, consistency-gated |
| Drift control | graph-specs ↔ code equivalence; cfdb fences | the **consistency gate** (§3) |

The planes are **physically separate**. They share *source of truth*
(the human plane never asserts anything the agent plane does not
already hold) but never share an *artifact*. This is not a
two-track-quality split — both planes are held to OSS-grade hygiene. It
is a two-**consumer** split.

**Plane collision is the dominant smell today.** `docs/architectural-control-loop.md`
mixes the human-plane *why* ("why this loop exists"), the agent-plane
*contract* (the gate checks, the `status:` discipline), and references
to ephemeral scaffolding. The fix is to cleave it: the
executable/checkable contract migrates to the agent plane; the
narrative stays in `docs/` and is gated against it.

## §2 — Agent plane: authority is the organising axis

The full model is in `2026-05-28-memory-architecture.md`. Compressed:

| Layer | Source of truth | Claude the filter? | Home | Staleness |
|---|---|---|---|---|
| **L1 Derived index** | code/git/forge/verdicts | No | cfdb; `intents-<slug>`; `lessons-<slug>` | re-derive on demand |
| **L2 Reviewed artifact** | the artifact, gated | No | `specs/concepts/`; `CLAUDE.md`; RFCs; `.agentry/lessons.md` | review + graph-specs + drift-audit |
| **L3 Continuity snapshot** | state-at-T | partial | `save_state`; session states | recency-decay |
| **L4 Preference/directive** | the user | partial | `feedback:*`; `CLAUDE.md` user rules | user re-confirms |
| **L5 Strategic rationale** | lossy reasoning capture | **Yes — danger** | *(none — convert to L1)* | **never stored** |
| **L6 Opinion** | none | **Yes** | **banned** | — |

The two rules that make this the *documentation* doctrine, not just a
memory model:

1. **Derivability test (V2).** Before any doc is authored, ask: *can
   this be re-derived from code/git/forge/specs?* If **yes** → it is L1:
   build/route a **role** that re-derives it; do **not** author a file.
   If **no** and it is a fact/contract → L2: author once, gate it. If
   **no** and it is opinion → **ban**. This single test is the operator's
   "limit the sources" made mechanical.
2. **L5 is a query, never a store.** Rationale ("why we decided X") is
   re-derived on demand from reviewed artifacts (issue threads, RFC
   bodies, git log) by the **doctrine archivist** role — never stored as
   a Claude-curated digest.

**Repo cut for the agent plane:** `specs/concepts/*.md` (L2 contract,
graph-specs gated) · `.cfdb/{concepts,queries}` (L1 fences) ·
Redis/Meilisearch `*-<slug>` (L1 derived, per-tenant).

## §3 — Human plane: a gated projection

The human plane exists for orientation a human cannot get from the
authority substrate. It is authored, narrative, and **separate**. Its
hazard is the same as L5/L6: a narrative doc that drifts from the code
silently becomes opinion. The agent plane defends drift with graph-specs
↔ code equivalence; the human plane needs the **analogue**.

**The consistency gate (proposed mechanism).** Every human-plane doc
that narrates an agent-plane contract declares its provenance in
front-matter:

```yaml
---
plane: human
derives-from:
  - specs/concepts/brief_lifecycle.md#BriefState
  - specs/concepts/orchestration.md#Daemon
reviewed-at: 2026-05-31
---
```

`scripts/arch-check.sh` gains a stanza that **fails** when, for any
human-plane doc:

- a `derives-from` anchor does not resolve to an existing
  `specs/concepts/` H1/H2 (the SpecConcept anchor-resolver already does
  this resolution for briefs — reuse it), **or**
- a cited anchor's content-hash has moved since `reviewed-at` **without
  the human doc being re-touched** in the same window.

The first check is *existence* (the narrative cannot cite a contract
that no longer exists); the second is *freshness* (the narrative must be
re-read when the contract it explains changes). This is the human
analogue of "every spec H2 has a matching pub type" — a CI fence, not a
review judgment. A human-plane doc with **no** `derives-from` is pure
orientation (e.g. a getting-started narrative) and is exempt, but is
flagged in the index as ungated so it is read with that caveat.

**Repo cut for the human plane:** `README.md` (what is agentry / how to
run a fleet) · `docs/*.md` (the *why* of the process & architecture) ·
per-target `docs/` owned by that tenant.

## §4 — Chinese walls and tenant #0

agentry runs *N* fleets in parallel. The single-agent disaster shape
(authoritative + opaque + opinion) has a multi-tenant analogue:
**cross-project contamination** — a fact, lesson, or opinion from tenant
A bleeding into tenant B's reasoning. The defence is a **hard
information barrier**, not a convention.

**What is walled (per-tenant, zero leakage):** each tenant's
`specs/concepts`, `.cfdb`, lessons, memory, `intents`/`history`
indexes, trace stream, **and its human-plane docs**. An agent spawned
for tenant A must be *structurally unable* to read tenant B's planes —
enforced at the **substrate** (spawner/executor scope + `<slug>`-keyed
Redis/Meilisearch slices), never by prompt convention. The existing
`intents-<slug>` / `lessons-<slug>` keying is the wall mechanism; the
executor's container scope is its enforcement.

**What crosses the wall (the shared law and machinery, not tenant
data):** the cfdb + graph-specs binaries, the skill catalog, the brief
composer/verifier substrate, the commandant doctrine, and *this
doc-doctrine itself*. Share the tools and the law; wall the data and the
doctrine-instances.

**agentry is tenant #0.** The fleet manages agentry the same way it
manages any target repo (Captain mode already enforces this). agentry's
agent plane (`specs/concepts/` = agentry-self doctrine only) sits behind
the same wall as qbot-core's. Its *only* distinction: tenant #0's human
plane **is** the public OSS face.

This is not a new mechanism bolted on for multi-tenancy — it is the
authority axis read across the tenant dimension: the authority cut bans
the leakable thing (opinions), the wall blocks the leak path
(cross-tenant reads), and **no cross-repo doctrine auto-promotion**
(already ratified) means a recurring pattern is re-observed and
re-ratified per tenant, never copied.

## §5 — The four production pathways map onto authority

The recurring doc-production processes are *pathways* that each emit at
a specific authority layer; the durable output is always the synthesis,
never the scaffolding.

| Pathway | Emits | Layer | Durable in-repo? |
|---|---|---|---|
| **Design loop** — draft → council (own discovery) → dry-run coders → RFC → graph-specs cascade (`docs/architectural-control-loop.md`) | the synthesised spec + RFC | **L2** | **only the synthesis.** Draft, per-lens verdicts, dry-run findings, discovery snapshot are **L5 scaffolding → ephemeral** (trace/Redis), not durable files |
| **Archaeology** — git ∥ backlog ∥ docs/specs → intent/history/concept | the intent×impl×history drift-vs-bug triage | **L1** | **no** — re-derived by the 3 roles into Redis/Meilisearch (`devkit:archaeology:*` keys are the precedent). For graph-specs-less legacy repos, archaeology is the **bootstrap that produces the first specs** (rescue-workflow step 1) |
| **Doctrine** — `CLAUDE.md` | commandant/captain orientation | **L2 + L4** | **yes, minimal** — split thin cross-fleet (agentry) + per-target |
| **Project bible** — Meilisearch | derived project view + lesson/method tier | **L1** | **no** — a *view over L1+L2*, never authored |

**Operative rule:** deliberation scaffolding (`council/`, dated
`*-discovery.md`, `spec-draft/`) must not land in a durable plane. It is
produced, consumed by the synthesis step, and discarded. The
2026-05-31 prune (PR #1473) removed the orphaned remnants of this; the
*structural* fix is to stop writing them to the repo at all.

## §6 — Usable vectors

```
V0  PLANE         agent (memory≡docs, authority-organised) | human (narrative, projected)   ← top cut
V1  AUTHORITY     L1–L6                                       (agent plane only)
V2  DERIVABILITY  re-derive? → L1 role, not a file            (the "limit sources" gate)
V4  LIFECYCLE     contract | ephemeral-scaffolding | continuity | draft
V5  TENANCY       chinese-walled per tenant; tenant #0 = agentry; shared law crosses
V6  GROUP-TEMPLATE  use-case → officer group, per-target config (.agentry/profile.toml)
HUMAN-PLANE AXIS  narrative-altitude × audience(adopter|owner) × consistency-gate(§3)
```

V0 is invariant under the org-structure change (one Captain today →
commandant + captains + officers later): authority is about source-of-
truth, not about who reads it. The **consumer×moment** binding *does*
re-map as officers arrive, so it is deliberately left as configuration
(V6), not frozen structure.

## §7 — Group templates by use-case (the not-frozen configuration)

"Which agents/groups, which use-cases" is **per-target data**, declared
in `.agentry/profile.toml`, inferred by the fleet from a repo's shape
and tuned by the operator — never hard-coded (agentry is a runner, not a
composer). Recurring use-cases select recurring officer-group templates:

| Use-case | Group template (officers) | Status |
|---|---|---|
| Design a key feature | grill → council-lenses → dry-run-coders → cascade-coders | exists (the design loop) |
| Rescue a legacy repo | Surveyor → Diagnostician → Architect → Transformer → Convergence | ratified (9-step rescue) |
| Bug / drift triage | the 3 L1 archaeology roles → drift-audit | proposed (memory-arch) |
| Routine audit | per-context audit-pass officers | roadmap P4 |

`.agentry/profile.toml` is the per-target **plug-in contract**: it
declares which templates the repo opts into, its competence/toolchain,
and its tenancy slug. It is the entry point by which a new project joins
the fleet, and it is itself an agent-plane L2 artifact (gated, reviewed)
living in the *target's* repo.

## §8 — The minimal durable structure (two levels)

```
CROSS-FLEET SUBSTRATE  (the agentry OSS product — public, crosses walls)
  README.md · docs/*.md (process/architecture narrative)          ← human plane
  skill catalog · cfdb + graph-specs binaries · composer/verifier
  agentry/CLAUDE.md            thin commandant doctrine (cross-tenant)
  agentry/specs/concepts/*.md  agentry-SELF doctrine only          } agent plane,
  agentry/.cfdb/{concepts,queries}                                 } tenant #0

PER-TARGET TEMPLATE  (instantiated once per managed repo, incl. agentry-self)
  <repo>/.agentry/profile.toml   plug-in contract (groups, use-cases, slug)
  <repo>/specs/concepts/*.md      L2 contract (graph-specs gated)   } AGENT PLANE
  <repo>/.cfdb/{concepts,queries} L1 fences                          } (walled)
  <repo>/CLAUDE.md                thin per-project doctrine
  <repo>/docs/*.md  · README      HUMAN PLANE (gated projection, §3)

DERIVED PER-TENANT  (Redis/Meilisearch, re-derived, NEVER files, walled by <slug>)
  intents-<slug> · history-<slug> · doctrine-index-<slug> · lessons-<slug>
  methods-<slug> (the missing apex tier — §9) · "bible"-<slug> (view over L1+L2)

EPHEMERAL (produce → consume → discard; trace-stream, not repo)
  draft prep · council deliberation · dry-run findings · discovery snapshots

BANNED (L5/L6)
  opinion digests · session-rationale stores · point-in-time impl-detail "lessons"
```

## §9 — Holes (where the process must get smarter)

1. **No methodology home — the apex gap.** The fleet stores failure
   *facts* (`specs/concepts/lessons.md ## LessonKind`, 7 variants) but
   has no library of **scored, reusable methods** (problem-class +
   procedure + scoreable outcome) and no **method → skill graduation**
   loop. This is the highest-leverage missing tier; without method
   *scoring*, "felt helpful" stays an opinion (L6).
2. **Scaffolding leaks into durable planes.** `council/`, dated
   discovery, spec-drafts. Fix: emit to trace/Redis; keep only the
   synthesis. (Symptom addressed by PR #1473; cause unaddressed.)
3. **Discovery is done twice** — Captain draft + council re-discovery.
   The L1 archaeology roles should serve both, so the draft prep doc
   stops being a hand-authored file that rots.
4. **`CLAUDE.md` does three jobs** — L2 doctrine + L4 directives +
   L1-derivable worked examples. The examples belong in skills or are
   derivable from lessons; the directive layer is L4.
5. **graph-specs checks nouns only.** Concept-level active;
   Signature/Relationship/BoundedContext dormant — so "RFC cascaded via
   spec↔code equivalence" enforces *types*, not *verbs*
   (`docs/rfc/RFC-verb-coverage-harvest.md` is the in-flight fix).
6. **The human-plane gate (§3) does not exist yet.** Until it does, the
   human plane has no drift defence and will rot into opinion — the
   exact failure this doctrine is designed to prevent.

## §10 — Ratified vs proposed (spec-first honesty)

- **Ratified (cite, do not re-litigate):** per-target-repo doctrine
  ownership (operator 2026-05-25); N6 stream-only/no-dashboard; the
  architectural-control-loop as the design pathway; "facts, not
  opinions"; memory-in-Redis-not-files.
- **Working draft, not yet ratified:** the authority axis L1–L6
  (`2026-05-28-memory-architecture.md`); the two-plane cut and the
  consistency gate (this doc); chinese-wall *substrate enforcement* (the
  ownership split is ratified, the hard-wall enforcement is proposed);
  the methodology tier; the L5→L1 archivist resolution.

## §11 — Open questions for council

1. **Where do `council/` artifacts live?** (The control-loop doc's own
   parked question.) Under this doctrine: nowhere durable — trace/Redis.
   Council must confirm or override.
2. **Consistency-gate strictness.** Hard-fail on stale `derives-from`,
   or warn-only with a drift-audit sweep? Trade-off: a hard fail couples
   every contract change to a human-doc re-read (friction) vs. silent
   narrative rot (the failure mode).
3. **Methodology scoring mechanism.** What is the scoreable outcome that
   promotes a method to a skill, and who tallies it?
4. **`.agentry/profile.toml` schema.** The minimum viable set of fields
   (slug, opted-in templates, competence/toolchain) and its own gate.
5. **Does the human plane get its own bounded-context discipline**, or
   is "is a projection of an agent-plane concept" sufficient structure?

## Sources

- `docs/2026-05-28-memory-architecture.md` — the authority axis L1–L6
  (the agent-plane spine).
- `docs/roadmap/next-next-admiral-captain-hierarchy.md` — per-target
  doctrine ownership (ratified 2026-05-25); N5 memory-by-authority.
- `docs/roadmap/next-next-legacy-rescue-track.md` — the 9-step rescue
  workflow + officer roster (the rescue group-template).
- `docs/architectural-control-loop.md` — the design pathway (Process 1).
- `specs/concepts/lessons.md`, `specs/concepts/dreaming.md` — the
  fact-side lesson → fence loop the methodology tier mirrors.
- `specs/concepts/anchor_resolver.md` — the SpecConcept anchor resolver
  the consistency gate (§3) reuses.
- Operator + Captain conversation, 2026-05-31 (this doc's origin); full
  continuity snapshot at Redis key
  `agentry:design:doc-memory-doctrine:2026-05-31`.
