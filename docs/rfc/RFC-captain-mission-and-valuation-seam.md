# RFC — Captain Mission + the valuation seam (BriefOutcome → SELECT)

**Status: DRAFT, NOT RATIFIED.** Consolidates two already-deliberated
designs into a spec-first-ready shape: the Fleet Intelligence Substrate
(`docs/roadmap/intelligence-substrate-design.md`, 10-lens council
2026-05-30) and the Admiral/Captain hierarchy
(`docs/roadmap/next-next-admiral-captain-hierarchy.md`, 5-lens council
2026-05-24). This RFC does not introduce new fleet architecture; it
**names and specifies the one piece neither design owns** — the Captain's
standing `Mission` and the seam by which valuation reaches the Captain's
*select-what-to-do-next* decision.

**Scope gate (inherited, unchanged).** The valuation-projection half of
this RFC is gated behind restoring fleet operational health
(~10–40% → >70%, post-#1270), per both source roadmaps. The `Mission` +
`BriefOutcome` + mission-grounded-loop half is P2-eligible (it is the
"Captain promotion" frontier) and is **not** gated. The sequencing in §7
keeps the two halves separable.

**Not dispatchable as-is.** This is a design artifact. Every concept it
proposes to land in `specs/concepts/` requires a per-slice spec-first pass
and council ratification before any brief is authored against it.

---

## 1 — Problem

The Captain today is a human session running a startup ritual by hand. P2
("Captain promotion") makes it a daemon-hosted role-instance. The wake
machinery for that already exists — `dreaming.md ## Trigger`
(`fleet.idle`, `routine.tick`, `brief.failed`, `gate.violation`) with
built emitters, and `meta_captain_dispatcher` routing triggers to a
captain session, with cross-wake handoff via `save_state` (#228).

But that machinery is **reactive and stateless**: per `dreaming.md`,
*"one event → one meta-captain session → … → session ends"* and *"the
listener itself holds no per-event state."* A trigger fires, the session
reacts to that event, and forgets. The standing objective — the roadmap,
the engagement — lives in a prose doc a human reads, not in anything the
loop reconstitutes at wake. **That is a loop, not a mission-driven loop.**

Separately, the Fleet Intelligence Substrate is designed as a
deterministic **valuation source**: its entire output is *"a better prior
delivered into the next decision … a prior, not a fence"*
(`intelligence-substrate-design.md ## Purpose`). Its own 10-lens council
flagged the load-bearing weakness — council constraint #3,
*consumption-seam-first*: *"the bottleneck is the seam where rank reaches
`captain_ground`, not the producer. A richer producer feeding an unranked
consumer is an epistemic regression."*

So there are two halves with no contract between them: a valuation source
with a known-bottleneck consumption seam, and a Captain loop with no
standing mission to consume into. **The connecting tissue — what the
Captain is *for* at wake, and how valuation reaches the choice of what to
advance — is unowned.**

### 1.1 The defensive/offensive asymmetry (why the seam is non-trivial)

The substrate ranks `sig = (verdict_reason, dominant_finding_category,
touched_cluster)` (`intelligence-substrate-design.md §1`), and `sig` is
defined only on `Failed`/`ReworkNeeded` outcomes. It therefore values the
**defensive** candidate space — *where the fleet is hurting* (rot-velocity,
crystallization, fleet-regression). It is **structurally blind to the
offensive** candidate space — un-attempted roadmap work has no
`BriefOutcome`, no `sig`, no valuation. There is no failure signature for
"the capability we have not built yet."

The Captain's candidate space is both halves. The defensive half is
intel-valued; the offensive half (forge issues / roadmap slices) is
valued by a different axis entirely — dependency-readiness, roadmap
leverage, operator priority. **The two are never joined into one ranked
candidate space.** That join is the missing seam, and the cross-ranking it
requires ("fix the rotting spawner, or advance the next P2 slice?") is
irreducible judgment — it must not collapse to "take the intel rank's #1."

---

## 2 — Spec-first discovery (ownership map)

Grounded against `specs/concepts/` (graph-specs corpus) and the two source
roadmaps. Per `CLAUDE.md ## Spec-first discipline`, each row states the
owner and the REUSE/EXTEND/CREATE decision.

| Surface | Owner | Decision |
|---|---|---|
| One brief's terminal published record | `outcome.md ## Verdict` (`agentry:verdicts`) | **REUSE** — `BriefOutcome`'s source stream |
| Cross-brief pattern (kind/status/evidence/fence) | `lessons.md ## Lesson` (prose `proposed_fence` today) | **EXTEND** — add structured `sig` + deterministic metrics (intel §2 stage 6) |
| Priors at brief authoring | `captain_ground.md` (`CfdbItem`/`SpecMatch`/`PriorLessonsRow`) | **EXTEND** — FRAME-tier consumption: inject *ranked* priors |
| Wake events | `dreaming.md ## Trigger` | **REUSE** — the loop's wake surface |
| Per-trigger dispatch | `dreaming.md ## MetaCaptain`, `meta_captain_dispatcher` | **REUSE** — a Mission-advance arm is new routing, not new machinery |
| In-flight brief state | `brief_state_stream.md ## StateProjector` / `BriefStateRecord` | **REUSE** — the in-flight ledger source |
| HITL escalation | `must_decide_human.md` | **REUSE** — governs SELECT/dispatch autonomy |
| Authoring/dispatch + memory CLI | `captain_cli.md` (`DispatchPreflight`, `MemoryAction`) | **REUSE** — FRAME/DISPATCH/PERSIST mechanics |
| Fleet tiers (Admiral/Captain/Officer) | `next-next-admiral-captain-hierarchy.md ## Fleet hierarchy (v3)` (roadmap) | **CITE** — Mission scoping + cross-engagement owner |
| Valuation pipeline (`BriefOutcome`, axes, projection) | `intelligence-substrate-design.md` (DRAFT; no `specs/concepts/` owner) | **EXTEND/FORMALIZE** |
| **Standing engagement objective + candidate space + progress** | **none** | **CREATE — `Mission`** |
| **Atomic stream-derived analytic record** | **none in `specs/concepts/`** (designed as roadmap B6) | **CREATE — `BriefOutcome`** |
| **Offensive×defensive ranked-candidate join at select-time** | **none** (B11 = dispatch lane; `captain_ground` = FRAME prior) | **CREATE — the valuation seam** |

**CREATE justification (per `CLAUDE.md ## Spec-first discipline`):**

- `Mission` — no spec owns "the standing objective the loop reconstitutes
  at wake." It cannot EXTEND `dreaming.md` (that context is reactive,
  between-brief diagnostics — Mission is the *operational* standing
  objective) nor `captain_ground.md` (that is *per-brief* grounding for one
  authoring act — Mission is the *cross-brief* objective that decides
  *whether to author at all and which*). The admiral-hierarchy implies it
  ("Captain … owns engagement lifecycle") but never names or specifies it.
- `BriefOutcome` — distinct from `Verdict`: `Verdict` is one brief's
  *published terminal kind* (`outcome.md`); `BriefOutcome` is the
  *stream-derived analytic rollup record* (findings, touched-cluster,
  latency, signature) — an **L1 derived index over `verdicts`**
  (`next-next-admiral-captain-hierarchy.md ## Fleet Intelligence Substrate
  (v3 placement)`), re-derivable, no Claude curation. EXTENDING `Verdict`
  would blur the published-result context with the analytic context.
- The valuation seam — B11 (QoS scheduler) consumes intel for *defensive
  lane reservation*; `captain_ground` consumes intel for *FRAME-time
  priors*. Neither owns *select-time candidate ranking across offensive +
  defensive*. That is a new contract, not an extension of either.

---

## 3 — `BriefOutcome` (the shared L1 record)

The atomic record under both consumers. One per terminal brief; every
field stream-derivable with no model (intel §1, INV-2). It is the **B6
stream contract** (`next-self-extending-fleet.md ## Fleet Intelligence
Substrate`: *"B6 — metric stream is the substrate's atomic data set"*).

Fields (from intel §1, normative here): `brief_id`, `topology{name,
version}`, `target_repo`, `verdict ∈ {Shipped, Failed, ReworkNeeded}`,
`rework_count`, `roles[]`, `findings[]{category, severity, origin,
locus}`, `refusal_count`, `touched{files[], qnames[]}` (resolved through
cfdb), `wall_seconds`, `latency_steps[]`, `submitted_at`, `terminal_at`,
`trace_ref`.

Invariants (intel §1): INV-1 one terminal verdict → exactly one
`BriefOutcome` (idempotent); INV-2 every field stream-derivable (LLM field
⇒ not in this set); INV-3 immutable once terminal; INV-4 no count without
its exposure denominator (rate, never raw count); INV-5 `touched →
cluster` resolves through cfdb (the one cluster definition).

`sig = (verdict_reason, dominant_finding_category, touched_cluster)`,
reproducible from one record. Recurrence and novelty are defined on `sig`.

**Provenance is wired today** (intel §1): inputs exist on
`agentry:verdicts` (`outcome.md ## Verdict`), `Verdict.refusal_count`,
`review::ReviewFinding`, `precommit_gate` `FenceKind`,
`trace_metric::TraceMetric`. What does not exist is the record, the
cross-brief index, and the derived axes. This record is the smallest
P2-eligible slice and the contract that outlives later refactors.

---

## 4 — `Mission` (the standing objective the loop reconstitutes)

The Captain-instance's durable engagement state, held outside the context
window (Redis, same substrate as `LessonStore` / `RedisHandoffStore`),
reconstituted at every wake. Per the admiral-hierarchy, a Captain instance
is *one per `target_repo` OR per engagement* and *owns engagement
lifecycle* — `Mission` is the typed form of that engagement.

Proposed shape (spec-first granularity; fields to be ratified):

- `objectives[]` — the standing goals, prioritized. Sources: roadmap
  slices, operator-injected intent, emergent-from-drift. Plural by design
  — your "mission(s)": the loop holds several and selects across them.
- `candidate_space` — the open moves that could advance an objective,
  unified across the two halves of §1.1:
  - **offensive** — forge issues / roadmap slices, valued by
    dependency-readiness + roadmap leverage + operator priority.
  - **defensive** — intel-surfaced `sig`s / structured `Lesson`s, valued
    by the substrate's axes.
- `progress` — **computed, never stored stale**: derived from forge issue
  state + cfdb + `BriefOutcome` history ("what's drained / what's next").
  Same shape as `captain_freshness.md` applied to the objective instead of
  a brief's verbs.
- `in_flight` — non-terminal briefs, open PRs, parked disagreements, read
  from `brief_state_stream.md ## StateProjector` (`BriefStateRecord`). The
  resume ledger — so a restarted Captain advances rather than orphans
  (cf. the #1517 orphan family).

**Ownership.** `Mission` *as a type* is agentry-self doctrine (it belongs
in agentry's `specs/concepts/`, applies to every Captain instance). A
*specific mission's content* is per-engagement / per-`target_repo` data
(consistent with `next-next-admiral-captain-hierarchy.md ## Per-target-repo
doctrine ownership`). Cross-engagement allocation — *which engagement gets
a Captain at all* — is the Admiral's, not the Captain's.

**Distinct from** `dreaming` (reactive, between-brief diagnostics — Mission
is the operational standing objective), `captain_ground` (per-brief
grounding for one authoring act), and `Lesson` (a cross-brief pattern —
Mission *consumes* lessons as defensive candidates, it is not one).

---

## 5 — The valuation seam (where rank reaches the decision)

The substrate's pipeline ends at stage 9, *"project as smart feedback —
ranked lessons inject as priors at decision points"* (intel §2). There are
**three** decision points, at three tiers; today only two are placed:

1. **WAKE / dispatch tier — B11 (QoS scheduler, Layer 0).** Already
   placed: *"B11 consumes it; rot-velocity and fleet-regression tell the
   QoS scheduler which maintenance lane to reserve"*
   (`next-next-admiral-captain-hierarchy.md ## Fleet Intelligence Substrate
   (v3 placement)`). This is mechanical defensive scheduling — "is there
   capacity for maintenance now," not Captain judgment.
2. **FRAME tier — `captain_ground`.** Already placed (council constraint
   #3): once a target cluster C is chosen, surface ranked priors whose
   `sig` touches C. This enriches an *already-selected* target.
3. **SELECT tier — `Mission` (the gap this RFC fills).** Between the other
   two: *which* candidate to advance, across the offensive + defensive
   space. B11 only schedules defensive lanes; `captain_ground` only
   enriches a chosen target. Neither chooses across the unified candidate
   space.

**The seam contract (proposed):**

- The substrate projects, per `target_repo`, a ranked set of **defensive
  candidates** (a `sig` + its deterministic axes + the fuzzy stage-8
  `worth_estimate` advisory). This is the L1 derived index — outside every
  producer (no self-certification), per intel ## Scope discipline.
- `Mission.candidate_space` admits these alongside **offensive
  candidates** (forge/roadmap), each carrying a leverage estimate in a
  **common currency** (the currency definition is an open question — §9).
- SELECT ranks the unified space and the Captain applies judgment on top
  (it does not blindly take rank #1). The cross-ranking is the irreducible
  Captain decision; for cross-*engagement* trade-offs it escalates to the
  Admiral, not the operator (`must_decide_human.md` governs the rare
  human-escalation case).
- Output of SELECT feeds FRAME (`captain_ground` enriches the chosen
  target with priors) → DISPATCH.

This keeps the substrate a *prior, never a fence* (intel ## Scope
discipline): it **ranks and annotates**; SELECT **decides**.

---

## 6 — The loop, and the requirements it satisfies

```
WAKE     Trigger fires (dreaming.md ## Trigger)            [req 6 — wake, not poll]
ORIENT   load Mission: objectives + computed progress       [req 2 — ground before acting]
         + in_flight ledger + ranked defensive candidates
SELECT   rank unified candidate space; Captain picks        [req 3 — cheapest sufficient move;
         highest-leverage move (judgment, not rank#1)        the valuation seam, §5]
FRAME    captain_ground priors + REAL acceptance criteria    [req 1 — verifiable contract]
DISPATCH into topology (data); cheap tiers verify            [req 3 — tiered allocation]
OBSERVE  verifier tiers rule; Verdict → BriefOutcome         [req 4 — never self-verify]
LEARN    BriefOutcome updates the valuation; Lessons         [req 5 — outcomes → doctrine]
PERSIST  Mission progress + save_state handoff (#228) → sleep
```

The requirements in brackets are the Captain-requirement set derived
earlier in this design thread (the agentic-efficiency frame: executors
cheap and parallel, judgment scarce and serial; maximize correct
autonomous fleet output per unit of judgment). Every phase REUSES an
existing primitive except ORIENT/SELECT, which the `Mission` + seam
CREATEs supply.

**Why this beats a bare goal-loop.** A context-window goal (the shape of a
generic `/goal` loop) is ephemeral, single, re-derived each turn, dies on
restart, drifts. Externalizing the mission into durable Redis state buys
what that cannot: survives restart (pairs with the persistent Commandant,
#612); accumulates measurable progress across wakes (each iteration
*advances* state, does not re-derive it); holds **multiple** prioritized
objectives; and is inspectable via the trace stream. The loop becomes a
state machine over durable mission context — the trigger says *when* to
wake, the `Mission` says *what you are for* when you do.

---

## 7 — Sequencing (two separable halves)

**Half A — P2-eligible (not gated).** The mission-grounded loop:

- A1 `BriefOutcome` record + the idempotent ingest off `agentry:verdicts`
  (§3). Smallest slice; the contract that outlives refactors.
- A2 `Mission` type + the Redis store (EXTEND `RedisHandoffStore` #228
  from free-text `next_session_brief` to structured `Mission`).
- A3 `Mission.progress` computation (forge + cfdb + `BriefOutcome`).
- A4 The Mission-advance dispatch arm on `fleet.idle` / `routine.tick`
  (REUSE `meta_captain_dispatcher`; the empty-crew arm becomes
  "load Mission → SELECT → ground → frame → dispatch").

**Half B — gated behind fleet operational health (next-roadmap B6/N2/N5/N6).**
The valuation projection:

- B-axes the deterministic axes over `BriefOutcome` (council constraint #1:
  **novelty, not recurrence-ranking**, carries the signal; constraint #2:
  **interval statistics** — Wilson / beta-binomial, least-squares slope+R²,
  not naive kσ).
- B-lesson structured `Lesson` (EXTEND `lessons.md ## Lesson`: add `sig` +
  metrics; replaces prose `proposed_fence` per intel §2 stage 6).
- B-seam the §5 seam contract into SELECT + `captain_ground` (consumption-
  seam-first, council constraint #3 — wire rank into the consumption seam
  as a stage-0 prerequisite, not a late tail).

Half A makes the Captain mission-driven with offensive (roadmap) selection
only. Half B adds the defensive valuation into SELECT once the substrate is
warranted. The seam is *designed* now (§5); its defensive feed *activates*
on the gate.

**Coder doctrine applies to every slice.** Slices land as briefs with real
acceptance criteria; coders read code and do not compile (the verifier tier
does); per-slice spec-first + council ratification precede dispatch.

---

## 8 — Relation to existing issues / roadmap slices

- Current roadmap P2: `#475` (in-agentry composer role) is the loop host;
  `#612` (Commandant: persistent Captain + stdin-daemon) is the
  persistence Half A assumes; `#692` (ops-dispatcher) is the dispatch-arm
  precursor (B11 "extends #692 ops-dispatcher primitives").
- Next roadmap spine: B6 (= `BriefOutcome` stream), N2 (doctrine-amendment
  loop consumes structured `Lesson`), N5 (memory tier hosts the corpus +
  novelty index, an L1 derived index), N6 (read/projection surface).
- Next-next: B1 (officer protocol spec — "MUST include Captain as a role");
  B11 (QoS scheduler — the defensive WAKE-tier consumer); Admiral tier
  (cross-engagement allocation above `Mission`).

---

## 9 — Open questions (for council / per-slice spec-first)

1. **The common currency for cross-ranking offensive vs defensive
   candidates.** §5 requires one; its definition is unspecified. Candidate:
   a leverage estimate the Captain assigns at SELECT, with the substrate's
   `worth_estimate` as advisory input for the defensive side — but this
   must not let a fuzzy estimate dominate a deterministic objective.
2. **Where SELECT's cross-*engagement* trade-off lives** — Captain
   (within one engagement) vs Admiral (across engagements). The
   admiral-hierarchy implies Admiral owns cross-engagement; this RFC
   assumes within-engagement SELECT is the Captain's and defers the
   cross-engagement case to the Admiral spec (B1).
3. **`BriefOutcome` as a materialized record vs a query.** §3 specifies a
   record; an L1 derived index could be a re-derivable view. Trade-off:
   materialization simplifies the consumers; a view avoids a second source
   of truth. Council to rule.
4. **Novelty index mechanics** (council constraint #1) — deterministic
   near-neighbour over the corpus vs Meilisearch semantic novelty (where
   determinism ends, intel §1).
5. **Whether `Mission` warrants its own `specs/concepts/` file or extends
   an as-yet-unwritten operational-captain spec.** This RFC argues CREATE;
   a council may prefer to fold it into the B1 officer-protocol spec.

---

## Sources

- `docs/roadmap/intelligence-substrate-design.md` (DRAFT, 10-lens council
  2026-05-30) — `BriefOutcome`, axes, the 9-stage pipeline, scope
  discipline, the three council constraints.
- `docs/roadmap/next-next-admiral-captain-hierarchy.md` (5-lens council
  2026-05-24) — fleet hierarchy, three-layer architecture, intel substrate
  v3 placement, per-target-repo doctrine ownership.
- `docs/roadmap/next-self-extending-fleet.md` — the B6/N2/N5/N6 valuation
  spine and tie-ins.
- `docs/roadmap/current-the-agentry-way.md` — P2 Captain promotion;
  the substrate's deferral + fleet-health scope gate.
- `specs/concepts/`: `outcome.md`, `lessons.md`, `captain_ground.md`,
  `captain_freshness.md`, `dreaming.md`, `brief_state_stream.md`,
  `must_decide_human.md`, `captain_cli.md`.
