# 2026-05-25 — Legacy Rescue Product Track (Captain Draft)

> **Status: CAPTAIN DRAFT — NOT RATIFIED.**
>
> This document proposes a **product track adjacent to** the
> `2026-05-24-next-roadmap-product-draft.md` (self-extending fleet).
> It does NOT propose a new roadmap; it slots into the existing draft
> as a second buyer story that parasitises on the same N0-N7 substrate.
>
> **Drafted 2026-05-25 by the Captain session** in conversation with
> the operator after a digression on the Understand-Anything OSS repo
> surfaced an unstated thesis: the rescue workflow used on the agentry
> daemon (and intended for qbot-core) is itself a fleet product, not
> just internal hygiene.
>
> **Still required before ratification:**
> 1. **Architects council** (the same one already gating the next
>    roadmap) reviews this track's claim that it adds zero new
>    substrate requirements to N0-N7.
> 2. **Product council** (or its successor) ranks the rescue buyer
>    story against the self-extending-fleet buyer story for
>    go-to-market sequencing.
> 3. The Surveyor officer's verb set (§ Surveyor scope) lands as a
>    spec under `specs/concepts/officer.md ## Roster` (B1).
>
> **Activates with no separate criterion** — it is an application of
> the next roadmap, not a successor to it. The first engagement (qbot-core,
> see § First testbed) can begin as soon as N0 spec (B1) drafts the
> officer protocol shape.

## Position

The next roadmap (`2026-05-24-next-roadmap-product-draft.md`) sells
agentry as **"the fleet that doesn't forget."** Forward-looking: the
fleet runs, learns, and the doctrine substrate grows.

This track sells the *retrospective* mirror image: **"the fleet that
remembers what your previous fleet should have known."**

Concretely: take an existing codebase that was assembled without
spec-first discipline — typically vibe-coded by LLM assistants, or
grown organically across years of incident-driven hotfixes — and:

1. Survey the under-spec'd bounded contexts.
2. Diagnose the high-friction zones, mixed contexts, and split-brain
   resolvers.
3. Convene councils per bounded context to produce a real conceptual
   re-architecture (RFC).
4. Mechanically transform the RFC into `specs/concepts/*.md` +
   `.cfdb/concepts/*.toml` + `.cfdb/queries/*.cypher` enforcement
   substrate.
5. Dispatch the convergence brief stream — MOVE / CREATE / DELETE /
   RENAME verbs — into the customer's fleet (or our own, if it's a
   service engagement).
6. Exit the engagement with a CI gate that blocks future drift, an
   amendment ledger (B8) of every change, and a spec corpus the
   customer's team can read.

The deliverable is **enforcement substrate**, not narration. UA, Cursor,
Copilot, and every IDE plugin produce explanations. None of them produce
a `.cfdb/queries/<rule>.cypher` that exits 30 on drift. That is the
moat.

## The rescue workflow (9 steps, manual baseline)

The operator ran this workflow by hand on the agentry daemon during the
RFC v4 work. The same shape is intended for qbot-core. Steps 1-9 are
the canonical sequence; officers (§ Officer roster) map onto step ranges.

| Step | Action | Output |
|---|---|---|
| 1 | Inventory load-bearing H1/H2 across `specs/concepts/*.md` + `docs/rfc/*.md` + `.concept-graph/*.md` | Spec coverage map: which sections have implementations, which code clusters have no spec, which spec names match no code |
| 2 | Identify high-friction zones | Heuristic score per file: churn × callers × complexity × cross-context call-edge count |
| 3 | Identify mixed bounded contexts | Files / modules where items carry multiple `bounded_context` labels |
| 4 | Diagnose each bounded context | Dossier: ownership, surface, callers, dependencies, drift candidates, canonical-resolver count |
| 5 | Identify splits needed | Bounded contexts hosting two divergent resolvers for the same concept |
| 6 | Draft in-place re-architecture | Captain-authored RFC draft, dossiers as inputs |
| 7 | Convene council for real conceptual re-architecture | 7-lens (or N-lens) council deliberation → ratified RFC |
| 8 | Transform RFC into spec + cfdb artifacts | `specs/concepts/<concept>.md` H1/H2 structure + `.cfdb/concepts/<concept>.toml` + `.cfdb/queries/<rule>.cypher` stubs |
| 9 | Converge by code MOVE / CREATE / DELETE / RENAME | Brief stream into the coder fleet; `cfdb diff` confirms convergence |

All nine steps are currently captain-driven prose work. The product
track industrialises them as officers + cfdb verbs + skills.

## Officer roster

Each rescue-workflow phase becomes a named, contracted officer per N0
(accountability protocol). The roster reuses the N0 substrate; it adds
no new platform requirements.

| Phase | Officer | Owns | Determinism |
|---|---|---|---|
| 1, 2, 3 (inventory) | **Surveyor** | `enrich-spec-sections`, `enrich-item-docs`, `survey-specs`, `mixed-context`, `friction` reports | deterministic; runs as a probe brief |
| 4, 5 (per-BC diagnosis) | **Diagnostician** | `/diagnose-bc` skill; consumes Surveyor output, produces dossier per BC | mostly deterministic + bounded LLM annotation |
| 6, 7 (re-architecture) | **Architect** | convenes 7-lens `/pre-council`, hands council the dossier, captures RFC | interpretive — council is the work |
| 8 (artifacts) | **Transformer** | `/rfc-to-artifacts`: RFC.md → `specs/concepts/*.md` + `.cfdb/concepts/*.toml` + `.cfdb/queries/*.cypher` stubs | mechanical; pure brief verbs |
| 9 (converge) | **Convergence officer** | brief authoring for MOVE / CREATE / DELETE / RENAME, dispatches into the coder fleet, observes via `cfdb diff` | mechanical — already what Captain does today |
| Cross-cutting | **Commandant** (N1 / #612) | sequences the rescue across BCs, prioritises by Surveyor's `friction` ranking | strategic |

Every officer is a `specs/concepts/officer.md ## <Role>` entry once N0
(B1) lands. Verdict shapes differ per role; the read/write contract is
shared.

## Substrate audit — what exists vs what is new

The thesis: **the rescue substrate is ~70% already built.** The
remaining 30% is officer-shaped wrappers + a handful of cfdb verbs.

### What already exists

| Asset | Status | Used for |
|---|---|---|
| `cfdb` (Rust + PHP + TS extractors) | shipped | step 1-5 substrate facts |
| `cfdb-extractor-php`, `cfdb-extractor-ts` | shipped | qbot-core has Rust + PHP, both covered |
| `cfdb scope <context>` | shipped | step 4 raw dossier data |
| `cfdb enrich-rfc-docs` | shipped (stub → impl per #43 slice 43-D / #107) | step 1 RFC cross-ref |
| `cfdb enrich-bounded-context` | shipped (#43 slice 43-E / #108) | step 3 substrate |
| `cfdb enrich-metrics` | shipped (RFC-036 / #203, feature-gated) | step 2 substrate |
| `cfdb enrich-git-history` | shipped (#43 slice 43-B / #105) | step 2 churn signal |
| `cfdb enrich-reachability` | shipped (#43 slice 43-G / #110) | step 5 reach analysis |
| `cfdb diff` + `cfdb classify` | shipped | step 9 convergence verification |
| `cfdb check T1` | shipped (#101) | step 1 orphan-concept detection |
| `graph-specs check` | shipped | step 8 verification gate post-transform |
| `/pre-council` | shipped (skill) | step 7 council mechanism |
| `/discover` + `/prescribe` | shipped | step 4 per-BC pre-flight (already used inside agentry) |
| Spec-cited verb discipline (CLAUDE.md) | shipped | step 9 brief authoring |

### What is new for the rescue track

| New asset | Type | Scope | Effort |
|---|---|---|---|
| `cfdb enrich-spec-sections` | enrichment pass | populates `:Concept.summary` + `:Concept.facets` from H1/H2 in `specs/concepts/*.md` + `.concept-graph/*.md` | 1 day |
| `cfdb enrich-item-docs` | enrichment pass | populates `:Item.summary` from rustdoc / phpdoc / jsdoc | 1-2 days |
| `cfdb survey-specs` | survey verb | aggregation: covered / orphan / unmatched per H1/H2 | 1 day |
| `cfdb friction` | survey verb | weighted score; parameter file in `.cfdb/` | 1-2 days |
| `cfdb mixed-context` | survey verb | items whose neighborhood spans multiple `bounded_context` labels | half-day |
| `/diagnose-bc` | skill | bundles Surveyor outputs into a council-ready dossier | 1 day |
| `/draft-rearchitecture` | skill | LLM-assisted; dossier in, draft RFC out for council review | 2-3 days |
| `/rfc-to-artifacts` | skill | RFC.md → specs/concepts + .cfdb/concepts + .cfdb/queries templates | 2-3 days |
| Surveyor / Diagnostician / Architect / Transformer / Convergence officer specs | spec | one `specs/concepts/officer.md ## <Role>` entry each | 2-3 days total once N0 (B1) lands |

**Total greenfield work**: ~12-15 days of officer + skill + verb
authoring, against a substrate that is already ~70% complete. No new
platform requirements (storage, message bus, deployment infra).

### What is explicitly NOT new

We do not need a dashboard, a tree-sitter integration, an LLM-summary
pipeline (beyond bounded gap-fill in `enrich-item-docs`), a new query
language, a new storage format, or a new deployment shape. UA's
contributions to this workflow are zero (see § Why not just adopt UA).

## Integration with `2026-05-24-next-roadmap-product-draft.md`

This track parasitises on N0 / B8 / B5 / N6 / N7 and adds no new
gating dependencies. The architects council should verify the claim;
the table below is the Captain's audit.

| Roadmap item | What rescue track needs from it | New requirement? |
|---|---|---|
| **#968 god-fn splits** | (none directly — rescue runs against customer codebases, not agentry's daemon) | No |
| **N0 — Accountability protocol** | Officer protocol is the substrate for the 5 rescue officers | No — uses the existing N0 shape verbatim |
| **N2 — Doctrine-amendment loop** | Optional — if the customer engagement runs long enough, dreaming generates rescue-specific doctrine | No new requirement |
| **N3 — Portfolio dispatch** | Optional — Convergence officer could dispatch N variants of a MOVE brief in parallel | No new requirement |
| **N5 — Memory tier** | Optional — per-engagement memory tier holds the dossier corpus | No new requirement |
| **N6 — Observability stream** | Surveyor outputs + Convergence brief stream tap N6 for the engagement progress surface | No — uses existing stream contract |
| **N7 — Enterprise control plane** | Required for enterprise rescue engagements — policy hooks gate destructive verbs (DELETE / RENAME) per customer policy | No new requirement; uses N7 hooks as-defined |
| **B5 — brief-replay** | Required deliverable surface: every rescue engagement ships with replayable brief log | No new requirement |
| **B8 — amendment ledger** | Required deliverable: the rescue's audit trail is the B8 ledger over the engagement window | No new requirement |
| **B9 — intake fence** | Optional — fence the Diagnostician's draft-RFC briefs | No new requirement |

**Net: zero new platform dependencies.** The rescue track adds officers
+ skills + cfdb verbs. Every piece of platform substrate it consumes
is already in N0-N7 scope.

### Where rescue track sits in the cluster DAG

```
#968 (structural ceiling — agentry self-hygiene, not customer rescue)
   │
   ├──> N0 ──> Rescue officers (Surveyor / Diagnostician / Architect /
   │              Transformer / Convergence) instantiate the protocol
   │
   ├──> B5 + B8 ──> Engagement deliverable surfaces
   │
   ├──> N6 ──> Engagement-progress observability surface
   │
   └──> N7 ──> Enterprise gating on destructive convergence verbs
```

The rescue track has its **own** cluster-DAG entry: **R0 — Rescue
officer roster + cfdb survey verbs.** R0 is unblocked once N0 spec
(B1) lands, and ships independently of N0 impl — because R0 doesn't
gate on the N0 contract suite (B7); it composes against the spec.

This gives the rescue track an **earlier ship path** than most N-items.
Captain claim, pending architects council validation: R0 ships as soon
as B1 spec lands, regardless of N0 impl progress.

## Sequencing

Captain proposal (the architects council should ratify or amend):

1. **R0a — Surveyor verbs** (3 cfdb verbs + 2 enrichment passes).
   Deterministic, no LLM. Dogfoodable against agentry itself today.
   Ships within the current roadmap (P0-P4 of `2025-05-23-roadmap.md`),
   not the next one — they are pure cfdb extensions.
2. **R0b — Surveyor officer spec** (`officer.md ## Surveyor`). Lands
   alongside or just after B1 (N0 spec).
3. **R0c — Transformer skill** (`/rfc-to-artifacts`). Most mechanical
   of the LLM-touching steps. Validated against the agentry daemon
   re-architecture (RFC v4) as a known-good input.
4. **R0d — Diagnostician + Architect officers**. After R0a-c ship and
   the workflow is dogfooded once end-to-end.
5. **R0e — Convergence officer formalisation**. Mostly a packaging of
   what the Captain already does.

R0a is the *de-risking slice*. If R0a verbs produce useful Surveyor
reports against agentry itself within a week, the rest follows. If R0a
produces noise, the workflow is wrong and we stop before sinking
officer-spec time.

## First testbed — qbot-core

qbot-core is the named first engagement (operator confirmation,
2026-05-25). Characteristics that make it a good testbed:

- **Scale.** 74 crates. Captain context window cannot hold it
  monolithically; officer decomposition is forced, not optional.
- **Mixed language.** Rust + PHP. Exercises `cfdb-extractor-php`
  alongside the Rust extractor — proves the rescue toolchain
  generalises beyond Rust before any customer engagement.
- **Operator-known shape.** The operator already has a mental model of
  qbot-core's bounded contexts; Surveyor outputs can be ground-truthed
  against operator knowledge before the workflow is trusted on a
  customer codebase.
- **Internal scope.** No customer-facing deliverable risk — the rescue
  workflow can iterate without contractual pressure.
- **Sunk-cost forcing function.** qbot-core's rescue is on the
  operator's plate regardless; the question is "do it by hand again" vs
  "use it to prove the rescue toolchain works". The product track wins
  both outcomes if the toolchain works, and loses only the toolchain
  delta if it doesn't.

### Suggested qbot-core engagement shape

1. **Week 1 — R0a verbs ship**, run Surveyor against qbot-core. Output:
   spec coverage map + friction ranking + mixed-context list.
2. **Week 2 — manual diagnosis** of the top-3 friction zones using
   Surveyor outputs as inputs. Captain authors dossiers by hand
   (validates Diagnostician scope before automating).
3. **Week 3 — manual council** on the top-1 bounded context, capturing
   the Architect's workflow.
4. **Week 4 — Transformer skill ships**, mechanical RFC→artifacts pass
   on the council output. `graph-specs check` validates the result.
5. **Week 5+ — Convergence briefs** dispatch into the coder fleet
   against qbot-core's actual code.

If steps 1-4 complete within their week budgets, the toolchain is real
and the Diagnostician + Architect officer formalisation (R0d) begins.
If any step blows budget by 2x, we stop and root-cause.

## Buyer story / pitch

**Pitch language (Captain draft, pending council):**

> **"You have 200,000 lines of code your team's been afraid to touch
> for two years. We give you back a codebase with a CI gate that
> blocks the next person from making it worse."**

**Differentiators:**

| Competitor | What they ship | What we ship |
|---|---|---|
| Understand-Anything | LLM-narrated knowledge graph + dashboard | Enforcement substrate (Cypher rules + spec H1/H2 contracts) that fails CI on drift |
| Cursor / Copilot rewrites | LLM rewrites a file at a time | Bounded-context-scoped re-architecture, council-ratified, audit-trailed |
| Consultancy engagement | Slide deck + recommendations | Working `.cfdb/` + `specs/concepts/` substrate the customer's CI runs |
| AI code-review tools | Per-PR commentary | Drift triggers (`cfdb check T1/T3`) that catch architectural regressions before review |

**Recurring revenue hook:** the customer's CI now runs `cfdb check` +
`graph-specs check` on every PR. Re-audit engagements (quarterly,
typically) re-run the Surveyor against the evolved codebase and
identify new under-spec'd zones as the codebase grows. The customer
cannot keep the substrate cleanly without the re-audit cadence — the
spec corpus rots without active curation. This is the stickiness.

**Demo arc (Captain draft, 5 minutes):**

1. Hand customer's repo to agentry. Surveyor runs in 30 seconds; out
   pops the spec coverage map. *"You have 12 bounded contexts, 4 of
   them have no specs, 2 are split-brained between modules A and B."*
2. Pick the worst friction zone. Diagnostician dossier in 60 seconds.
   *"This concept is resolved by 3 different paths; here are the
   bypass call sites; here are the entry points that diverge."*
3. Architect convenes a 7-lens council on screen. Council produces a
   draft RFC in 5 minutes. Customer's senior engineer reviews.
4. Transformer runs in 10 seconds. Out pops `specs/concepts/<X>.md`
   + `.cfdb/concepts/<X>.toml` + `.cfdb/queries/<X>.cypher`. Run
   `cfdb check`: green.
5. Show the convergence briefs that would land. Customer's CI runs
   `graph-specs check` on the proposed change. Drift caught,
   refactored, gate passes.

## Why not just adopt UA (Understand-Anything)

The Understand-Anything OSS repo (MIT, ~22.5k★, Lum1104/Understand-Anything)
ships a tree-sitter + LLM pipeline that produces a JSON knowledge graph
and an interactive dashboard. Captain investigation (2026-05-25)
concluded **adopt-zero, rebuild-zero**, for three reasons:

1. **Determinism mismatch.** UA's `graph-reviewer` agent is LLM-as-judge
   over the extraction output. Agentry doctrine explicitly rejects
   self-certification (CLAUDE.md §5). UA's design is incompatible with
   the enforcement-grade output the rescue track requires.
2. **Coverage redundancy.** `cfdb-extractor-php` and `cfdb-extractor-ts`
   already exist. UA's tree-sitter coverage is not a capability gain.
3. **Storage / query split-brain.** UA writes `.understand-anything/knowledge-graph.json`;
   cfdb writes a PetGraph keyspace + canonical JSONL. Adopting UA adds
   a parallel store with parallel query semantics — the exact
   anti-pattern spec-first discipline (CLAUDE.md ## Spec-first
   discipline) exists to prevent.

The one UA idea worth borrowing is **a visualisation layer over cfdb's
JSONL dump** — bounded contexts as colored clusters, call edges
between. This is optional, ~1 week, only useful during council review,
and explicitly out of scope for R0a-R0e. Filing as a successor-track
item only.

## Risks

| Risk | Likelihood | Mitigation |
|---|---|---|
| **R0a verbs produce noise on qbot-core**, not signal | medium | Stop at end of week 1; debug heuristic weights; do not proceed to R0c |
| **Diagnostician dossiers are not council-ready** without heavy Captain rewriting | medium | R0d is deferred until R0c ships; manual diagnosis weeks 2-3 validates scope first |
| **Transformer mechanical transform is interpretive in practice** (RFC sections do not map cleanly to spec H1/H2) | medium-high | First Transformer invocation is on RFC v4 (known-good input from agentry daemon work); if that fails, the skill's scope is wrong |
| **Customer codebase lacks rustdoc/phpdoc**, so `enrich-item-docs` is empty for >50% of items | high | `enrich-llm-summaries` as bounded gap-fill, only on items with empty summaries; cached by `(file_sha, qname)` |
| **Convergence verbs destroy customer code** beyond rollback | low (we control brief dispatch) | N7 policy hooks gate destructive verbs (DELETE / RENAME) per customer policy; B5 replay is the rollback proof; engagement contract carries explicit dry-run-first clause |
| **The under-spec'd code is correct and the missing spec is the bug** (i.e. the rescue would produce churn that loses real semantics) | medium | Architect council is mandatory before Convergence — humans (or doctrine-grade officers) ratify the re-architecture before MOVE/DELETE verbs dispatch |
| **Buyer story dilutes the next-roadmap pitch** ("agentry that doesn't forget") | low-medium | The rescue pitch is *retrospective* mirror of the self-extending-fleet pitch; same substrate, two segments — exactly the strand-3 framing in the next roadmap |

## Open questions for the architects council

The product council ratified the next roadmap by buyer/segment value.
This track adds an additional buyer story but no new substrate
demands. The architects council should rule on:

1. **R0 cluster placement.** Add as parallel cluster R0 in the next
   roadmap's DAG? Add as appendix to the next roadmap? Spin out as a
   separate product track document referenced from the next roadmap?
2. **R0a placement in the current roadmap.** R0a verbs are pure cfdb
   extensions and could ship inside `2025-05-23-roadmap.md` P0-P4
   without waiting for the next roadmap to activate. Approve early
   ship?
3. **First-customer sequencing.** qbot-core (operator's project) as
   first testbed is approved. After qbot-core, do we want agentry
   itself as the second testbed (proves self-hosted rescue), or jump
   straight to a customer codebase?
4. **N6 surface allocation.** The rescue track wants an
   engagement-progress observability surface (Surveyor → Diagnostician
   → Architect → Transformer → Convergence transitions). Is this a
   third N6 surface, or an extension of the "officer reasoning trace"
   surface already in scope?
5. **N7 policy hook scope for rescue.** Destructive convergence verbs
   (DELETE / RENAME) need policy gates per customer. Does this exceed
   N7's current "kill switch + multi-tenant isolation" scope, or is it
   a natural extension?
6. **Rescue-specific doctrine surface.** Does the rescue track want
   its own `specs/concepts/rescue.md`, or does it live as a section
   under `officer.md ## Roster`?

## Activation

R0a (Surveyor verbs) can begin **today** — it requires no roadmap
activation, only the operator's go-ahead on the cfdb verb shape. The
rest of the track activates with the next roadmap, per its tier-split
activation criterion.

## Sources

- `docs/2026-05-24-next-roadmap-product-draft.md` — the next roadmap
  this track integrates with
- `docs/2025-05-23-roadmap.md` — current roadmap (P0-P4 binding)
- `docs/captain-doctrine.md` — Captain mode rules
- `~/workspaces/cfdb/README.md` — cfdb capability surface
  (Rust + PHP + TS extractors, enrichment passes, Cypher queries)
- `https://github.com/Lum1104/Understand-Anything` — OSS repo
  evaluated and dismissed (see § Why not just adopt UA)
- Operator confirmation 2026-05-25: qbot-core is the named first
  testbed
- Conversation 2026-05-25 (Captain session) — the rescue workflow's
  9-step shape, mapped from the manual workflow used on agentry's
  daemon to produce RFC v4
