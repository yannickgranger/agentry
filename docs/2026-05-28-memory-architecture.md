# 2026-05-28 Memory Architecture — Decompose by Authority, Not Temperature

> **Status: DRAFT — NOT RATIFIED.**
>
> This is a **working capture** of a settled operator + Captain
> conversation, written down for review. It is NOT a
> `specs/concepts/` canonical concept — promoting any part of this
> model into doctrine requires a council and a spec PR (per
> `CLAUDE.md ## Spec-first discipline`). Until then, nothing here
> binds brief dispatch, gates, or code. Treat it as a reasoned
> proposal to argue with, not a contract.
>
> Companion to `docs/roadmap/next-next-admiral-captain-hierarchy.md` (the v3
> roadmap). Where that doc's N5 / B4 memory-tier cluster assumes a
> temperature model (core / recall / archival), this doc argues the
> primary cut is wrong and proposes a replacement axis. The roadmap
> is not amended by this draft; the tension is recorded in
> ## Divergences from current repo state.

## Position

"Memory" is a word that hides at least six distinct things behind one
label. The fleet's instinct — inherited from every SOTA agent-memory
system on the market — is to organise memory by **temperature**: a hot
tier loaded into every context, a warm searchable tier, a cold archive
that ages out. The roadmap preview borrows exactly this from MemGPT /
Letta (`docs/roadmap/next-next-admiral-captain-hierarchy.md ## SOTA we borrow from`,
"Tier model core / recall / archival") and Anthropic's April-2026
memory tool.

The thesis of this doc is that **temperature is the wrong primary
cut.** It is an access-pattern optimisation masquerading as an
architecture. The axis that actually governs whether a piece of memory
is *safe* is **authority**: who is the source of truth, and who can see
and curate it. Decomposing by authority makes the dangerous memory
visible and the safe memory cheap. Decomposing by temperature hides the
danger inside the "hot" tier, where it does the most harm.

The operator's standing rule — **facts, not opinions** — is the
one-line summary of the whole model. The rest of this doc is the
reasoning that makes that rule load-bearing rather than a slogan.

## The disaster we are designing against

Anthropic's Managed-Agents memory feature is the cautionary case. The
operator forbids Anthropic-style memory for the fleet, and the reason
is precise: that feature has **three properties co-occurring**, and it
is the co-occurrence — not any single property — that makes it
dangerous.

1. **Authoritative.** There is no external source to re-check the
   memory against. The memory *is* the truth. When it is wrong, nothing
   contradicts it.
2. **Opaque.** Claude is the filter that decides what gets saved. The
   operator cannot see, audit, or curate the contents. Curation
   happens inside a black box.
3. **Opinion-shaped.** It stores assertions ("the architecture should
   be X", "approach Y didn't work"), not facts ("commit abc changed
   file Z at line N").

The failure mode is mechanical: a stale or partial memory — an
assertion that was true at the time, or only ever half-true — gets
*derived into* a downstream architecture choice. Because the memory is
authoritative, nothing re-checks it. Because it is opaque, the operator
never sees the bad input. Because it is an opinion, there is no fact to
falsify it against. The wrong choice is **undetectable after the fact**:
you cannot reconstruct that it came from a bad memory, because the
memory is the only record and it looks like a decision.

The mitigation is to **remove any one of the three properties** —
removing any single one bounds the blast radius:

- Remove *authoritative* → make it derived. A stale derived memory is a
  cache miss; you re-derive from the source and it self-corrects.
- Remove *opaque* → put it through review + a visible equivalence gate.
  Drift gets caught by the gate, not propagated silently.
- Remove *opinion-shaped* → store facts. A stale fact is detectable
  because the source it was derived from has moved.

The fleet already removes all three for most of its memory (cfdb is
derived, `specs/concepts/` is reviewed, lessons are gated). The danger
is the one place that re-introduces all three at once — see
## The danger zone: L5.

## Six layers by authority

The decomposition. Each layer is defined by **(source of truth) ×
(visibility)** — specifically, *is Claude the authoritative filter?*
The answer to that single question is what determines whether
the missing-update-discipline problem (## Update discipline) can hurt.

| Layer | Source of truth | Is Claude the authoritative filter? | agentry example | Staleness handling |
|---|---|---|---|---|
| **L1 Derived index** | code / git / forge / verdicts | **No** | cfdb; the `intents-<slug>` index; (M4) the `lessons-<slug>` index | re-derive on demand; never trust the cache over the source |
| **L2 Reviewed artifact** | the artifact, gated by review + graph-specs | No | `.agentry/lessons.md`; `specs/concepts/`; `CLAUDE.md`; RFCs | review + graph-specs equivalence + the drift-audit cadence |
| **L3 Continuity snapshot** | a timestamped snapshot of state-at-T | partial | `mcp__memory__save_state`; the old `~/agent-zero` session states; the git-resume startup hook | recency-decay, bounded length; read as "true at T", not "true now" |
| **L4 Preference / directive** | the user | partial | the `feedback_*.md` memories; `CLAUDE.md` user rules | user re-confirms; surface it, do not silently trust forever |
| **L5 Strategic rationale / digest** | a lossy capture of past reasoning | **Yes — the danger zone** | the #611 archivist as currently designed (session-digest index) | **RESOLVED as ANCHOR** — see below |
| **L6 Opinion / assumption** | none | **Yes** | banned (`CLAUDE.md` "what not to save") | DO NOT STORE |

The table sorts, top to bottom, from "Claude is not the filter" to
"Claude is the only filter". That gradient is the danger gradient. L1
and L2 are safe because authority lives outside Claude. L6 is banned
because authority lives *only* inside Claude and there is nothing to
re-derive against. L5 is the interesting case, because it is the one
layer the fleet is currently building in the dangerous shape.

### The L5 resolution — convert to L1, never store

L5 is the strategic-rationale / digest layer: a lossy capture of *why*
past reasoning went the way it did. As currently designed — the #611
archivist, which "indexes session-digests (one per closed session)" —
it has all three disaster properties. A session-digest is authoritative
(no external source to re-check the digest against), opaque (Claude
curates the digest), and opinion-shaped (a digest is a summary of
reasoning, i.e. assertions).

The resolution is **not** to add review or scoring on top of the
digest. It is to **convert L5 into L1**: never store a Claude-curated
digest of rationale at all. Re-derive the rationale on demand from
**reviewed artifacts** — the issues, RFCs, and commit messages that
already record the decisions — via a role. The rationale was never lost;
it lives in the forge issue threads, the RFC bodies, and the git log.
A role that re-reads those on demand gives you the rationale with L1
safety (re-derivable, source-backed) instead of L5 danger
(authoritative, opaque, opinion-shaped).

This is the single most important structural decision in the model:
**there is no L5 store. L5 is a query against L1+L2 sources.**

## Update discipline — why authority is the right axis

There is a property of Claude that makes the authority cut not just
elegant but necessary: **Claude cannot hold memory contents in working
context, so it will not remember to update a fact when that fact
changes.** If a stored memory says "X is true" and X stops being true,
nothing inside Claude triggers an update — the memory was written once
and is never revisited unless something reads it.

This missing update-discipline is **fatal for exactly one combination**:
authoritative + opaque + opinion-shaped memory (i.e. L5/L6). There, the
stale write is never corrected and never detected.

For every other layer it cannot hurt:

- If the memory is **derived (L1)**, there is nothing to update — you
  re-derive from the source, which is always current. The "update" is
  the re-derivation.
- If the memory is **reviewed (L2)**, the gate catches the drift. When
  code moves away from `specs/concepts/`, `graph-specs check` fails;
  the equivalence layer *is* the update-discipline, externalised into a
  CI gate instead of relying on Claude to remember.

Therefore the design rule is unconditional: **never make memory
authoritative.** Make it derived (re-derive) or reviewed (gate catches
drift). Both route around the missing update-discipline. This is the
mechanical justification for "facts, not opinions" — an opinion is the
one thing you cannot re-derive and the gate cannot check.

## Roles are the L1 operational mechanism

If L1 is "re-derive from the source", the implementation question is
*what does the re-deriving?* The answer is **a role, not a store.**

A "memory" in the safe sense is not a thing that accumulates. It is a
**role that re-derives from an authoritative source on demand, caches
the result, and invalidates the cache by event or by agent.** Nothing
accumulates; staleness is a *cache miss*, not *corruption*. A cache
miss is cheap and self-healing; corruption is silent and undetectable.
That distinction is the whole payoff of the authority cut.

Three concrete roles realise this:

- **Backlog archaeologist** — re-derives INTENT from the forge issue
  backlog (forge → INTENT). What did we mean to build?
- **Git crawler** — re-derives HISTORY from git commits, PRs, and
  commit messages (git → HISTORY). What actually happened, in what
  order?
- **Doctrine archivist** — re-derives the canonical CONCEPT from the
  `specs/concepts/` corpus and the RFCs (specs + RFCs → CONCEPT). What
  is the ratified meaning of a term, right now?

**HOMONYM FLAG — two "archivists", opposite safety.** The "doctrine
archivist" above is **NOT** the forge issue #611 "archivist". They
share a word and nothing else:

- The **#611 archivist** *stores* session-digests — one Claude-curated
  digest per closed session, indexed for recall. That is L5:
  authoritative, opaque, opinion-shaped. Dangerous.
- The **doctrine archivist** *re-derives* canonical concepts from the
  spec corpus on demand. That is L1: source-backed, re-derivable,
  fact-shaped. Safe.

Same noun, opposite position on the danger gradient. Any future spec or
brief that uses the word "archivist" MUST disambiguate which one it
means, because the two are exact inverses on the property that matters.
(The roadmap preview's N5 "archivist as tier manager" inherits the
#611 lineage, not the doctrine-archivist one — see
## Divergences from current repo state.)

## Purpose — the roles exist to triage drift vs. bug

The three roles are not memory for memory's sake. They exist to power
one specific judgment the fleet needs to make constantly:
**given a discrepancy between what the code does and what it should do,
is this an ARCHITECTURE problem or an EXECUTION problem?**

The triage needs three sources, none of them stored as opinion:

```
intent          (backlog archaeologist)   what we meant to build
   ×
implementation  (cfdb / source)           what the code is now
   ×
history         (git crawler)             how it got from one to the other
```

The cross-product classifies a discrepancy:

- **ARCHITECTURE problem** — the code *once matched* intent and then
  **drifted** across commits. (History shows a match that decayed.)
  The fix is architectural: realign code to intent, or amend the
  intent.
- **EXECUTION problem** — the code **never matched** intent, or is a
  pure code bug with no architectural story. (History shows it was
  always wrong.) The fix is a bug fix.

You cannot make this call from any one source. Implementation alone
tells you the code is wrong but not whether it was ever right. Intent
alone tells you the goal but not whether you hit it. History alone
shows churn without a target. The judgment is exactly what the
drift-audit cadence (RFC #897) plus graph-specs equivalence already
reach for; **the three roles are the fetch layer that feeds that
judgment** — they supply the three facts, fresh, on demand, and the
audit logic does the classification.

## Invalidation physics differ per memory type

A second reason temperature fails as the primary cut: **different
memory types are invalidated by different forces.** Recency only
governs one of them. A cold/warm/hot model assumes age is the universal
solvent, which is true only for continuity.

| Memory type | Invalidated by | NOT invalidated by |
|---|---|---|
| **Facts** | source-change (re-derive from the moved source) | age — a fact derived today and a fact derived a year ago are equally current if the source hasn't moved |
| **Continuity** | recency / supersession (a newer snapshot supersedes) | source-change — it was a snapshot of state-at-T, not a claim about now |
| **Methodology** | a **better-scored method** for the same problem-class | recency — a good method from a year ago is *still good*; age does not degrade a method |
| **Skills** | a superseded capability | recency — a crystallised skill is current until something better exists |

Temperature / recency fits **continuity and nothing else.** That is
precisely why the cold/hot/warm tier model fails on the high-value
types: it would age out a perfectly good year-old method (methodology)
or demote a fact whose source never moved (facts) on the basis of a
clock, which is the wrong invalidation signal for both. The
authority-and-type model invalidates each thing by the force that
actually governs it.

## Idempotency is a strength, not a defect

Claude restarts clean every session. The industry treats this as the
core *problem* memory must paper over — "the agent forgets". This model
treats it as a **strength to preserve**: given the same
**(method + facts)**, Claude produces the same reasoning. That is
**Temporal-style determinism applied to cognition** — the same input
deterministically yields the same output, which makes reasoning
reproducible, auditable, and replayable.

It reframes memory's job. Memory does **not** exist to give Claude
mutable state to carry between sessions. Memory exists to **supply
(method + fresh facts) deterministically.** Method comes from the
methodology layer; fresh facts come from the L1 roles re-deriving from
source. Feed the same method and the same facts, get the same
reasoning — every time, regardless of which session runs it.

This is the *root* reason "facts, not opinions" matters, beneath all
the others:

- An **opinion is mutable state**. Carrying it between sessions breaks
  determinism — the same nominal input now yields different reasoning
  depending on what opinions accreted along the way. Worse, the
  accretion is invisible (it's L5/L6 opaque).
- A **method + a derived fact preserve determinism** — both are
  re-derivable, both are inspectable, neither is hidden mutable state.

So the determinism argument and the safety argument are the same
argument seen from two angles. Banning opinions keeps cognition
reproducible *and* keeps memory safe.

## Methodology is the apex memory value

If facts are re-derivable (so memory of them is cheap) and continuity
ages out (so it is low-value past its window), then the **highest-value
thing memory can carry is methodology** — and it is exactly the thing
the fleet currently has no home for.

A methodology memory is a **method / invariant / epistemology**, shaped
as a triple:

```
(problem-class  +  procedure  +  scoreable outcome)
```

It is emphatically **NOT** a point-in-time fact.

**A BAD lesson** (and the fleet writes these today):

> "podman cp at spawn has problem X."

This is derivable from the code and the commit that fixed it; it is
situation-specific; you would write a hundred thousand of them; and it
has near-zero reuse. It belongs in cfdb / git (L1), not in a methodology
memory. Storing it as a "lesson" is mistaking a fact for a method.

**GOOD method-lessons** — both are instances of the *same* problem-class,
"prioritisation under scarcity":

- (a) "Identify the most-drifted crates, cross-reference the backlog
  fix-issues against them, and let the intersection set the refactor
  priority." *(This procedure, run on agentry, converged to
  orchestrator-runtime: god-objects, complexity > 85.)*
- (b) "Correlate the fleet-authored backlog (fix / defect / refacto
  issues) against the operator-authored roadmaps; take the
  intersection clusters; decide per cluster whether to re-architect,
  patch, or rewrite." *(This procedure allocates the refactor budget.)*

Both are reusable across many concrete situations because they name a
*problem-class* and a *procedure*, not an incident.

The operator's own phrasing names the gap exactly: **"not sure they
worked but felt helpful" IS the gap.** Without a **scoring mechanism**
you cannot answer "did it work?" — "felt helpful" is an opinion (L6),
and an unscoreable method is just an opinion wearing a procedure's
clothes. **Scoring converts "felt helpful" into "wins this class"**: it
turns the method from an assertion into a fact about the method's track
record, which is re-derivable (you can re-tally the outcomes) and
therefore safe.

Division of labour: **cfdb stacks the facts; Claude carries the scored
methods.** The fact tier is mechanical and re-derivable; the method
tier is the cognitive asset worth preserving across sessions — but only
once it is scored, because scoring is what keeps it on the fact side of
the opinion line.

## The graduation loop — methods become skills

Methodology memory is the **provisional** form of a method. There is a
**graduated** form: a **skill**.

```
scored method  ──(wins its problem-class, stabilises)──>  promote to SKILL
```

A method that consistently wins its problem-class and stops changing is
no longer provisional — it is a crystallised capability. **Skills are
crystallised methods.** The scoring is the **gate** between the two
states: a method graduates only when its score says it reliably wins
the class.

This mirrors, on the *method* side, the loop the fleet already runs on
the *fact* side:

| | fact side (exists today) | method side (this proposal) |
|---|---|---|
| provisional form | a `Lesson` | a scored method |
| gate | `LessonCouncil` ratifies; `fence-proposer` promotes | scoring: "wins this class" |
| graduated form | a cfdb ban-rule (a fence) | a skill |

The fact-side loop (`fence-proposer` turning a lesson into a cfdb rule,
per `specs/concepts/dreaming.md ## DiagnosticCrew` and
`specs/concepts/lessons.md`) is real and shipping. The method-side loop
is entirely absent. That absence is the central gap (next section).

## Divergences from current repo state

Cross-referencing this model against the actual repo surfaced both
confirmations and tensions. The confirmations: the danger is real and
already partly built. The tensions: the brief that produced this doc
slightly under-counted the existing taxonomy, and the spec corpus
already carries one split-brain in this area.

### Gaps the model exposes (actionable findings)

1. **The lessons system is failure-fact-shaped, with no methodology
   home.** `specs/concepts/lessons.md ## LessonKind` is a *failure
   taxonomy*: `RepeatedFailure`, `DoctrineGap`, `FenceGap`,
   `SplitBrain`, `DriftFromSpec`, `BoyScoutDebt`, `CrystallizingDrift`.
   `LessonCouncil` (`dreaming.md ## LessonCouncil`) ratifies *facts*.
   `fence-proposer` promotes lesson → cfdb-rule (a *fact-side* fence).
   There is **no methodology home**: no method library keyed by
   problem-class, no method scoring, no method → skill promotion bridge.
   Every existing surface is on the fact side of the line. The apex
   value (## Methodology is the apex memory value) has nowhere to live.

2. **The roadmap's N5 memory tier inherits the temperature bias.**
   `docs/roadmap/next-next-admiral-captain-hierarchy.md ## N5 — Memory tier maturation`
   defines the tier model as **Core (hot) / Recall (warm) / Archival
   (cold)** and sources it from MemGPT/Letta (## SOTA we borrow from,
   row 1). That is the temperature cut this doc argues against as the
   *primary* axis. The temperature model is not *wrong* as an
   access-pattern optimisation — it is wrong as the organising
   principle, because it hides L5 inside "hot" and applies recency
   invalidation to methods and facts that recency does not govern (see
   ## Invalidation physics differ per memory type). This doc does not
   amend the roadmap; it records the tension for the council that would
   ratify either model.

3. **The #611 archivist is L5-shaped — the danger.** Issue #611
   (verified read 2026-05-28) is explicit: the archivist "indexes
   session-digests (one per closed session)", and the EPIC body itself
   flags the recall hole it tries to close as "strategic-context
   recall (decisions made, threads in-flight, why things were
   rejected)" — i.e. *rationale*, the L5 payload. As specced it is a
   Claude-curated session-digest index: authoritative + opaque +
   opinion-shaped. This is precisely the disaster shape
   (## The disaster we are designing against). The resolution
   (## The L5 resolution) is to NOT build the digest store and instead
   re-derive rationale from reviewed artifacts via the doctrine
   archivist (L1).

### Tensions found while cross-referencing (recorded honestly)

- **LessonKind has 7 variants, not the 6 in the source brief.** The
  brief that produced this doc listed `DriftFromSpec, SplitBrain,
  RepeatedFailure, FenceGap, BoyScoutDebt, CrystallizingDrift`. The
  actual `specs/concepts/lessons.md ## LessonKind` also carries
  **`DoctrineGap`** (a brief failed because no spec section covered the
  case). The full set is seven. This doc uses the spec's seven. The
  omission does not change the argument — `DoctrineGap` is also a
  failure-shape, reinforcing finding (1) that the taxonomy is entirely
  fact/failure-shaped — but it is recorded so the count is accurate if
  this draft is later promoted.

- **A `LessonStatus` ↔ `CouncilVerdict` split-brain already exists in
  the spec corpus.** `specs/concepts/lessons.md ## LessonStatus` names
  the promotion states `Provisional` / `Accepted` / `Rejected
  { rationale }`. `specs/concepts/dreaming.md ## CouncilVerdict` names
  the same council's terminal outcomes `Promoted` / `Suppressed
  { reason }` / `Stale`. These are two vocabularies for one
  transition (the `LessonCouncil` ruling on a `Lesson`). This is an
  *existing* doctrine inconsistency, orthogonal to the memory model but
  surfaced by reading both specs side by side; it is flagged here so a
  future audit-pass (roadmap P4, per-context audit) can resolve it. It
  does not block this draft.

- **`.agentry/lessons.md` markdown vs. `Lesson` struct invalidation.**
  `lessons.md ## LessonsFileSchema` is append-only; supersession is
  expressed via `superseded_by` on the structured record, not by
  editing the file. That is correct *continuity/fact* handling (L2 +
  L1) — but note it has no notion of a method being *outscored* (the
  methodology-invalidation force in ## Invalidation physics). The
  existing supersession is recency/specificity-driven, which fits
  facts and continuity but not methods. Another symptom of finding (1).

## Restated apex

The whole model compresses to one chain:

> **cfdb stacks facts; roles fetch them on demand; Claude carries
> scored methods and applies them idempotently; winning methods
> graduate to skills.**

And one ban list, every item of which is either derivable or
non-generalising (so storing it is pure downside):

- **opinions** — non-derivable mutable state; breaks determinism; the
  root of the disaster.
- **point-in-time facts** — derivable from code / git / forge; belong
  in cfdb / the L1 roles, not in a memory store.
- **implementation details** — derivable from source; situation-specific;
  near-zero reuse.

What survives the ban is exactly what is worth carrying across a clean
restart: a fresh fact you can re-derive, and a scored method you can
apply deterministically. Everything else is either a cache miss waiting
to happen or a liability waiting to be derived into a wrong decision.

## Sources

- Operator + Captain conversation producing this model (not directly
  observed by this doc's author; captured from the dispatch brief).
- `docs/roadmap/next-next-admiral-captain-hierarchy.md` — N5 memory tier cluster, B4
  tiered-memory bridge, the MemGPT/Letta SOTA table (the temperature
  model this doc argues against as the *primary* cut).
- `specs/concepts/lessons.md` — `LessonKind` (7-variant failure
  taxonomy), `LessonStatus`, `LessonStore`, `MeilisearchLessonStore`,
  `LessonsFileSchema`, `IntentIndexer` (the fact-shaped lessons +
  intents substrate as built).
- `specs/concepts/dreaming.md` — `Lesson` / `DiagnosticCrew` /
  `LessonCouncil` / `CouncilVerdict` / `fence-proposer` (the fact-side
  lesson → fence graduation loop).
- forge `agency:yg/agentry` #474 — per-target_repo lessons substrate
  (the Meilisearch + sleeptime + `.agentry/lessons.md` design;
  explicitly drops a quality-scorer — "pipeline IS the gate" — which is
  the methodology-scoring gap this doc names).
- forge `agency:yg/agentry` #611 — archivist EPIC (session-digest
  index; confirmed L5-shaped on read 2026-05-28).
- `CLAUDE.md ## Spec-first discipline` — the council + spec-PR gate any
  promotion of this draft into `specs/concepts/` must pass.
- RFC #897 — drift-audit cadence, the existing consumer of the
  intent × implementation × history triage this model's roles would
  feed.
