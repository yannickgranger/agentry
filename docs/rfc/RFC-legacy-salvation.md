# RFC: Legacy-Salvation — reconstructing and converging a corrupted domain

- **Status:** Council-ratified WITH AMENDMENTS (round 1, 2026-06-20) — UNANIMOUS
  RATIFY-WITH-AMENDMENTS across the clean-arch / ddd / IaC lenses; amendments folded
  into the body below and recorded in §12. Captain-authored. **Q7 closed (2026-06-20):** the
  parallel **`RFC-topology-reconciler`** landed (#2167, statuted NEW-CONTEXT) — the cross-RFC
  citations below are pinned to it and the body reconciled to its statute. Next step is
  transcription into `specs/concepts/` per `CLAUDE.md ## Captain role — spec owner`.
- **Bounded context:** a NEW capability of the agentry runner — *salvage* — distinct
  from agentry-self orchestration.
- **Relates to / composes with:**
  - **`RFC-topology-reconciler.md`** (#2167, statuted **NEW-CONTEXT**, 2026-06-20) — owns the
    **fleet-composition** reconciler (`DeclaredTopology` / `ActualTopology` / `TopologyDiff` /
    `TopologyReconciler`, transcribing to its own `specs/concepts/topology_reconciler.md`).
    **Cross-RFC REUSE:** the *crew-topology* reconciler (which salvage-crew role-instances run,
    converged via the Executor) is owned THERE; this RFC owns only the *domain-salvage*
    reconciler and CONSUMES the fleet-composition reconciler for its crew (a
    `DeclaredTopology` — roles + headcount + per-role lifecycle field), never redefining a
    reconciler. Both reuse the shared
    **actuated-control-loop pattern** (`specs/drafts/topology_reconciler.md`). See §11.
  - `specs/drafts/reconciliation_loop.md` — spec↔code convergence (REUSED for Phase-1).
  - `specs/concepts/brief_contract.md #### Grounded-fact accountability` — re-runnable
    premise anchors (EXTENDED to git-history + doc/RFC sources).
  - `docs/rfc/RFC-doc-and-memory-doctrine.md` + `docs/roadmap/next-next-admiral-captain-hierarchy.md`
    — the L1/L5 librarian split and **"convert L5 to L1, never store"** (the doctrinal
    root of this RFC).
  - `specs/drafts/doctrine_archivist.md` — the L1 librarian that re-derives canonical
    concepts from the corpus (REUSED as the salvage archivist).
  - `seed/roles/archaeologist-claude-agentry-v1.json`, `auditor-claude-agentry-v1.json`
    — existing roles (REUSED in the salvage crew).
  - The `quant-trader`, `ddd-specialist`, `clean-arch` analyst agents (REUSED for
    adjudication).

---

## 0. Motivation — the qbot-core failure that wished cfdb + graph-specs into being

`qbot-core` carries a large body of business rules and is ill with split-brains,
unfinished refactors, broken features, and cruft. Its crystallized institutional
knowledge lived in an **L5 store** — the `qbot-a0` container's meilisearch index of
research and reasoning — which **disappeared**. The residue is: code, docs, old RFCs,
git history, and loose research files.

Re-reading the residue is the *quick* part. The *hard* part is **implicit coder
assumptions** — business rules baked into code with no recorded intent, which are the
proximate cause of the split-brains: a second coder, lacking the first's tacit
assumption, scaffolded a parallel truth instead of reusing the first.

This RFC defines the agentry capability — **legacy-salvation** — to reconstruct a lost
canonical domain from corrupted residue, adjudicate its contradictions, and converge a
messy stack toward it progressively, fenced so it can never silently rot again.

> The qbot-core failure is the empirical proof of agentry's own doctrine: an L5 store of
> crystallized reasoning is a *danger zone* that will be lost
> (`next-next-admiral-captain-hierarchy.md`). The fix is not "rebuild the index" — it is
> **re-derive the canonical concept from the durable corpus and ENFORCE it** (graph-specs),
> so it is never a fragile store again.

---

## 1. The crux — the code is a corrupted witness, not ground truth

agentry's normal reconciliation rule is **"code is ground truth; the spec reconciles to
it"** (`CLAUDE.md ## Spec-first discipline`, two-way). **That rule breaks on a corrupted
legacy domain**, because the code contradicts *itself*: a split-brain is two code sites
each claiming the same truth. You cannot reconcile a spec *to* a witness that disagrees
with itself.

Legacy-salvation therefore needs a **third reference**: a reconstructed, adjudicated
**`CanonicalDomainModel`** against which *both* the code *and* the old specs/RFCs are
measured. Neither corrupted witness wins automatically; the canonical model is built from
evidence with provenance and confidence, then **both** code and stale docs converge to it.

This inverts the usual flow for the duration of the salvage: the spec is the *target*,
the code is the *debtor*. Once a context is salvaged, normal two-way reconciliation
resumes.

---

## 2. The model — a domain-altitude reconciler with a reconstruction Phase-0

Legacy-salvation is the **actuated reconciler** (`topology_reconciler.md`) instantiated
at the **business-domain** altitude:

```
                 reconstruct (Phase 0)                converge (Phase 1)
  residue ───────────────────────────────▶  CanonicalDomainModel ──────────────▶ code
  (code, docs,    archaeology + archivist        (desired, owned,       salvage briefs
   RFCs, git,     + adjudication (council)         enforced)            (fleet = actuator)
   humans)                                              │                      │
                                                        ▼                      ▼
                                               DiscrepancyLedger ────▶ graph-specs green
                                               (the rich diff)          per context
```

| Reconciler part | In legacy-salvation |
|---|---|
| **Desired (knowledge)** | the `CanonicalDomainModel` — but it **does not pre-exist** (lost with meili); it must be **reconstructed first** = Phase 0 |
| **Actual (observed)** | the current corrupted code (cfdb + graph-specs read) |
| **Diff** | the **`DiscrepancyLedger`** — per concept: converged / split-brain / drift / orphan / vestige, + confidence + provenance + blast-radius |
| **Actuate** | **salvage briefs** to the fleet (the actuator) converging code → canonical |
| **Controller** | Captain + salvage council decide *what the canonical truth is* and drive convergence; the fleet never adjudicates |
| **Idempotent / progressive** | per-context; a converged context is a no-op; measurable by % contexts at 0-violations-vs-canonical |

**Phase 0 is the reconstruction the topology-reconciler never needs** — a standing
topology has a declared desired state; a salvaged domain must *reconstruct* its desired
state from corrupted witnesses before the loop can run. **The loop is per-context, not
two global phases** (council AM-1): adjudicate→converge recurs *inside each* `SalvageSlice`
(§3.5), which is the aggregate root of the cycle. **Two stacked reconcilers, split
ownership** (AM-2): this *domain-salvage* reconciler (desired = `CanonicalDomainModel`;
actuator = the fleet) sits ABOVE a *crew-topology* reconciler (desired = the declared
salvage crew; actuator = the Executor) — and that lower reconciler is **owned by
`RFC-topology-reconciler` (its fleet-composition `TopologyReconciler`) and CONSUMED here**,
never redefined. Both reconcilers instantiate the same **actuated-control-loop pattern**; the
domain-salvage one is this RFC's own engine over a different desired state (the canonical
domain model, not fleet composition), *not* the fleet `TopologyReconciler`.

---

## 3. Concepts

### 3.1 CanonicalDomainModel

The reconstructed, adjudicated desired state of the client's business domain: the set of
bounded contexts, concepts, and invariants the stack *should* hold, each with exactly one
owning context — an invariant the salvage process **achieves** by adjudication, never
**assumes** (council AM-10): orphan owning-context is *assigned* against the reconstructed
context map, not *recovered* from the lost original (see §5). Authored as **prose specs** (graph-specs concept docs, no code fences),
land in the **client repo's own** `specs/concepts/` (see §6). It is the rebuilt
"guidance layer" — but as an *enforced derivation*, never a stored index. Carries, per
concept, a **confidence** and **provenance** (§3.3, §3.4).

### 3.2 DiscrepancyLedger

The N-way, multi-source diff at the heart of Phase 0 — the generalization of
`audit-split-brain` (today: code-only, 2-way) to multi-source and business-semantic.
Per candidate concept, it collects **all witnesses** (each code site, each doc, each old
RFC, each git-history decision) and assigns a **rich classification**, never a bool:

| Class | Meaning | Resolution |
|---|---|---|
| **converged** | all witnesses agree | canonical-confirmed, cheap |
| **split-brain** | code site A ≠ code site B | adjudicate (which is canonical; the other is debt) |
| **drift** | code ≠ old RFC/doc | adjudicate — *neither auto-wins* |
| **orphan** | a code rule with **zero** documented intent | **implicit assumption** — the hard part (§5) |
| **vestige** | a doc/RFC with no backing code | delete, or re-implement as canonical |

Each entry carries **confidence**, **provenance** (the witness anchors), and a
**blast-radius** rank (how much downstream depends on the concept) to triage attention.
The ledger is the artifact that *replaces the lost meili index* — and it is a
**re-derivable L1 output, NEVER a store** (council AM-5): a pure function of (residue at a
pinned base-SHA + the adjudication decisions). Only the irreversible human input — the
adjudication verdicts — persists, and it already crystallizes into `specs/concepts/`
(§3.1); **the spec corpus IS the store**, the ledger a cache with re-derive-on-miss. The
existing `audit-split-brain` **TOOL is not subsumed** (AM-6): it stays the code-only
structural scanner; `DiscrepancyLedger` is its multi-source, business-semantic
*generalization as a concept*, and the two coexist.

### 3.3 Evidence anchors (extended grounded-fact)

Every witness in the ledger is carried as a **re-runnable premise** — a
`(claim, query, captured_result)` triple over an allowlisted deterministic tool, exactly
as `brief_contract.md #### Grounded-fact accountability` already mandates for briefs. This
RFC **extends the anchor family** beyond cfdb / spec-concept / `rg` / `ra-query` to the
archivist's sources:

- **git-history anchors** — `git log -S<token>`, `git show <sha>`, `git log --follow`
  (re-runnable against a pinned base-SHA): recover *when* and *why* a rule was introduced.
- **doc / old-RFC anchors** — file reads of the residue (research files, superseded RFCs).

An archivist finding that cannot be expressed as a re-runnable anchor is an *opinion*,
not evidence, and does not enter the ledger.

### 3.4 Confidence / provenance dimension

Salvage specs carry a transitional **confidence**: `canonical-confirmed` (adjudicated,
human-or-council-blessed) vs `canonical-provisional` (inferred, human-pending). **Two
provisional sub-cases, resolved distinctly** (council AM-7): a concept with **no backing
code yet** lives in `specs/drafts/` (gate-ignored) and **graduates** into the client's
`specs/concepts/` when confidence reaches confirmed — the draft→promote mechanism with
confidence as the gate. But the **orphan case** — *the code already exists, only the
intent is provisional* — cannot hide in drafts: its top-level `pub` type already forces a
`##` heading, so the concept MUST live in `specs/concepts/` and graph-specs binds it;
there **confidence is metadata only**, never a gate-bypass. This resolves the apparent
§3.4 ↔ §10-Q2 tension.

### 3.5 SalvageSlice

The per-bounded-context unit of convergence and **the aggregate root of the
adjudicate→converge cycle** (council AM-1): (1) land the context's canonical spec →
(2) land the cfdb fence against *that context's* specific corruption pattern → (3) fleet
salvage briefs converge the code → (4) graph-specs green for that context. Vertical by
construction (one context, end to end), prioritized by **business-criticality ×
corruption-severity**. Phase 0 and Phase 1 are *phases of one `SalvageSlice`*, not two
global stages — adjudication recurs per slice.

---

## 4. The crew / topology

The split between **intent-layer adjudication** (Captain + human + council) and
**code-layer implementation** (the fleet) is load-bearing and absolute — co-genesis
(designing the canonical model *and* the code together, mid-implementation) is the exact
ball-of-mud process that produced qbot-core's split-brains.

**The salvage crew is `DeclaredTopology` DATA, not code** (council AM-4, reconciled to the
2026-06-20 lifecycle correction): the archaeologist / doctrine-librarian / git-crawler roles
are Captain-authored as data — per role a **headcount** and a **lifecycle** field
(`per-brief` | `context-bounded+auto-respawn`), the `DeclaredTopology` shape
`RFC-topology-reconciler` owns. The crew is **not** long-lived or kept-alive — *nothing in
agentry is*; the reconciler does **lifecycle-aware headcount convergence** (run-to-completion
`dispatch` for per-brief work; re-dispatch-with-handoff on a context-threshold exit for the
context-bounded roles), through the **Executor**, which runs each instance as a
run-to-completion `Batch` (never a standing `Service`) and does **not** "keep it alive" — the
headcount is held by **re-dispatch**, not a stay-up replica (podman = one adapter, never
hardcoded). **The specific per-role lifecycle is
declared data the operator owns — to be specified, NOT assumed from analogy**
(`feedback_self_confirming_assumption`). **Homonym precision (the parallel RFC §5 fence):**
this `DeclaredTopology` (roles + headcount + lifecycle) is NOT the per-brief team `Topology`
(`seed/topologies/*.json`, transient, no count) that carries each individual salvage brief —
both data, distinct concepts. legacy-salvation builds **no crew-spawn code** and declares **no
bespoke salvage-topology kind** — that would be the "elevate the concrete to a concept" drift;
the crew is consumed through `RFC-topology-reconciler` (§11), not a thing this RFC owns.

- **Phase 0 — harvest (PARALLEL fan-out, intent-layer, read-only):**
  - `archaeologist` → the **code** (what *is*; the split-brains as they stand; cfdb facts).
  - the L1 **doctrine-librarian** (`doctrine_archivist`) + a **git-crawler** → docs, old
    RFCs, git history, research files (what was *intended* / *decided*).
  - The **contradiction between** archaeology ("what is") and the archivist ("what was
    intended") *is* the discrepancy signal.
- **Phase 0 — adjudication (COUNCIL for contested concepts ONLY):**
  - `quant-trader` (domain truth) + `ddd-specialist` (bounded-context boundaries: is this
    two concepts wrongly merged, or one concept split?) + the **human** (the irreplaceable
    oracle for intent the residue underdetermines — `/grill-with-docs`).
  - Clear / mechanical discrepancies (an obvious stale doc, a split-brain with an obvious
    canonical) are **Captain-direct triage**, never a council
    (`feedback_council_for_impl_details_is_drift` — councils are for genuinely contested
    domain semantics only).
- **Phase 1 — convergence (PIPELINE):** the fleet implements salvage briefs against the
  *pre-existing* canonical spec, one `SalvageSlice` at a time.

The shape per phase: **parallel** harvest → **council** adjudication (contested only) →
**pipeline** convergence.

---

## 5. The hard part — surfacing implicit coder assumptions

Implicit assumptions are the **orphans** of the ledger: a code-fact the archaeologist
finds, with **no** intent the archivist can locate. They cannot be auto-classified as
rule-or-bug. Two mechanisms attack them:

1. **git-archaeology recovers lost intent.** `git log -S<the constant / condition>` finds
   the introducing commit; its message / PR discussion usually reveals whether the rule
   was a **deliberate business decision** or a **make-the-test-pass hack**. This recovers
   the "why" the meili index lost — from a source that *cannot* disappear (git history).
2. **Blast-radius ranking spends human attention well.** Orphans are ranked by how much
   downstream depends on the assumption; the human adjudicates the top orphans, not all of
   them. A high-blast-radius orphan that git-archaeology cannot resolve is precisely a
   `must-decide-human` (`specs/concepts/must_decide_human.md`).

Adjudicating an orphan is **two distinct questions, not one** (council AM-10):
- **Rule content** — real rule or bug? Resolved by the two mechanisms above (git-archaeology
  / `must-decide-human`).
- **Owning context** — which reconstructed bounded context owns it? This is NOT recovered
  from the lost original; it is **assigned against the context map Phase 0 reconstructs**
  (§3.1, the `CanonicalDomainModel` *is* that set of contexts). Two-tier: (a) the
  `ddd-specialist` assigns clear fits against the reconstructed map; (b) `must-decide-human`
  (Captain-genuinely-stuck) for straddlers or phantom-context cases the residue
  underdetermines. Context-assignment is controller-layer, never the actuator's. Both
  tiers' verdicts **crystallize into the owning concept's spec H1** (the bounded-context
  declaration), not the ledger — one more adjudication-verdict-as-spec, so it adds **no new
  persistence surface** (closes cleanly with AM-5: the ledger persists nothing).

The output of adjudicating an orphan is either (a) a canonical rule (the assumption was
real → record + own + fence it) or (b) a defect (the assumption was wrong → the salvage
brief removes it).

---

## 6. Namespacing — the canonical view lives in the client repo

The `CanonicalDomainModel` lives in the **client repo's own** `specs/concepts/`, with its
own cfdb keyspace (e.g. `qbot`), enforced by graph-specs **on that repo**. agentry is the
salvage **runner**; the client repo **owns** its domain. The tooling is already
namespace-ready: `graph-specs check --specs <dir> --code <repo>` and `cfdb --keyspace
<name>` are per-invocation today.

- **The namespace is the repo boundary + keyspace**, not a folder prefix. It is what lets
  graph-specs enforce each repo's spec⟷code equivalence independently, and what isolates
  **homonyms**: qbot's `Account` / `Position` / `Stop` cannot collide with agentry's
  `Brief` / `Role` / `Workload`, nor with a second client's `Account`.
- **One dialect, N corpora.** `specs/dialect.md` (the grammar graph-specs walks) is shared
  agentry tooling; the concept *corpora* are per-repo and independent.
- **Two rule-levels, kept clean.** agentry-the-runner's doctrine (brief idiom, HITL) is
  agentry's; the client-the-target's contract (its domain canaries — for qbot, the
  Param-Effect / Compound-Stop canaries — and the canonical specs) is the client's.
- **The smell to fence:** a client spec that references an **agentry** concept. The only
  thing shared across the boundary is the meta-layer (dialect, salvage machinery), never a
  domain concept; a client concept citing a `Brief` or `Workload` means the runner has
  leaked into the domain — a new split-brain at the namespace seam.

---

## 7. Convergence mechanics — per-context, zero-baseline

The zero-tolerance / no-baseline doctrine (`CLAUDE.md §6.8`, no ratchet, no allowlist)
holds: you **cannot** suppress a flood of day-one violations on a corrupted repo. Therefore
graph-specs/cfdb enforcement is introduced **context-by-context**, not whole-repo:

1. A `SalvageSlice` lands its context's canonical spec.
2. It lands the **one** cfdb fence against *that context's* recurring corruption pattern
   (one rule per PR, zero existing violations — extend the client's existing canaries).
3. Fleet salvage briefs converge that context's code to canonical.
4. graph-specs goes green **for that context**; enforcement is now permanent there.

**Progress is measurable**: % of bounded contexts at *0-violations-vs-canonical*. **Lock-in**:
every salvaged context lands *with* its fence + grounded provenance, so the specific
corruption cannot recur and no future assumption can go implicit (the next harvest pass
flags it as a fresh orphan). This is the "I wish I'd had cfdb + graph-specs from genesis,"
installed retroactively, one context at a time.

---

## 8. REX — WorkOS "Studio" (AI Engineer, 2026-06-11), applied

The talk demoed an internal agent ("Studio") that lets non-technical staff answer business
questions and build reusable dashboards ("widgets"). Stripped of its enterprise-BI surface,
it independently validates several of this RFC's load-bearing moves — and admits one gap we
must *not* import.

### 8.1 Lessons that map directly

| Studio finding | Legacy-salvation analog |
|---|---|
| **Guidance layer** — tacit business semantics (what a "customer" *is*, the 4-joins quirk, "always filter `status=active`") encoded **once** as durable context, reused forever | the `CanonicalDomainModel` — except *enforced* (graph-specs), not a prompt blob; this is DDD ubiquitous-language + invariants made operational |
| **Context injected at tool-invocation time, not preloaded** (context-window economy) | just-in-time domain-context: load the relevant context slice when a `SalvageSlice` touches it — the coder recon pass already does this for code |
| **The widget** — the agent's discovered logic **frozen into deterministic code, LLM out of the hot path**; the LLM only re-enters to *modify* it | agentry's core shape already: the fleet emits **code**, the daemon is deterministic, the LLM lives at the intent layer. Studio is third-party validation that "LLM at intent, deterministic artifacts below" is the right architecture — and that a salvaged rule must end as **enforced code/spec**, not a model that re-reasons it each time |
| **Validate before freezing** — always run the query, confirm it returns data, *then* hardcode it | validate a reconstructed rule before canonizing: BDD against real infra **plus** human/domain sign-off before a concept reaches `canonical-confirmed` |
| **Distrust stale model knowledge → go to primary source** (their product changes faster than model training) | the client's **data / code / git / humans** are ground truth for business rules — never the model's priors about "how businesses usually work." Mirrors agentry's "tree is ground truth," pushed to the domain |
| **Three reliability pillars: sequencing, layering, validation** | sequencing = the harvest→adjudicate→converge order + pre-flight grounding; layering = base doctrine + client-repo rules + per-context domain context; validation = the gates + graph-specs/cfdb enforcement |

### 8.2 What NOT to import (the caveats)

- **Studio's admitted governance gap is the one thing we already solve better.** An audience
  member raised it directly: a generated query can be subtly wrong, *become trusted truth*,
  and never be re-checked. Studio only "trust-but-verifies" and embeds invariant filters in
  context. **agentry's spec-first + graph-specs single-owner enforcement is strictly
  stronger** — a salvaged rule must be **owned and enforced**, not "usually right." Leverage
  that; do not copy the looseness. *This is the whole reason the canonical view is an
  enforced spec, not a rebuilt index.*
- **Stakes asymmetry.** Studio is **read-only BI** — a wrong dashboard misleads. agentry
  **ships code that changes the business** — a wrong canonical rule propagates into shipped
  behavior. Validation-before-canonization must therefore be *harder* than Studio's.
- **HITL reconciliation.** Studio leans on humans casually. agentry's "don't ping me, work"
  (`feedback_pings`) governs *execution* time; domain reconstruction makes the human the
  *source of truth* at *discovery* time. The two are reconciled by a **front-loaded, bounded
  interview phase** (`/grill-with-docs`), explicitly distinct from runtime micro-pings.
- **Fact vs intent.** Studio discovers *facts* (schema, data). Business *rules* are *intent*
  the data underdetermines. Keep archaeology (fact) and interview (intent) in separate lanes;
  treat conflicts as the human's to resolve.
- **Import the abstraction, not the concrete.** Studio's LangGraph / Convex / widget-sandbox
  are its *adapters*. The valuable import is the *concept* (crystallize tacit domain
  knowledge into an owned, enforced, pre-existing layer) — which agentry largely already has.
  Importing "a Studio" would be the same "elevate the concrete to a concept" drift the
  doctrine warns against (`CLAUDE.md` — dissolve the concrete into the abstraction).

---

## 9. What agentry must build (readiness gaps)

The council collapsed this list: **only two items are genuinely-new engines**; the rest are
REUSE / INSTANCE / CONSUME of existing seams. The items are **sequenced, independently-owned
slices, each with a pre-existing spec** (council AM-8) — NOT a horizontal mega-landing (the
ball-of-mud §4 warns against).

**Genuinely new (build):**
1. **Extend the grounded-fact `AssertionAnchor` family** to git-history and doc/old-RFC
   anchors (re-runnable `git log -S` / `git show` / file reads). An additive variant on the
   closed, exhaustively-matched union; without it the archivist's evidence is not
   accountable and Phase 0 is unverifiable.
2. **The `DiscrepancyLedger`** concept (N-way, multi-source, business-semantic) — generalizing
   the `audit-split-brain` *tool* (which coexists, §3.2). A re-derivable L1 output, never a
   store. *This is the only genuinely-new engine.*

**REUSE / INSTANCE / CONSUME (no new engine):**
3. **The confidence / provenance dimension** — the existing draft→promote mechanism with
   confidence as the gate (§3.4); no new graph-specs surface.
4. **The salvage crew** — a `DeclaredTopology` (roles + headcount + per-role **lifecycle**
   field) *consumed* through `RFC-topology-reconciler` (#2167); **lifecycle-aware** headcount
   convergence via the Executor (§4 / AM-4) — NOT keep-alive, NOT the per-brief team `Topology`
   (the parallel RFC §5 homonym). legacy-salvation does not own crew convergence.
5. **The campaign loop** — this RFC's *domain-salvage* reconciler: the **actuated-control-loop
   pattern** (shared with `RFC-topology-reconciler`, *not* that engine) over the
   `CanonicalDomainModel` / `DiscrepancyLedger` desired state (AM-2/AM-3); Phase-1 code↔spec
   convergence further reuses `reconciliation_loop.md`. A thin instantiation of an existing
   pattern, not a new generic engine.
6. **Per-repo, per-context enforcement scoping** for cfdb/graph-specs on a corrupted repo
   (green context-by-context; no baseline) — a convention over the existing per-invocation
   tooling.

---

## 10. Open questions for council

> **Resolved in round 1 (see §12):** Q1 (re-derivable, never stored — AM-5), Q2 (the
> provisional-with-backing-code split — AM-7), Q6 (machinery agentry-side — AM-9).
> **Carried forward:** Q3, Q4, Q5 (largely answered by AM-4), and new **Q7** (the cross-RFC
> citation seam). The originals are kept below for the record.

- **Q1 — DiscrepancyLedger home & lifecycle.** Per-client-repo committed artifact, or
  agentry-side ephemeral derivation re-run each pass? (Leaning: re-derivable, not a store —
  the meili lesson — but a snapshot may be needed for blast-radius triage continuity.)
- **Q2 — Confidence model granularity.** Two states (provisional/confirmed) or a richer
  ladder? How does graph-specs treat a `provisional` concept (drafts are gate-ignored today)?
- **Q3 — Adjudication boundary.** Concrete triage rule for council-vs-Captain-direct on a
  discrepancy, so Phase 0 doesn't council-deliberate the obvious.
- **Q4 — Campaign-loop invocation.** Captain-driven now vs autonomous-per-fleet later (mirror
  `topology_reconciler` invocation-independence).
- **Q5 — Crew reuse vs new roles.** Does the salvage crew reuse `archaeologist` +
  `doctrine_archivist` as-is, or need salvage-specific role variants (e.g. a git-crawler
  role)?
- **Q6 — Where does the salvage *machinery* spec live?** agentry-self `specs/concepts/`
  (it is an agentry capability), with the *client domain* specs in the client repo — confirm
  the boundary.

---

## 11. Distinct-from (no homonym left behind)

- **`reconciliation_loop.md`** converges *code* toward a *spec namespace* generically
  (coder = actuator, graph-specs = oracle). Legacy-salvation REUSES it for Phase-1 but adds
  Phase-0 reconstruction and the multi-source `DiscrepancyLedger`; it is a *campaign* over a
  *corrupted* domain, not the generic loop.
- **`RFC-topology-reconciler` (#2167, NEW-CONTEXT)** owns *fleet composition* — the set of
  role-instances, each with a **headcount + lifecycle field** (`DeclaredTopology` /
  `ActualTopology` / `TopologyDiff` / `TopologyReconciler`, in its own
  `specs/concepts/topology_reconciler.md`; lifecycle is a per-role data field, not a
  long-lived-unit type — the 2026-06-20 correction). Legacy-salvation reconciles a
  *business-domain model* — the same **actuated-control-loop pattern**, different desired
  state, different altitude. **Ownership split (council AM-2):** the LOWER *crew-topology*
  reconciler (which salvage-crew role-instances run, converged **lifecycle-aware** via the
  Executor) is **owned THERE and CONSUMED here** — the crew is a `DeclaredTopology`, NOT the
  per-brief team `Topology` (the parallel RFC §5 homonym); legacy-salvation owns ONLY the
  UPPER *domain-salvage* reconciler (`CanonicalDomainModel` → code via salvage briefs).
  Re-defining the crew-topology machinery here would be a split-brain at the reconciler seam —
  fenced by this citation.
- **`reconciler.md`** (brief-FSM) repairs in-flight *brief state*. Unrelated; shares only the
  word "reconcile."
- **`audit-split-brain`** (the TOOL) detects code-only structural duplication and is **not
  subsumed or retired** (council AM-6). The `DiscrepancyLedger` (the CONCEPT) is its
  multi-source, business-semantic generalization with provenance and adjudication; tool and
  concept coexist.

---

## 12. Council ratification (round 1, 2026-06-20)

**Verdict: UNANIMOUS RATIFY-WITH-AMENDMENTS.** Three lenses — clean-arch, ddd, IaC /
declarative-workloads — deliberated as a §2b agent-team (shared task list + direct mailbox
challenge / refute / converge). **No REVISE-grade defect:** the dependency rule,
ports/adapters, the declared/realised boundary, bounded-context ownership, and no-co-genesis
all hold. The core architecture stands; the amendments tighten lifecycle, sequencing, sizing,
and the declared-data framing — they do not rearchitect.

**Cross-lens convergence** (the strongest signal — the same resolution reached independently
from different angles): the re-derivable-never-stored `DiscrepancyLedger` (all three lenses);
the crew-as-`DeclaredTopology` + cross-RFC ownership split (ddd A5 = arch AM-D/AM-E = iac
A1/A3, one amendment from three angles); the §2/§9 internal contradiction (iac + arch).

**The load-bearing WHY for AM-5** (clean-arch): a *persistent* `DiscrepancyLedger` is an
architectural defect, not an option — it would be a stateful node the reconciler reads
*instead of* re-observing actual state, inverting the reconciler's dependency rule
(`topology_reconciler`: actual state is "never authoritative — a derived snapshot re-read
each pass"). A stored ledger is a stale cache the controller trusts over ground truth — the
exact §0 meili failure, reintroduced one layer up. The only legitimate persistence is the
irreversible human input (adjudication verdicts), which already crystallizes into
`specs/concepts/` + the confidence field.

**Amendment ledger (all folded into the body above):**

| # | Section | Amendment |
|---|---|---|
| AM-1 | §2, §3.5 | The loop is **per-`SalvageSlice` adjudicate→converge**, not two global phases; `SalvageSlice` is the aggregate root. |
| AM-2 | §2, §11, header | **Two stacked reconcilers, split ownership** — this RFC owns the *domain-salvage* reconciler; the *crew-topology* reconciler is owned by the **parallel topology-reconciler RFC** and CONSUMED. Cross-RFC REUSE citation; re-definition = split-brain. |
| AM-3 | §9 #5 | The campaign loop is a **topology-reconciler INSTANCE**, not a build-gap (resolves the §2/§9 contradiction). |
| AM-4 | §4, §9 #4 | The salvage **crew is `DeclaredTopology` DATA**, Executor-realized lifecycle; no crew-spawn code, no bespoke salvage-topology kind. |
| AM-5 | §3.2, §10-Q1 | `DiscrepancyLedger` is a **re-derivable L1 output, never a store**; the spec corpus IS the store. (WHY above.) |
| AM-6 | §3.2, §11 | The `audit-split-brain` **TOOL coexists** with the `DiscrepancyLedger` CONCEPT (not subsumed). |
| AM-7 | §3.4, §10-Q2 | Distinguish **provisional-no-code** (draft, gate-ignored) from **provisional-with-backing-code** (orphan — heading forced, lands in `concepts/`, confidence is metadata only). |
| AM-8 | §9 | The readiness gaps are **sequenced, independently-owned slices** with pre-existing specs; the list collapses to ~2 genuinely-new engines. |
| AM-9 | §10-Q6 | **Resolve, don't re-open** — salvage machinery agentry-side, client domain client-side (settled in §6). |
| AM-10 | §3.1, §5 | **Orphan owning-context** is a *distinct* adjudication from rule-content: single-owner is **achieved** by assigning against the reconstructed context map (`ddd-specialist` / `must-decide-human`), never assumed; the verdict **crystallizes into the owning concept's spec H1**, not the ledger — no new persistence surface (closes with AM-5). |

**Carried forward:** Q3 (the council-vs-Captain adjudication-triage rule) and Q4
(campaign-loop invocation: Captain-driven now vs autonomous-per-fleet later) are unresolved by
design. Q5 (crew role reuse) is largely answered by AM-4 (declared data; reuse
`archaeologist` + `doctrine_archivist`, add a `git-crawler` role as data). **New Q7 — the
cross-RFC seam:** **RESOLVED (2026-06-20)** — the parallel **`RFC-topology-reconciler`** landed
(#2167, statuted NEW-CONTEXT); all cross-RFC citations are pinned to it and the body reconciled
to its statute — the crew is a `DeclaredTopology` (roles + headcount + per-role lifecycle
field; distinct from the per-brief team `Topology`), reconciled **lifecycle-aware** (no
standing / keep-alive — the 2026-06-20 lifecycle correction, `feedback_self_confirming_assumption`),
and the domain-salvage reconciler reuses the actuated-control-loop *pattern*, not the fleet
`TopologyReconciler` engine.

---

## 13. Worked example — onboarding qbot-core (the legacy workflow)

This is the concrete instantiation that pressure-tests the model and *derives* its open
premises (the crew lifecycle especially) instead of assuming them. It is a **legacy
workflow**, distinct from greenfield in one decisive way: the canonical specs/docs are
**instrumental, not the destination** — the destination is a **controlled, then cleaned,
codebase**. Specs + fences are how the legacy beast is tamed; they are a means, not the goal.

### 13.0 The loop (operator-framed)

Per bounded context, three beats:

> **find canonical → construct → cleanup**

- **find canonical** — reconstruct + adjudicate the truth from the residue (Phase 0). The
  verdict per concept is **RESTORE** (the recovered intent is right) or **REDESIGN** (the legacy
  is wrong / outgrown → forward design, §13.6); the canonical is found *incrementally* and stays
  **revisable** as the campaign progresses.
- **construct** — land the **fences** on the *characterized findings* (and the canonical spec
  as their durable record). The fence is the **beast-control**; it lands on *characterization*,
  ahead of — and independent of — the spec being "final."
- **cleanup** — converge the code to canonical (the fleet, per-brief salvage briefs).

### 13.1 Day 0 — onboard + instrument (no salvage yet)

1. Register qbot-core as a target: `repo-mapping.json`, cfdb keyspace `qbot`, its own
   `specs/concepts/` namespace + graph-specs config. agentry runs; qbot owns its domain.
2. Baseline the corruption: `cfdb extract --keyspace qbot`, then `audit-split-brain` /
   `workspace-map` / `quality-metrics`. "qbot-core is ill" becomes **numbers**: N split-brains,
   located; the worst contexts named — that *is* the priority queue (criticality × corruption).
3. Inventory the residue: docs, old RFCs, research files, and the **git history** (the one
   source the meili loss could not erase). Harvest the existing canaries (Param-Effect,
   Compound-Stop) as already-known corruption patterns.

### 13.2 The two fence moments (why "control the beast" ≠ "finish the spec")

The **construct** beat carries **two distinct fences**, and the first is the load-bearing
beast-control:

- **Containment fence — on *characterization*.** The instant a finding is *characterized* in
  the `DiscrepancyLedger` ("this is a split-brain across sites A/B"; "this is an undocumented
  orphan constant"), a cfdb fence lands that **freezes the corruption**: no *new* instances of
  the pattern, no further spread. It needs only the *characterization*, NOT the adjudicated
  canonical — so the beast is controlled **immediately**, even though the spec is not done.
  This is the "specs are not the destination" point made operational.
- **Convergence fence — on *canonical*.** After adjudication picks the canonical, a second
  fence binds the code to it (graph-specs concept-equivalence + the "exactly one X" cfdb rule).
  This one needs the canonical decided.

Containment buys time; convergence finishes the job. The beast stops *growing* at
characterization; it is *cleaned* at cleanup.

### 13.3 A concrete thread — the stop/exit context

The queue puts **stop/exit logic** first (critical; the Compound-Stop Canary already flags it).

1. **find canonical (Phase 0).** `archaeologist` cfdb-maps every `Stop`/exit site (finds two
   divergent `compound_stop` impls); `git-crawler` runs `git log -S compound_stop` → the commit
   + message reveal whether the fork was a deliberate rule or a flaky-test hack;
   `doctrine-librarian` pulls the old stop RFC. The context's `DiscrepancyLedger`:
   `Stop.trigger_price` **converged**; two `compound_stop` **split-brain**; a `0.997` slippage
   constant with no intent **orphan**; an old "trailing-stop" doc with no code **vestige**.
   - **Containment fences land NOW** (characterization): "no third `compound_stop` site", "no
     new bare numeric stop constants." Beast frozen — before any canonical is chosen.
   - Contested semantics → salvage council (`quant-trader` + `ddd-specialist` + **operator**
     via grill). The `0.997` orphan: blast-radius high, git says "fix flaky backtest" → the
     **operator** decides rule-vs-hack (`must-decide-human`).
2. **construct.** Land the canonical `Stop` concept (qbot-core `specs/concepts/`, keyspace
   `qbot`) + the **convergence fence** (exactly one `compound_stop`, matching canonical).
3. **cleanup.** Per-brief coder salvage briefs converge the two impls to the one canonical,
   delete the rejected orphan, implement the kept vestige → **graph-specs green for the stop
   context**. It can no longer re-corrupt (fenced) or drift silently (bound).

Progress = % of contexts at 0-violations-vs-canonical; the canonical model grows context by
context.

### 13.4 What the workflow *derives* (not assumes) about lifecycle

- **Harvest crew** (archaeologist / librarian / git-crawler / council) does a **discrete,
  completable** unit per context — produce *this* context's ledger slice, then done →
  **run-to-completion**, per-brief-like, re-dispatched per context. Not staffed-standing.
- **The salvage orchestrator** carries the **accumulating** canonical model + decision history
  across many contexts → long-running-with-state → **context-bounded + auto-respawn with
  handoff** (#228), since nothing is long-lived.

→ probable model: **mixed by role** (harvest per-brief, orchestrator context-bounded). Still
flagged **to confirm**, not pinned — and note it only became answerable by walking this concrete
workflow (`feedback_self_confirming_assumption`).

### 13.5 Decisions this surfaces (ground, don't assume)

1. **Context granularity** — what is a "bounded context" in qbot-core (per crate? per aggregate
   — Order / Position / Stop / Signal / Account)? The cfdb baseline proposes; the operator
   confirms.
2. **Crew lifecycle** (§13.4) — confirm the mixed reading or correct it.
3. **Human-in-loop threshold** — every Phase-0, or only on contested / orphan items? (Cheaper:
   the crew auto-clears converged + obvious split-brains and escalates only genuine intent
   gaps.)
4. **Containment-fence catalogue** — which characterized-finding patterns get an immediate
   containment fence, and how each retires when its context converges.

### 13.6 Restore vs redesign — the canonical can be NEW, and that is where assumptions bite

"find canonical" is **not pure archaeology**. Per adjudicated concept the verdict is one of:

- **RESTORE** — the recovered original intent is correct; converge the code to it.
- **REDESIGN** — the recovered original is *wrong or outgrown* (a broken feature, a split that
  should never have existed, an architecture the domain has moved past). The canonical is then a
  **forward design**, not a recovered one — a changed concept, a **re-done RFC**, an
  **architecture change**.

And the canonical model is **discovered incrementally and is revisable**: a later context can
force re-opening an earlier canonical decision. The loop accommodates **re-RFC**, not a
one-pass reconstruction — we *find* the specs as we progress, and may change them.

**REDESIGN is exactly where `feedback_self_confirming_assumption` bites — the load-bearing
caution.** RESTORE grounds in the residue (code / git / docs / operator memory — *real
witnesses* that can contradict a wrong guess). REDESIGN **designs something not yet in the
tree** — the precise blind spot where an imported analogy (`ServiceSpec`, a sibling concept,
"how trading systems usually work") gets *confirmed* by a premise-free tree and survives council
+ adversarial dry-run. So the redesign path is bound by the discipline, not the salvage shortcut:

- **ASK the operator** for any underivable load-bearing premise (the unit model, the
  desired-state shape) — a legitimate critical-ASK, never a "should I proceed" ping
  (`feedback_self_confirming_assumption`).
- **Council if substantive** (new aggregate / port / multi-type subsystem); **RFC if
  architecture-level** — the same RFC→spec→code cascade, the canonical pre-existing the slice.
- **Never import a neighbour's shape** as the model for the redesigned thing.

So the legacy loop **forks at "find canonical":** RESTORE flows straight to construct→cleanup;
REDESIGN detours through the (assumption-guarded) design cascade — author / re-do the RFC,
council it, transcribe — then rejoins at construct→cleanup. Same fences, same convergence; the
only difference is whether the canonical was *recovered* or *authored*. The containment fences
(§13.2) still land at characterization either way — the beast is controlled while the redesign
is deliberated.
