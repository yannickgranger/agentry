# 2026-05-25 — Legacy Rescue Product Track v2 (Dreaming-in-Rescue-Mode)

> **Status: CAPTAIN DRAFT v2 — NOT RATIFIED.**
>
> v1 framed rescue as a parallel workflow with its own 5-officer
> roster + 3 skills + 5 cfdb verbs. v2 collapses rescue into
> **dreaming-in-rescue-mode** — the rescue 9-step recipe is what the
> dreaming engine executes when a Captain instance is configured for
> rescue-mode operation. Officer roster shrinks; substrate dependency
> on dreaming + QoS becomes explicit.
>
> Integrates with `docs/roadmap/next-next-admiral-captain-hierarchy.md` (preview v3) as
> cluster R0. The fleet hierarchy (Admiral / Captain / Officer) and
> per-target-repo doctrine ownership rule from that doc are
> load-bearing here.
>
> **v2 reframe authored 2026-05-25** by the Captain session after the
> operator named QoS as a network-style scheduler primitive and
> generalised Captain into a fleet role-type. The rescue track stops
> being a "second product" and becomes "the second activation mode
> of the self-improving loop."
>
> **Still required before ratification:**
> 1. **Architects council** ratifies R0's status as cluster in
>    preview v3 (companion doc).
> 2. **Product council** ranks the rescue buyer story against the
>    self-extending-fleet buyer story for go-to-market sequencing.
> 3. The Surveyor officer's verb set (§ Surveyor scope) lands as a
>    spec under `specs/concepts/officer.md ## Roster` (B1).

## v2 reframe summary

| Aspect | v1 framing | v2 framing |
|---|---|---|
| Workflow position | Parallel product track adjacent to next-roadmap | **Cluster R0** of next-roadmap (preview v3), parasitic on N0 / B5 / B8 / N6 / N7 / B11 |
| Engine | New rescue-specific workflow | **Dreaming engine running in rescue-mode** |
| Officer roster | 5 dedicated officers (Surveyor / Diagnostician / Architect / Transformer / Convergence) | 1 dedicated officer (Surveyor); 4 absorbed into existing dreaming-crew + Captain responsibilities |
| Activation | Operator-initiated engagement | Two modes: **continuous** (QoS-reserved maintenance lane) + **one-shot** (operator engagement) |
| Captain shape | Implicit single Captain | **Captain-per-engagement** — Admiral spawns a dedicated Captain instance for each rescue engagement |
| Doctrine destination | Implicit (which repo's `specs/concepts/`?) | **Customer's repo**, NOT agentry's. Per-target-repo doctrine ownership (preview v3). |
| QoS dependency | Not surfaced | Load-bearing: continuous mode requires B11 reserved-bandwidth lane |
| Greenfield work | 5 officers + 3 skills + 5 cfdb verbs (~12-15 days) | **3 cfdb verbs + 2 enrichment passes + 1 skill + 1 officer spec** (~6-8 days) once dreaming substrate + B11 land |

**Net effect of the reframe:** less code to write, clearer doctrine
home, two activation surfaces instead of one. The 9-step rescue
workflow is unchanged — it's the recipe — but the engine that
executes it is the existing dreaming substrate, not a new fork.

## Position

The next roadmap (`docs/roadmap/next-next-admiral-captain-hierarchy.md` v3) sells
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
   substrate **in the customer's repo, not agentry's**.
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

**v2 framing:** the above is the **rescue recipe** dreaming executes.
The engine — Trigger taxonomy, MetaCaptain dispatcher, DiagnosticCrew
roster, OpsDispatcher — already exists in `specs/concepts/dreaming.md`.
Rescue mode is one configuration of that engine, distinguished by:
- Captain instance dedicated to the engagement (vs steady-state)
- Surveyor-driven trigger source (vs lesson-driven)
- Output artifacts land in target_repo (vs agentry-self)
- B11 reserved-bandwidth lane sized for engagement throughput

## The rescue workflow (9 steps, recipe unchanged from v1)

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
| 8 | Transform RFC into spec + cfdb artifacts | `specs/concepts/<concept>.md` H1/H2 structure + `.cfdb/concepts/<concept>.toml` + `.cfdb/queries/<rule>.cypher` stubs **in target_repo** |
| 9 | Converge by code MOVE / CREATE / DELETE / RENAME | Brief stream into the coder fleet; `cfdb diff` confirms convergence |

All nine steps are currently captain-driven prose work. The product
track industrialises them as officers + cfdb verbs + skills — **most
of which already exist in the dreaming substrate**.

## Officer roster (v2 — collapsed against dreaming-crew)

Each rescue-workflow phase becomes a named, contracted officer per N0
(accountability protocol). v2 audits which officers are **pure-rescue
roles** (new under R0) vs **dreaming-crew roles** (already specified
in `specs/concepts/dreaming.md`, reusable in rescue-mode).

| Phase | Officer | Owns | Source | Determinism |
|---|---|---|---|---|
| 1, 2, 3 (inventory) | **Surveyor** | `enrich-spec-sections`, `enrich-item-docs`, `survey-specs`, `mixed-context`, `friction` reports | **NEW under R0** | deterministic; runs as a probe brief |
| 4, 5 (per-BC diagnosis) | **Diagnostician** | `/diagnose-bc` skill; consumes Surveyor output, produces dossier per BC | **Dreaming-crew role** (extends existing `cfdb-sweeper` + `clean-arch-auditor` outputs) | mostly deterministic + bounded LLM annotation |
| 6, 7 (re-architecture) | **Architect** | convenes 7-lens `/pre-council`, hands council the dossier, captures RFC | **Captain responsibility** — Captain instance already convenes councils per `dreaming.md ## LessonCouncil` precedent; rescue mode adds the dossier-input shape | interpretive — council is the work |
| 8 (artifacts) | **Transformer** | `/rfc-to-artifacts`: RFC.md → `specs/concepts/*.md` + `.cfdb/concepts/*.toml` + `.cfdb/queries/*.cypher` stubs | **Dreaming-crew role** (`doctrine-amendment-proposer` from N2 — same output shape, RFC input instead of lesson input) | mechanical; pure brief verbs |
| 9 (converge) | **Convergence** | brief authoring for MOVE / CREATE / DELETE / RENAME, dispatches into the coder fleet, observes via `cfdb diff` | **Captain responsibility** — what the Captain already does on every brief; rescue mode adds EPIC-composition for ordered convergence | mechanical — already what Captain does today |
| Cross-cutting | **Captain instance** (dedicated to engagement) | sequences the rescue across BCs, prioritises by Surveyor's `friction` ranking, owns engagement lifecycle | **Captain instance** (per-engagement per fleet hierarchy v3) | strategic |
| Cross-cutting | **Admiral** | spawns the engagement Captain, routes critical-problem escalations from the engagement | **Admiral** (per fleet hierarchy v3) | strategic |

**Net new role specs under R0:** 1 (Surveyor). **Net new skills:** 1
(`/rfc-to-artifacts`, but this overlaps strongly with the
`doctrine-amendment-proposer` from N2 — they likely share
implementation). **Net new cfdb verbs:** 3 (`survey-specs`,
`mixed-context`, `friction`) + 2 enrichment passes (`enrich-spec-sections`,
`enrich-item-docs`).

Compared to v1's "5 officers + 3 skills + 5 cfdb verbs", v2 is roughly
half the greenfield surface.

## Doctrine ownership (v2 — load-bearing)

**Per the next-roadmap v3 amendment, doctrine is per-target_repo. No
cross-project contamination.**

The Transformer's output — `specs/concepts/*.md`,
`.cfdb/concepts/*.toml`, `.cfdb/queries/*.cypher` — lands in the
**customer's repo**. The Captain instance dedicated to the engagement
authors verbs against the customer's tree, never agentry's tree.

**What lives in the customer's repo (engagement deliverable):**
- The full `specs/concepts/*.md` corpus produced by the rescue
- The `.cfdb/concepts/*.toml` bounded-context registry
- The `.cfdb/queries/*.cypher` enforcement rules
- A CI workflow that runs `graph-specs check` + `cfdb check` on every PR
- The B8 amendment-ledger entries for every doctrine + code change
  during the engagement (audit trail the customer keeps)

**What stays in agentry (engagement infrastructure):**
- The Captain instance's role spec (Captain instance dies with the
  engagement, but the role spec for "rescue-mode Captain" lives in
  agentry's `specs/concepts/officer.md`)
- The Surveyor officer's role spec + cfdb verbs binary
- The Transformer skill (`/rfc-to-artifacts`)
- The engagement's trace stream (Admiral observes via N6)

**What does NOT happen:** a lesson observed during the qbot-core
rescue does NOT auto-promote into agentry's `specs/concepts/`. If the
pattern recurs across multiple engagements and warrants a doctrine
amendment in agentry itself, that amendment goes through agentry's
council via agentry-self-host-v0, not through the rescue track.

## Substrate audit (v2 — what exists vs what is new, condensed)

The v1 thesis was "rescue substrate is ~70% built." **v2 thesis: rescue
substrate is ~85% built once dreaming + B11 land** — the remaining ~15%
is Surveyor verbs + the Transformer-skill ergonomics.

### What already exists

| Asset | Status | Used for |
|---|---|---|
| `cfdb` (Rust + PHP + TS extractors) | shipped | step 1-5 substrate facts |
| `cfdb-extractor-php`, `cfdb-extractor-ts` | shipped | qbot-core has Rust + PHP, both covered |
| `cfdb scope <context>` | shipped | step 4 raw dossier data |
| `cfdb enrich-rfc-docs` | shipped | step 1 RFC cross-ref |
| `cfdb enrich-bounded-context` | shipped | step 3 substrate |
| `cfdb enrich-metrics` | shipped (feature-gated) | step 2 substrate |
| `cfdb enrich-git-history` | shipped | step 2 churn signal |
| `cfdb enrich-reachability` | shipped | step 5 reach analysis |
| `cfdb diff` + `cfdb classify` | shipped | step 9 convergence verification |
| `cfdb check T1` | shipped | step 1 orphan-concept detection |
| `graph-specs check` | shipped | step 8 verification gate post-transform |
| `/pre-council` | shipped (skill) | step 7 council mechanism |
| `/discover` + `/prescribe` | shipped | step 4 per-BC pre-flight |
| Spec-cited verb discipline (CLAUDE.md) | shipped | step 9 brief authoring |
| **Dreaming engine** (`agentry:dreaming:triggers`, `meta_captain_dispatcher`, OpsDispatcher) | partially shipped (per `dreaming.md`) | **executes the 9-step recipe in rescue-mode** |
| **Captain CLI** (`captain dispatch`, `captain ground`, `captain freshness`) | shipped | **Captain-per-engagement spawn target** |

### What is new for R0 (v2 — narrower than v1)

| New asset | Type | Scope | Effort | Owns |
|---|---|---|---|---|
| `cfdb enrich-spec-sections` | enrichment pass | populates `:Concept.summary` + `:Concept.facets` from H1/H2 in `specs/concepts/*.md` + `.concept-graph/*.md` | 1 day | R0a |
| `cfdb enrich-item-docs` | enrichment pass | populates `:Item.summary` from rustdoc / phpdoc / jsdoc | 1-2 days | R0a |
| `cfdb survey-specs` | survey verb | aggregation: covered / orphan / unmatched per H1/H2 | 1 day | R0a |
| `cfdb friction` | survey verb | weighted score; parameter file in `.cfdb/` | 1-2 days | R0a |
| `cfdb mixed-context` | survey verb | items whose neighborhood spans multiple `bounded_context` labels | half-day | R0a |
| `/diagnose-bc` | skill | bundles Surveyor outputs into a council-ready dossier | 1 day | R0d |
| `/rfc-to-artifacts` | skill | RFC.md → specs/concepts + .cfdb/concepts + .cfdb/queries templates | 2-3 days | R0c (likely shared with `doctrine-amendment-proposer` from N2) |
| **Surveyor officer spec** | spec | `specs/concepts/officer.md ## Surveyor` | half-day once N0 (B1) lands | R0b |

**Total greenfield work**: ~6-8 days of cfdb verbs + skill +
half-officer-spec work, against an already-built dreaming engine +
~70% cfdb substrate. **Subtracted from v1**: Diagnostician /
Architect / Transformer / Convergence officer specs (4 specs) — these
are dreaming-crew + Captain responsibilities already, not new specs.

### What is explicitly NOT new

We do not need a dashboard, a tree-sitter integration, an LLM-summary
pipeline (beyond bounded gap-fill in `enrich-item-docs`), a new query
language, a new storage format, or a new deployment shape. We also do
NOT need a new dispatcher, a new trigger taxonomy, a new Captain
class, or a new officer-protocol fork — those come from N0 + B1 +
dreaming substrate. UA's contributions to this workflow are zero
(see § Why not just adopt UA).

## Integration with `docs/roadmap/next-next-admiral-captain-hierarchy.md` v3

This track integrates as **cluster R0** of preview v3 (companion doc).
R0 parasitises on N0 / B5 / B8 / N6 / N7 / **B11** (QoS, v3 addition)
and adds no new gating dependencies.

| Roadmap item | What rescue track needs from it | New requirement? |
|---|---|---|
| **#968 god-fn splits** | (none directly — rescue runs against customer codebases, not agentry's daemon) | No |
| **N0 — Accountability protocol** | Officer protocol is the substrate for Surveyor + the Captain instance + Admiral; Captain absorbed into N0 per v3 | No — uses the existing N0 shape verbatim |
| **N1 — Admiral authors role-instances** (v3 reframe) | Required for one-shot mode: Admiral spawns the engagement Captain; required for spawning Surveyor sub-fleet | No new requirement — N1 IS the v3 reframe driven partly by this track |
| **N2 — Doctrine-amendment loop** | Required: Transformer skill is `doctrine-amendment-proposer` for rescue inputs (RFC instead of lesson cluster) | No new requirement; shared skill implementation |
| **N3 — Portfolio dispatch** | Optional — Convergence officer could dispatch N variants of a MOVE brief in parallel | No new requirement |
| **N5 — Memory tier** | Required: per-engagement memory tier holds the dossier corpus, per-target_repo per v3 | No new requirement |
| **N6 — Observability stream** | Surveyor outputs + Convergence brief stream tap N6 for the engagement progress surface | No — uses existing stream contract |
| **N7 — Enterprise control plane** | Required for enterprise rescue engagements — policy hooks gate destructive verbs (DELETE / RENAME) per customer policy | No new requirement; uses N7 hooks as-defined |
| **B5 — brief-replay** | Required deliverable surface: every rescue engagement ships with replayable brief log | No new requirement |
| **B8 — amendment ledger** | Required deliverable: the rescue's audit trail is the B8 ledger over the engagement window | No new requirement |
| **B9 — intake fence** | Optional — fence the Diagnostician's draft-RFC briefs | No new requirement |
| **B11 — QoS scheduler** (v3 NEW) | **Required for continuous mode**: reserves maintenance-lane bandwidth for the rescue Captain so feature work doesn't starve the engagement | Shared dependency — B11 is roadmap-level, not R0-specific |

**Net: zero new platform dependencies.** R0 consumes N0-N7 + B11.
The one v3-driven net-new substrate (B11) is shared with all
continuous-mode dreaming work, not specific to R0.

### Where rescue track sits in the cluster DAG

```
#968 (structural ceiling — agentry self-hygiene, not customer rescue)
   │
   ├──> N0 ──> Captain-instance + Surveyor officer (R0 consumes
   │              the N0 officer protocol verbatim)
   │
   ├──> B5 + B8 ──> Engagement deliverable surfaces
   │
   ├──> N6 ──> Engagement-progress observability surface
   │
   ├──> N7 ──> Enterprise gating on destructive convergence verbs
   │
   └──> B11 ──> Continuous-mode QoS reservation for rescue Captain
                 instances; one-shot mode optional (operator
                 attention IS the reservation in one-shot)
```

The rescue track is **cluster R0** in preview v3's DAG. R0 unblocks on
B1 (N0 spec) + B11 (QoS spec for continuous mode); R0a ships
independently of the next-roadmap activation since the Surveyor cfdb
verbs are pure cfdb extensions.

## Sequencing (v2 — adjusted for Captain-per-engagement)

Captain proposal (the architects council should ratify or amend):

1. **R0a — Surveyor verbs** (3 cfdb verbs + 2 enrichment passes).
   Deterministic, no LLM. Dogfoodable against agentry itself today.
   Ships within the current roadmap (P0-P4 of `docs/roadmap/current-the-agentry-way.md`),
   not the next one — they are pure cfdb extensions.
2. **R0b — Surveyor officer spec** (`officer.md ## Surveyor`). Lands
   alongside or just after B1 (N0 spec).
3. **R0c — Transformer skill** (`/rfc-to-artifacts`, likely shared
   with N2's `doctrine-amendment-proposer`). Validated against the
   agentry daemon re-architecture (RFC v4) as a known-good input.
4. **R0d — Diagnostician + Architect responsibilities formalised in
   dreaming spec + Captain doctrine**. After R0a-c ship and the
   workflow is dogfooded once end-to-end.
5. **R0e — Convergence formalisation in Captain doctrine**. Mostly a
   packaging of what the Captain already does today.

**v2 Captain lifecycle model:**
- **One-shot engagement** (e.g. qbot-core rescue): Admiral spawns a
  dedicated Captain instance at engagement start; Captain owns the
  full workflow lifecycle (weeks to months); instance retires at
  engagement exit. No QoS reservation needed — operator attention is
  the gating budget.
- **Continuous mode** (post-engagement, customer's CI): Captain
  instance persists on the customer's target_repo; runs Surveyor on
  routine.tick (e.g. weekly); B11 reserves maintenance-lane bandwidth
  so feature briefs don't starve the loop. New friction zones surface
  as triggers; Captain dispatches Diagnostician → Architect →
  Transformer → Convergence as drift accumulates.

R0a is the *de-risking slice*. If R0a verbs produce useful Surveyor
reports against agentry itself within a week, the rest follows. If
R0a produces noise, the workflow is wrong and we stop before sinking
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

**v2 amendment:** Admiral spawns a dedicated `Captain.qbot-core-rescue`
instance at week 1. Instance is a daemon-hosted role-instance; runs
in agentry's role-runtime; reads/writes qbot-core's tree (per
per-target_repo doctrine, qbot-core's `specs/concepts/` is the
authoring target).

1. **Week 1 — R0a verbs ship**, run Surveyor against qbot-core. Output:
   spec coverage map + friction ranking + mixed-context list. Admiral
   spawns Captain.qbot-core-rescue.
2. **Week 2 — manual diagnosis** of the top-3 friction zones using
   Surveyor outputs as inputs. Captain authors dossiers by hand
   (validates Diagnostician scope before automating).
3. **Week 3 — manual council** on the top-1 bounded context, capturing
   the Architect's workflow. (Captain convenes via `/pre-council`.)
4. **Week 4 — Transformer skill ships**, mechanical RFC→artifacts pass
   on the council output. `graph-specs check` validates the result
   (against qbot-core's tree, not agentry's).
5. **Week 5+ — Convergence briefs** dispatch into the coder fleet
   against qbot-core's actual code. Captain authors EPIC-shaped
   ordering for cross-BC MOVE/RENAME sequences.

If steps 1-4 complete within their week budgets, the toolchain is real
and the Diagnostician + Architect officer formalisation (R0d) begins.
If any step blows budget by 2x, we stop and root-cause.

## Buyer story / pitch

**Pitch language (Captain draft, pending council):**

> **"You have 200,000 lines of code your team's been afraid to touch
> for two years. We give you back a codebase with a CI gate that
> blocks the next person from making it worse."**

**v2 addition — continuous-mode pitch:**

> *"The rescue isn't a one-time engagement. Once we hand the codebase
> back, the same Captain stays on, running on your CI infrastructure,
> catching the next drift before your team has to live with it."*

**Differentiators:**

| Competitor | What they ship | What we ship |
|---|---|---|
| Understand-Anything | LLM-narrated knowledge graph + dashboard | Enforcement substrate (Cypher rules + spec H1/H2 contracts) that fails CI on drift |
| Cursor / Copilot rewrites | LLM rewrites a file at a time | Bounded-context-scoped re-architecture, council-ratified, audit-trailed |
| Consultancy engagement | Slide deck + recommendations | Working `.cfdb/` + `specs/concepts/` substrate the customer's CI runs |
| AI code-review tools | Per-PR commentary | Drift triggers (`cfdb check T1/T3`) that catch architectural regressions before review |

**Recurring revenue hook (v2 amendment):** the customer's CI now runs
`cfdb check` + `graph-specs check` on every PR. **Continuous-mode
Captain** runs on the customer's infrastructure (daemon-hosted,
B11-reserved bandwidth) — same Captain instance, transitioning from
one-shot engagement to steady-state operator. Re-audit engagements
become "expand the doctrine corpus" rather than "restart from
scratch."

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
   + `.cfdb/concepts/<X>.toml` + `.cfdb/queries/<X>.cypher` **in the
   customer's tree**. Run `cfdb check`: green.
5. Show the convergence briefs that would land. Customer's CI runs
   `graph-specs check` on the proposed change. Drift caught,
   refactored, gate passes.
6. **v2 addition** — show the continuous-mode Captain instance still
   running on the customer's tree, watching for next-week's drift.
   *"You don't pay us for a second engagement; you pay us for the
   Captain to keep watching."*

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
| **Continuous-mode Captain over-dispatches on weak friction signals** (v2 NEW) | medium | B11 reservation cap on rescue lane; B6 calibration loop adjusts threshold; OpsDispatcher three-strikes rule applies (per `dreaming.md ## OpsDispatcher`) |
| **Cross-engagement doctrine contamination** (v2 NEW) | low | Per-target_repo doctrine ownership rule (preview v3) is enforced at the spec authoring layer — Captain instances are scoped to one target_repo; cross-tree edits require explicit Admiral spawn |

## Open questions for the architects council (v2 — partially resolved)

The product council ratified the next roadmap by buyer/segment value.
This track adds an additional buyer story but no new substrate
demands. The architects council should rule on:

| # | Question | v1 status | v2 resolution / remaining ask |
|---|---|---|---|
| 1 | R0 cluster placement (parallel cluster vs appendix vs separate doc) | open | **v2 resolves: R0 is a cluster in preview v3.** Companion-doc form preserved for detail; cluster reference lives in preview. |
| 2 | R0a placement in current roadmap (early ship?) | open | **v2 keeps: R0a ships in current roadmap** (P0-P4) as pure cfdb extensions. Architects council confirms or amends. |
| 3 | First-customer sequencing (after qbot-core, agentry-self or external?) | open | **v2 proposes: agentry-self continuous mode is the second testbed** — proves the continuous-mode Captain works on a familiar codebase before customer exposure. External customer is the third testbed. Council confirms or amends. |
| 4 | N6 surface allocation (third surface vs extension of officer-reasoning-trace) | open | **v2 proposes: extension of officer-reasoning-trace + cross-brief aggregation surfaces** with target_repo attribution (per preview v3 N6 amendment). No new N6 surface. Council confirms. |
| 5 | N7 policy hook scope for rescue (DELETE/RENAME gating) | open | **v2 resolves: per-target_repo policy scoping** (preview v3 N7 amendment) covers this — customer's policy config gates destructive verbs in their tree. |
| 6 | Rescue-specific doctrine surface (own spec file vs section under officer.md) | open | **v2 proposes: NO separate `specs/concepts/rescue.md`**. R0 doctrine = Surveyor role spec in `officer.md ## Surveyor` + the engagement lifecycle in `captain-doctrine.md`. Rescue is not a new context. Council confirms. |
| 7 (v2 NEW) | Continuous-mode lane sizing default (% of fleet bandwidth reserved per engagement) | NEW | Council to propose a default — likely 10-20% per engagement, calibrated by B6 stream after R0 lands. |
| 8 (v2 NEW) | Engagement-Captain retirement criterion (when does the dedicated instance retire and hand off to continuous-mode?) | NEW | Captain proposal: retire one-shot Captain when (a) Convergence brief stream drains, (b) `cfdb diff` reports zero violations for N consecutive ticks, (c) customer ratifies the doctrine corpus. |

## Activation

R0a (Surveyor verbs) can begin **today** — it requires no roadmap
activation, only the operator's go-ahead on the cfdb verb shape. The
rest of the track activates with the next roadmap (preview v3), per
its tier-split activation criterion. **Continuous mode** activates
when B11 spec lands.

## Sources

- Companion roadmap (R0 cluster reference):
  `docs/roadmap/next-next-admiral-captain-hierarchy.md` (v3)
- v1 of this doc: same path, v1 framing replaced by v2 above
- `docs/roadmap/current-the-agentry-way.md` — current roadmap (P0-P4 binding)
- `docs/captain-doctrine.md` — Captain mode rules
- `specs/concepts/dreaming.md` — the engine R0 runs on
  (Trigger taxonomy, MetaCaptain, DiagnosticCrew, OpsDispatcher,
  DreamBrief, LessonCouncil)
- `~/workspaces/cfdb/README.md` — cfdb capability surface
  (Rust + PHP + TS extractors, enrichment passes, Cypher queries)
- `https://github.com/Lum1104/Understand-Anything` — OSS repo
  evaluated and dismissed (see § Why not just adopt UA)
- Operator confirmation 2026-05-25: qbot-core is the named first
  testbed; per-target_repo doctrine ownership ("no cross-project
  contamination of specs"); Captain as fleet role-type with multiple
  instances ("we have a fleet, meaning we can have more captains");
  workstation Claude as Admiral
- Conversation 2026-05-25 (v2 reframe) — the rescue workflow is
  dreaming-in-rescue-mode, not a parallel workflow; QoS as scheduler
  primitive (network DiffServ shape) reserves continuous-mode
  bandwidth; rescue track collapses against the dreaming-crew + N0
  + N1 (Admiral) substrate
