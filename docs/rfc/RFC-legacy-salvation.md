# RFC: Legacy-Salvation — reconstructing and converging a corrupted domain

- **Status:** DRAFT (pre-council) — Captain-authored 2026-06-20, awaiting council
  ratification per `CLAUDE.md ## Captain role — spec owner` (RFCs are produced by
  council; the Captain authors the draft the council deliberates).
- **Bounded context:** a NEW capability of the agentry runner — *salvage* — distinct
  from agentry-self orchestration.
- **Relates to / composes with:**
  - `specs/drafts/topology_reconciler.md` — the **actuated reconciler** model (REUSED;
    this is its domain-altitude instance with a reconstruction Phase-0).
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

**The only structural difference from the topology-reconciler is Phase 0.** A standing
topology has a declared desired state; a salvaged domain must *reconstruct* its desired
state from corrupted witnesses before the loop can run.

---

## 3. Concepts

### 3.1 CanonicalDomainModel

The reconstructed, adjudicated desired state of the client's business domain: the set of
bounded contexts, concepts, and invariants the stack *should* hold, each with exactly one
owning context. Authored as **prose specs** (graph-specs concept docs, no code fences),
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
The ledger is the artifact that *replaces the lost meili index* — as a re-derivable
derivation, not a store.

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
human-or-council-blessed) vs `canonical-provisional` (inferred, human-pending). Provisional
concepts live in `specs/drafts/` (gate-ignored) and **graduate** into the client's
`specs/concepts/` when confidence reaches confirmed — the same draft→promote mechanism
agentry already uses, with confidence as the promotion gate.

### 3.5 SalvageSlice

The per-bounded-context unit of Phase-1 convergence: (1) land the context's canonical
spec → (2) land the cfdb fence against *that context's* specific corruption pattern →
(3) fleet salvage briefs converge the code → (4) graph-specs green for that context.
Vertical by construction (one context, end to end), prioritized by
**business-criticality × corruption-severity**.

---

## 4. The crew / topology

The split between **intent-layer adjudication** (Captain + human + council) and
**code-layer implementation** (the fleet) is load-bearing and absolute — co-genesis
(designing the canonical model *and* the code together, mid-implementation) is the exact
ball-of-mud process that produced qbot-core's split-brains.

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

1. **Extend the grounded-fact `AssertionAnchor` family** to git-history and doc/old-RFC
   anchors (re-runnable `git log -S` / `git show` / file reads). Without it the archivist's
   evidence is not accountable and Phase 0 is unverifiable.
2. **The `DiscrepancyLedger`** concept + artifact (N-way, multi-source, business-semantic) —
   generalizing `audit-split-brain`. The re-derivable replacement for the meili index.
3. **A confidence / provenance dimension** on salvage specs (`canonical-confirmed` vs
   `provisional`) with the draft→promote graduation gated on confidence.
4. **A salvage topology + crew** (archaeologist + doctrine-librarian/git-crawler + ddd +
   quant-trader + human) — intent-layer, sequential where ordered, council where contested.
5. **The legacy-salvation campaign loop** — the domain-altitude reconciler tracking per-context
   convergence and driving the next `SalvageSlice`.
6. **Per-repo, per-context enforcement scoping** for cfdb/graph-specs on a corrupted repo
   (green context-by-context; no baseline).

---

## 10. Open questions for council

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
- **`topology_reconciler.md`** reconciles *fleet composition* (which role-instances run).
  Legacy-salvation reconciles a *business-domain model*. Same actuated shape, different
  desired state, different altitude.
- **`reconciler.md`** (brief-FSM) repairs in-flight *brief state*. Unrelated; shares only the
  word "reconcile."
- **`audit-split-brain`** detects code-only structural duplication. The `DiscrepancyLedger`
  is its multi-source, business-semantic generalization with provenance and adjudication.
