# 2026-05-24 — Next Roadmap (Product-Perspective Draft) — Self-Extending Fleet

> **Status: PRODUCT-PERSPECTIVE DRAFT — NOT RATIFIED.**
>
> This is the **next** agentry roadmap, succeeding
> `docs/roadmap/current-the-agentry-way.md`. It is a *product-perspective* draft authored
> 2026-05-24 by the Captain session from multi-session design
> conversation + competitive memory benchmark, then stress-tested by a
> 5-member product council (cto-internal, cpmo, industrial-cto,
> geek-specialist, startup-cto) deliberating in adversarial rounds.
>
> **Still required before ratification:** an **architects council** at
> current-roadmap exit, to validate the technical sequencing, bridge
> taxonomy, and cluster decomposition against the engineering substrate
> as it actually stands when P0-P4 of the current roadmap drain. The
> product council ranked clusters by buyer / operator / segment value;
> the architects council must ratify (or amend) the implementation
> order, dependency graph, and structural feasibility.
>
> **Activates ONLY when:**
> 1. P0-P4 of `docs/roadmap/current-the-agentry-way.md` drain per its retirement
>    criterion
> 2. Architects council validates this draft (or amends it)
> 3. Tier-1 bridge SPECS land (see Activation criterion section)
> 4. Operator edits `CLAUDE.md ## Active roadmap` to point here

## Position

At the exit of the current roadmap (`docs/roadmap/current-the-agentry-way.md`), agentry's
defensibility is: **doctrine enforcement (graph-specs equivalence) +
cfdb x-ray + brief-driven Captain+fleet + a self-improvement loop that
amends code via lessons.**

The next phase shifts the differentiator: from *"fleet runs doctrine"*
to **"fleet remembers what broke your build last week and stops your
fleet from writing it again this week."** (Council-ratified pitch
language.)

Human directs (sets goals, ratifies amendments via tiered-trust,
handles must-decide-human escalations); the dreaming crew amends
doctrine, the archivist manages memory tiers, and the human's
intervention surface stays small but load-bearing.

The council surfaced a structural correction: **"audit ≠ approval
gate."** Every state transition writes a signed, immutable record (B8
ledger primitive) BEFORE taking effect in the dispatch path. Approval
gates layer on top as policy, never sit in the path. One design serves
opposite-spectrum buyers (5-person shop and 50k-employee org) with the
same code; policy layers differ.

## Product council deliberation outcomes (2026-05-24)

Adversarial **product council** convened to stress-test the v1
preview before commitment. Five lenses with explicit conflicts of
interest: CTO of agentry (engineering reality), CPMO (product /
market), CTO of 50k-employee industrial conglomerate (enterprise
procurement), OSS contributor / hacker (primitives + hackability),
startup CTO (cost + time-to-value).

*(This council ranked by buyer / operator / segment value. An
architects council at current-roadmap exit will separately validate
the technical sequencing — see Activation criterion.)*

Five members deliberated through 2-3 rounds of peer DMs. Outputs that
landed unanimously:

- **#968 god-fn splits** = slot 0 / structural ceiling (unchanged)
- **N6 = stream-only, NO DASHBOARD** — surfaces reduced from 5 to 2
  (officer reasoning trace primary, cross-brief aggregation secondary);
  3 surfaces deferred
- **N0 reframed**: "accountability protocol" (industrial-cto's win),
  NOT "officer roster expansion"
- **N1 ratification** = structural tiered-trust + kill switch in
  deployment manifest, NOT per-promotion
- **B5 brief-replay** = highest-leverage single item across all lenses
- **B8 amendment ledger** = WRITE-path primitive in 3-layer
  architecture (see below), NOT a stream extension of N6
- **Preview v1 bridge framing was dishonest about scope** — replaced
  with explicit Tier-1 (spec) / Tier-2 (impl) taxonomy

Outputs that landed with 4/5:

- **N3 conditional KEEP** via B9 intake-fence + B6-calibration gate
  (cto-internal dissented on CUT; preserved)
- **B6 promoted** to bridge slot 2 (instrument current daemon now;
  stream contract outlives refactors)
- **B8, B9, B10** added as new bridge primitives

Outputs that landed with 3/5:

- **N1 DEFER** (re-evaluation trigger: officer roster ≥5 AND human
  authoring becomes bottleneck)

Three preserved dissents documented below (operator decision required
on each).

## Three coherent strands (council meta-framing)

The council did not produce one ranked list — it produced three lenses
on the same material that compose into a single design. Operator should
synthesize across the three, not pick one verdict.

```
Strand 1 — Sequencing (cto-internal)
  N0/N2 flip rationale, B8/B9 bridge additions, scope discipline,
  tier-split activation criterion (specs gate activation,
  impls gate per-cluster shipping)

Strand 2 — Architecture (cpmo)
  N6 read-only stream layer / N7 write control-plane layer /
  B8 write-path primitive underneath both;
  "audit ≠ approval gate" load-bearing distinction;
  pitch language as the product narrative

Strand 3 — Single-product-two-segments (startup-cto + industrial-cto)
  B8 ledger as the one design that serves opposite-end buyers with
  the same code; policy layers (kill-criteria-only for OSS,
  enterprise hooks for regulated) layer on top, never in the path
```

## SOTA we borrow from (avoid invention)

agentry does not compete on memory architecture or observability
mechanism. It borrows verbatim and translates to its bounded-context
discipline:

| Concept | Source | What we take |
|---|---|---|
| Tier model (core / recall / archival) | MemGPT / Letta | Three-tier hierarchy, "context as virtual memory" |
| Sleep-time consolidation | Letta sleep-time agents | Background subagents during fleet idle (the dreaming crew already converged) |
| File-based persistent context | Anthropic memory tool (April 2026) | CLAUDE.md hierarchy (already aligned) |
| Memory verbs as agent tools | AgeMem (2026) | store / retrieve / update / summarize / discard as first-class brief verbs |
| Thread vs identity scoping | LangGraph | per-brief state vs per-target-repo identity |
| Verbal reflection → episodic buffer | Reflexion | lesson generation pattern (already converged) |

Anti-pattern (LangMem coupling): memory layer must not be hard-coupled
to orchestration substrate. Tier ownership stays decoupled from
Redis/Meilisearch.

## Three-layer architecture (council-ratified)

```
Layer 1 — B8 amendment ledger primitive (WRITE path)
  Every state transition (officer promotion, doctrine amendment,
  memory tier transition) emits a signed, ordered, immutable record
  BEFORE the change takes effect in the dispatch path.

Layer 2 — N6 observability (READ path)
  Derives audit ledger + SIEM forwarder surfaces by tapping the
  B8 stream. Stream + query CLI; no UI in this roadmap.

Layer 3 — N7 enterprise control plane (POLICY hooks)
  Opt-in gates layered ON B8 writes:
   - Enterprise: amendment policy hooks
     (e.g. amendments to scope X require role Y sign-off)
   - OSS default: kill criteria only
  Same codebase, different policy configuration.
```

Load-bearing distinction: **"audit ≠ approval gate."** Approval gates
are policy on top of writes, never in the write path. This is what
makes the same engineering serve opposite-spectrum buyers.

## Blockers and bridge taxonomy

Preview v1 had a flat "bridge B1-B7" list. Council ruled this dishonest
about scope (cto-internal verified B1 is create-from-zero, B5/B7 are
multi-week structural builds). Replaced with two-tier split.

```
STRUCTURAL CEILING — gates EVERYTHING in this roadmap
  └─ #968 split 4 god fns (daemon.rs::run, ::handle_brief, spawner.rs, ...)
     Hot spots #1+#2 in 2025-05-23 roadmap. Council added:
     agentry-role-runtime/ (10,476 LOC) — convergence point preview omitted.

TIER-1 BRIDGES — SPEC, days each, gate roadmap activation
  B1  spec(officers): officer protocol — corps shape, accountability contract
  B3  spec(dreaming): doctrine-amendment-proposer crew member
  B4  spec(memory): tiered memory protocol + archivist verbs
  B8  spec(ledger): amendment ledger primitive — signed, ordered,
        immutable, written before dispatch-path application
  B9  spec(fence): portfolio-dispatch intake fence (gates N3)

TIER-2 BRIDGES — IMPL, weeks each, gate per-cluster shipping
  B5      feat(observability): brief-replay tool — deterministic
            re-execution from trace + state log. Builds AFTER #968
            stabilizes trace boundaries.
  B6      feat(observability): per-role/per-officer success metrics
            stream (instrument current daemon NOW; stream contract
            outlives refactors — cto-internal + geek convergence)
  B7      feat(test-harness): substrate-agnostic Spawner contract suite
  B8-impl ledger implementation
  B9-impl fence implementation
  B10     feat(operator): kill-switch + freeze + replay-to-alternative-state

DEFERRED with N1
  B2  promote-officer verb (no consumer until N1 un-defers)
```

## Priority (council-ratified, preserved dissents visible)

| Rank | Cluster / Item | Rationale |
|---|---|---|
| **0** | **#968 god-fn splits** | Structural ceiling. Non-negotiable precondition. |
| **1** | **[N2 OR N0 — preserved dissent #1]** | See Preserved Dissents below |
| **2** | **[N0 OR N2 — reverse of 1]** | See Preserved Dissents below |
| **3** | **B5 brief-replay + B8 audit ledger** | Joint pull-forward to current roadmap P3. Resolves operator's #1 unmet pain (B5) + enterprise demo primitive (B8) simultaneously. |
| **4** | **N6 observability** | Stream-only, 2 surfaces (officer reasoning trace primary, cross-brief aggregation secondary). Sequenced behind substrates it observes. |
| **5** | **N7 enterprise control plane** | Multi-tenant isolation + B10 kill-switch UX. RBAC removed (post-PMF scope). |
| **6** | **N5 memory tier** | Archivist as tier manager; hidden-verbs default with opt-in CLI escape. |
| **7** | **N3 portfolio dispatch** | Tactical-layer only, B9 intake-fence-gated, B6-calibration-gated. |
| **8** | **[N4 OR ELIMINATE — preserved dissent #2]** | See Preserved Dissents |
| DEFER | **N1 Commandant authors officers** | Re-evaluate at officer roster ≥5 + human authoring bottleneck. |
| DEFER | **N8 build-provenance / deploy-state telemetry** | Orthogonal to self-evolution loop; post-PMF track. |
| OUT | **Multi-human RBAC, secrets mgmt (Vault/AWS SM), on-prem artifact (k8s/Helm), support SLA, compliance cert path** | Enterprise productization, post-PMF tracks. |

## Preserved dissents

The council did not resolve these. They require operator decision.

### Dissent #1 — N2 vs N0 rank-1

| Lens | Position | Argument |
|---|---|---|
| cpmo, startup-cto, geek-specialist | **N2-first** (demo-grounds) | The doctrine-amendment loop IS the elevator pitch. Everything else is plumbing or vanity. |
| industrial-cto, cto-internal | **N0-first** (technical-grounds) | The amendment-proposer must itself be a contracted officer or the citation chain has no signer. |

**Asymmetry:** N2-first arguments rest on buyer-demo framing. N0-first
argument is a technical claim about signature chain integrity. The
technical claim was not refuted by the N2-first camp during the
council. **Operator decides which weight matters.**

### Dissent #2 — N4 final shape

| Lens | Position | Argument |
|---|---|---|
| cpmo, startup-cto (geek leans this) | **ELIMINATE-as-cluster, promote one doctrine line** | Replace N4 entirely with `specs/concepts/` doctrine: "council deliberations must emit traces consumable by B5 replay." Ad-hoc TeamCreate stays. |
| industrial-cto, cto-internal (geek leans this) | **KEEP scope-narrowed** | Mandatory only for state-mutating verdicts (doctrine amendments, officer promotions, contested verdicts). 80% case stays ad-hoc TeamCreate. |

**Asymmetry:** Both formulations close the same audit gap. Difference:
cluster-shape vs doctrine-line shape. Geek's tiebreaker note: "audit
ledger is the load-bearing piece; a one-line rule rots faster than a
topology spec — but cpmo's framing is coherent."

### Dissent #3 — B5 timing (RESOLVED via tier-split)

| Lens | Position | Resolution |
|---|---|---|
| cpmo, startup-cto, industrial-cto | Pull B5 forward to current roadmap P3 | Resolved: B5 spec is Tier-1 (gates activation); B5 impl is Tier-2 (gates per-cluster shipping, after #968 stabilizes). |
| cto-internal, geek-specialist | Tier-2 bridge after #968 (throwaway-anchor concern) | Same resolution. |

No remaining conflict once specs and impls are separated.

## Cluster DAG

```
#968 (structural ceiling)
   │
   ├──> N0 ─┬──> N4 (if KEPT — scope-narrowed) ─> N3 (officer variant)
   │        └──> (gates N2 per industrial+cto-internal dissent argument)
   │
   ├──> N2 (via B3)
   │
   ├──> N6 (via B5 + B6)
   │     └──> backs: officer regression suite (N2), variant
   │              comparison harness (N3), audit ledger reads (B8)
   │
   ├──> N5 (via B4 + #474 M5)
   │
   └──> N7 (via B8 + B10)
         └──> gates enterprise deployment of any state-mutating cluster

DEFER: N1 (gated on officer scarcity surfacing)
DEFER: N8 (orthogonal, post-PMF)
```

## Test harness coverage matrix

| Cluster | Test harness requirement | Foundation |
|---|---|---|
| N0 | Officer-contract conformance suite — every officer respects `officer.md` read/write contract + verdict shape | new |
| N2 | Officer regression suite (replay past briefs against evolved prompts, compare verdicts) | B5 |
| N3 | Variant-comparison harness (deterministic A/B over recorded briefs); B6 calibration evidence | B5 + B6 |
| N4 (if KEPT) | Council deliberation replay + Spawner contract suite | B5 + B7 |
| N5 | Memory regression tests (consolidation idempotence) + drift-injection chaos tests | B5 + B4 |
| N6 | Cross-brief aggregation property tests; metric-stream contract | B6 |
| N7 | Multi-tenant isolation property tests (brief A cannot read/write brief B); kill switch + replay-to-alt-state operator tests | B7 + B10 |

## Fleet Intelligence Substrate (cross-cluster valuation spine)

> Folded in 2026-05-30 from `docs/roadmap/intelligence-substrate-design.md`
> (DRAFT, 10-lens council). The council ruled the substrate is **not a new
> cluster** — it is a deterministic valuation spine that threads four
> clusters already in this roadmap. It is recorded here so the spine is
> visible across B6 → N2 → N5 → N6; the per-cluster tie-ins below carry the
> detail.

**What it is.** A deterministic, cross-producer valuation layer. One
`BriefOutcome` record per terminal brief (every field stream-derivable, no
model), rolled up into deterministic axes (exposure, rate, recurrence,
novelty, trend), materialized as structured `Lesson`s, ranked, and
projected as *priors into the next decision* — not fences. The valuation
lives **outside every producer**: a producer grading the worth of its own
output is self-certification, the same rule as the coder not judging its
own code.

**How it maps onto this roadmap (spine, not cluster):**

- **B6 — metric stream** *is* the substrate's atomic data set. The
  `BriefOutcome` record + deterministic axes are the spec for B6's stream
  contract. Instrument now; the contract outlives refactors.
- **N2 — doctrine-amendment loop** consumes the substrate's structured
  `Lesson` (metrics + signature, not prose) and its recurrence/novelty
  thresholds as the "≥N occurrences" evidence trail.
- **N5 — memory tier** hosts the cross-brief corpus and the deterministic
  novelty near-neighbour index (in the next-next roadmap's authority model
  this is an **L1 derived index over `verdicts`** — re-derivable,
  source-backed, no Claude curation).
- **N6 — cross-brief aggregation** is the substrate's projection / read
  surface.

**Three council constraints that bind the build:**

1. **Novelty, not recurrence-ranking, carries the signal.** At fleet
   failure-volume the signature space is near-empty (Poisson); ranking
   recurrences is statistical theatre. Build a deterministic novelty
   near-neighbour flag over the corpus agentry already has.
2. **Statistics is interval-not-point.** Wilson / beta-binomial on rates,
   least-squares slope + R² for trend (the one function borrowed from
   phosphene — `ttf.rs::linear_regression`), shrinkage-estimated
   reliability — not naive kσ or two-point differences.
3. **Consumption-seam-first (re-sequencing input).** The bottleneck is the
   seam where rank reaches `captain_ground`, not the producer. A richer
   producer feeding an unranked consumer is an epistemic *regression*
   (false-closure). Wire rank into the consumption seam as a **stage-0
   prerequisite**, ahead of N6's "secondary / late-tail" rank — see the N6
   tie-in.

**phosphene.** Rejected as a shell — its composition root is operational
(liveness / reflex) and cannot be reshaped into a valuation layer. agentry
borrows exactly one trend-fit function and, separately, the idea of a
topology-keyed spawn circuit breaker (the one containment gap). phosphene
stays the operational tower; the substrate is the intelligence plane.

**Scope gate (unchanged from the design doc).** Outside the current
roadmap's P0-P4; gated behind restoring fleet operational health
(~10-40% → >70% post-#1270). Activates within this roadmap once that
precondition holds.

## Clusters

### N0 — Accountability protocol (REFRAMED from v1)

**Goal:** the officer roster is open + every officer is a nameable,
contracted, accountable component. `specs/concepts/officer.md` defines
durable role identity, substrate read/write contract, verdict shape,
council-summons verb.

**Reframe rationale (industrial-cto's win):** v1 called this "officer
corps generalized" which sold it as engineering hygiene. The actual
function is the chain-of-custody substrate that makes vendor liability
assignable. *A protocol you can name in an incident review is the
protocol you can put in a vendor SLA.* Without N0, post-incident review
answers "the LLM did it" — terminal in procurement at any 50k-employee
shop.

- **Depends on:** B1
- **Unblocks:** N2 (amendment proposer is an officer per dissent #1
  argument), N4 (council escalation requires officer protocol), N7
  (RBAC enforcement points need contracted components)
- Tactical vs strategic distinction: tactical officers answer closed
  questions on closed inputs (planner: "what verbs?", reviewer:
  "accept/reject?"). Strategic officers answer open-ended questions
  (strategist: "what should we pursue?"). Both share the protocol;
  verdict shapes differ.
- **Kill criteria:** if `officer.md` requires >3 PR rounds to
  stabilise, pause N0 and run council escalation on the protocol
  itself.

### N2 — Doctrine-amendment loop matured

**Goal:** lessons mature into doctrine. The dreaming crew emits not
just code-amendment briefs (fence-proposer → cypher rule) but also
doctrine-amendment briefs (doctrine-amendment-proposer →
`specs/concepts/` or `CLAUDE.md` edit). Human ratifies via
tiered-trust mechanism; graph-specs equivalence preserved across edits.

- **Depends on:** B3 + B5 + B6 + B8 + B9 (+ N0 per dissent #1
  argument; cpmo+startup+geek dispute the N0 dependency)
- **Evidence-trail requirement:** a doctrine amendment proposal must
  cite the lessons that motivated it (≥N occurrences of same
  `LessonKind`), the bounded context it belongs to, the spec-grep
  that confirms no existing pillar covers the gap, AND (per N0
  reframe) the contracted officer that authored the proposal.
- **Critical test surface:** officer regression suite (B5) — when
  doctrine changes evolve officer prompts, does verdict quality hold
  across past briefs?
- **Kill criteria:** if officer regression rate >5% per amendment
  cycle, pause doctrine amendment.

**Substrate tie-in.** The structured `Lesson` this loop consumes — metrics
and signature, not a prose `proposed_fence` — and the "≥N occurrences"
recurrence/novelty thresholds are specified by the Fleet Intelligence
Substrate (see ## Fleet Intelligence Substrate). N2 is the consumer; the
substrate produces the evidence trail.

### N3 — Portfolio dispatch (intake-fenced, tactical only)

**Goal:** under irreducible uncertainty, dispatch N variants of the
same brief in parallel and select by measurable signal. **Tactical
layer only in this roadmap.**

- **Depends on:** B6 calibration evidence + B9 intake fence
- **Hard intake invariant (B9):** brief intake REJECTS N-variant
  dispatch unless three required fields present:
  1. `RetirementCriterion` — named B6 stream + threshold value + window
  2. Per-brief token budget declaration
  3. Selection metric reference
- **Layering:** tactical layer ONLY (10 planner prompts on the same
  brief, CI gates the loser). Officer-portfolio + doctrine-portfolio
  variants DEFER to successor roadmap.
- **Pitch:** "agentry can do what humans can't — try 10
  implementations of the same brief in parallel for $5, keep the one
  that passes CI, kill the other 9 in 4 minutes."

### N4 — Council mechanism (PRESERVED DISSENT — see Dissent #2)

**Option A (cpmo + startup):** ELIMINATE as cluster; promote one
doctrine line in `specs/concepts/`: *"council deliberations must emit
traces consumable by B5 replay."* Ad-hoc TeamCreate stays.

**Option B (industrial + cto-internal):** KEEP at rank 8,
scope-narrowed to MANDATORY only for state-mutating verdicts
(doctrine amendments, officer promotions, contested verdicts). 80%
case stays ad-hoc TeamCreate.

Operator decides.

### N5 — Memory tier maturation

**Goal:** archivist as sleep-time tier manager. Per-target-repo core
curation, recall consolidation, archival pruning, promotion-to-doctrine
flow.

- **Depends on:** B4 + #474 M5 + B5
- **Surface discipline (startup-cto + geek convergence):** archivist
  runs on fleet-idle ticks with sane defaults INVISIBLE to operator;
  raw verbs (consolidate/promote/demote/prune/curate) exposed as
  opt-in CLI escape hatches, NOT primary surface.
- **Tier model (per B4):**
  - **Core (hot):** active doctrine slice loaded into every brief
    for a target_repo. Archivist curates.
  - **Recall (warm):** Meilisearch lessons + briefs + verdicts.
  - **Archival (cold):** demoted lessons, post-mortem archives, full
    trace dumps.
- **Critical test surface:** consolidation idempotence +
  drift-injection chaos tests.
- **Kill criteria:** if archivist consolidation false-merge rate
  >0.5%, freeze auto-consolidation and require human ratification
  per merge.

**Substrate tie-in.** The cross-brief `BriefOutcome` corpus and the
deterministic novelty near-neighbour index live in this tier (in the
next-next roadmap's authority model, an **L1 derived index over
`verdicts`** — re-derivable, no Claude curation). See ## Fleet
Intelligence Substrate.

### N6 — Observability (stream-only, 2 surfaces)

**Goal:** cross-cutting observability competitors structurally cannot
build. **DESCOPED from 5 surfaces to 2 by council convergence.**
Stream + query CLI; **NO dashboard work in this roadmap.**

**Surfaces shipped:**

1. **Officer reasoning trace** (primary) — parasitic on N0 alone,
   earliest landing, doubles as audit surface for the B8 ledger.
2. **Cross-brief aggregation** (secondary) — late-tail, requires
   N2+N5 to have produced evolved doctrine to aggregate over.

**Surfaces deferred to successor roadmap:**
- Drift accumulation dashboard
- Memory tier inspector
- Council deliberation trace

**Critical architectural point (cpmo + industrial):** N6 is the
READ-path layer that taps the B8 ledger stream. Audit-ledger surface
and SIEM forwarder surface are extensions DERIVED from B8 by tapping
the stream — same engineering, correctly attributed.

**Implementation note (geek + cto-internal):** the existing
`orchestrator-dashboard/src/routes/views.rs` (1403 LOC) is the
EXTENSION target — N6 ships as stream + CLI + extensions to existing
surface, NOT net-new dashboard infrastructure.

**Substrate tie-in — consumption-seam-first (re-sequencing input).** This
cluster ships cross-brief aggregation as a *secondary, late-tail* surface.
The Fleet Intelligence Substrate council inverts that for one specific
seam: wiring **rank into the `captain_ground` consumption seam** is a
stage-0 prerequisite, not a stage-9 read surface — a richer producer
feeding an unranked consumer is an epistemic regression (false-closure).
Pull that one seam forward; the rest of N6 aggregation stays secondary.
See ## Fleet Intelligence Substrate.

### N7 — Enterprise control plane (NEW cluster)

**Goal:** opt-in policy hooks layered on B8 writes. Closes
"self-modifying without governance" objection without throttling
autonomy.

**Scope (council-ratified):**
- Multi-tenant isolation (proof brief A cannot read/write brief B's
  state; asserted by B7 spawner contract extension)
- Kill switch UX (built on B10 primitives: freeze +
  replay-to-alternative-state)

**REMOVED from scope (cto-internal scope-discipline argument,
industrial conceded):**
- Multi-human RBAC, OIDC/SAML integration, group→role mapping —
  deferred to post-PMF enterprise track

**Three-layer architecture role (recap):** N7 is Layer 3 (POLICY
hooks) on top of B8 (Layer 1 write-path) and N6 (Layer 2 read-path).
Same codebase, different policy configuration.

- **Depends on:** B8 + B10 + B7
- **Test harness:** multi-tenant isolation property tests; operator
  command tests for kill switch + replay-to-alt-state.

### N1 — Commandant authors officers (DEFER)

**Status:** DEFER from this roadmap per 3/5 council consensus (cpmo,
startup, geek).

**Re-evaluation trigger:** officer roster ≥5 active officers AND
human authoring becomes the bottleneck. Until both conditions: no
standalone buyer story, no officer scarcity to solve, hype-coded
against startup-cto's "don't pitch agentry that learns" warning.

**B2 (promote-officer verb) defers with N1** — no consumer.

**Counter-position preserved:** cto-internal + industrial kept N1 at
low rank (4-7) on "once N0 exists, this is the natural composition."
Defer is the council majority but not unanimous.

### N8 — Build-provenance / deploy-state telemetry (NEW — DEFERRED)

**Gap surfaced by cto-internal after operator-pain data:**
`feedback_runner_binary_install_required.md` documents that cargo
build leaves OLD code in containers; operator has zero signal whether
today's deploy is the code running in tonight's brief.

**Orthogonal to N0-N7 self-evolution loop.** Different concern,
different substrate. DEFER to next-next roadmap or productization
track.

## Minimum-viable reduction (geek-specialist alternative slice)

Alternative if operator wants a defensible slice without committing to
the full roadmap shape:

> **Ship only: B6 + B5 + tactical-N3 (with B9 fence) + N6-as-stream-CLI.**
>
> That's the minimum-viable self-extending-fleet observability layer
> that ships value to both hacker and enterprise lenses without taking
> on N0/N1/N2/N4/N5 commitments that need the substrate to mature
> first.

Minority position (1/5) but preserved — the radical-parsimony
alternative if the operator wants ship-first / commit-later sequencing.

## Pitch language (council-ratified, adopt verbatim)

> **"agentry remembers what broke your build last week and stops
> your fleet from writing it again this week."**

Meta-positioning:
> *"Don't pitch 'agentry that learns' — pitch 'agentry that doesn't
> forget.'"*

**B8 vs N7 disambiguation:**
- B8 answers the auditor question ("show me what your fleet did")
- N7 answers the CISO question ("show me how I stop / scope / restrict
  it")
- Both required for enterprise deployment of any state-mutating
  cluster.

**4-minute demo arc:**

1. Run brief, CI fails (familiar pain — every dev has lived this)
2. Lesson generated, doctrine amendment proposed, ratified via
   tiered-trust
3. Run adjacent brief that would have triggered the same failure.
   Fleet refuses BEFORE the build runs.
4. Pull up B5 replay: here's the original failure, here's the rule
   that landed, here's the proof it would re-fail without the rule.

N2 is the loop. B5 is the receipt. N6 cross-brief aggregation is the
secondary surface ("you've prevented 14 recurrences of 6 distinct
failure classes this week").

## Activation criterion (tier-split — resolves activation-hostage problem)

V1 had a single criterion: "B1-B7 land before next roadmap activates."
Council ruled this dishonest about scope and hostage-taking for months
while competitors keep shipping.

**V2 tier-split activation criterion:**

1. P0-P4 of `docs/roadmap/current-the-agentry-way.md` drain per its retirement criterion
2. **Architects council convenes** at current-roadmap exit and
   validates (or amends) this product-perspective draft against the
   engineering substrate as it actually stands. Product council ranked
   by buyer / operator / segment value; architects council ratifies
   implementation order, dependency graph, and structural feasibility
3. **Tier-1 bridge SPECS land** (days each): B1, B3, B4, B8 spec, B9
   spec
4. #968 god-fn splits land (or visible meaningful progress)
5. Operator edits `CLAUDE.md ## Active roadmap` to point here

**Per-cluster shipping criterion** (separate from activation):

- N0 ships when B1 spec + B7 contract suite impl land
- N2 ships when B3 impl + B5 impl land
- N3 ships when B6 impl + B6 calibration evidence + B9 impl land
- N5 ships when B4 impl + #474 M5 + B5 impl land
- N6 ships when B5 impl + B6 impl land (officer reasoning trace
  ships first, cross-brief aggregation secondary)
- N7 ships when B8 impl + B10 impl + B7 impl land

This unblocks the new roadmap to activate in weeks (spec velocity)
instead of months (impl velocity), while preserving the dependency
discipline at the cluster level.

## Retirement criterion

Active clusters (N0, N2, N3, N4-if-kept, N5, N6, N7) drained. N1 and
N8 stay deferred unless trigger conditions fire. On exit, operator
edits `CLAUDE.md ## Active roadmap` to point at the next roadmap or
marks it dormant.

## Deferred items (explicit list)

| Item | Reason | Re-evaluation trigger |
|---|---|---|
| **N1 Commandant authors officers** | No officer scarcity to solve; hype-coded | Officer roster ≥5 + human bottleneck |
| **B2 promote-officer verb** | No consumer (defers with N1) | When N1 un-defers |
| **N8 build-provenance / deploy-state telemetry** | Orthogonal to self-evolution loop | Productization track |
| **N3 officer-portfolio + doctrine-portfolio variants** | Soft-deps + research-shaped | Successor roadmap |
| **N6 surfaces 3-5** (drift dashboard, memory tier inspector, council deliberation trace) | Behind substrates that don't exist yet | Successor roadmap |
| **Multi-human RBAC + OIDC/SAML** | Enterprise scope creep beyond HITL discipline | Post-PMF enterprise track |
| **Secrets management (Vault/AWS SM/Azure KV)** | Enterprise-deployment-substrate | Post-PMF enterprise track |
| **On-prem artifact (k8s/Helm/air-gapped)** | Enterprise-deployment-substrate | Post-PMF enterprise track |
| **Support SLA + procurement surface** | Out of roadmap scope | Post-PMF productization |
| **Compliance certifications (SOC2/ISO27001)** | Architectural prerequisite ships in B8; cert itself is separate workstream | Post-PMF enterprise track |
| **N6 dashboard UI** | Stream-only this roadmap; UI is productization parity | Successor productization track |

## Sources

- Current roadmap: `docs/roadmap/current-the-agentry-way.md`
- Captain doctrine: `docs/captain-doctrine.md`
- Dreaming spec: `specs/concepts/dreaming.md`
- Open backlog as of 2026-05-24 (forge `yg/agentry`, 50 open issues
  reviewed for officer / commandant / dreaming / composer / memory /
  observability clusters)
- Multi-session design conversation 2026-05-24 (officers as panel,
  doctrine-as-amendable, Samsung-portfolio strategy, archivist as tier
  manager)
- **Product council deliberation 2026-05-24** — 5-member adversarial
  team (cto-internal, cpmo, industrial-cto, geek-specialist,
  startup-cto). 2-3 rounds of peer DMs each. Final verdicts + addenda
  + corrections synthesized into this draft. **An architects council
  is a separate future step at current-roadmap exit** — see
  Activation criterion.
- Competitive memory benchmark:
  - MemGPT/Letta tier model — https://docs.letta.com
  - Letta sleep-time agents — https://www.letta.com/blog/sleep-time-compute
  - Letta archival dedup — https://github.com/letta-ai/letta/issues/3116
  - Anthropic memory tool — https://platform.claude.com/docs/en/agents-and-tools/tool-use/memory-tool
  - Claude Managed Agents memory (public beta April 2026)
  - Reflexion — https://arxiv.org/abs/2303.11366
  - AgeMem / MemMachine — arxiv 2603.x / 2604.x
  - LangMem coupling anti-pattern — https://langchain-ai.github.io/langmem/
- Repo ground-truth (verified 2026-05-24): zero per-role success
  metrics, zero dogfood gate in CI, zero `Spawner` contract tests,
  trace per-brief but no cross-brief aggregation.
