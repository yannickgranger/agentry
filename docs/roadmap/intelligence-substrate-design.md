# Fleet Intelligence Substrate — design + council deliberation

**Status: DRAFT, NOT RATIFIED. Council-reviewed 2026-05-30.** Emerged from a
design exploration, then reviewed by a 10-lens specialist council. **§1–§3 are
the original proposal as first written; the council corrected and superseded
several of its claims.** The deliberation, the corrections, and the knowledge it
produced are in **## Council deliberation & knowledge** — read that for the
current state. §1–§3 are preserved as the artifact the council reviewed (the
proposal → correction narrative is itself the knowledge). The concepts named
here (*valuation layer*, `BriefOutcome`, *failure-signature*, the cross-terms)
are proposals, not yet owned by any `specs/concepts/` file.

## Purpose

Define the **deterministic data set** and the **transformation pipeline** that
turn the fleet's raw per-brief signals into *smart feedback* — a better prior
delivered into the next decision — independent of any producer. The motivating
distinction:

- A **fence** is a control bolted to the gate: negative, binary,
  after-the-fact. Fences accumulate.
- **Smart feedback** is intelligence delivered into a decision: it changes the
  prior a brief is authored on, the context a coder works from, the judgment a
  dispatch carries. Intelligence compounds.

The substrate's output is the latter. A fence is at most a rare downstream
terminus, never the goal.

## Scope discipline (the invariant that prevents failure paths)

- Deterministic axes **rank**; one fuzzy step **annotates**; nothing **gates**.
- The valuation is **cross-producer** and lives **outside every producer** — a
  producer that grades the worth of its own output is self-certifying (the same
  principle as the coder not judging its own code).
- Output is a **prior, not a fence**.
- The test for any new criterion: does it produce *ranking signal or advice*
  (safe), or does it want to *reject* something (a failure path)? Keep every
  criterion on the safe side and the rubric can grow without adding failure
  paths.

## §1 — Invariants & deterministic data set

*⚠ Council (2026-05-30): this section's `concentration`, `touched_cluster`, and
`failure-signature` carry latent bugs — see ## Council deliberation › Statistical
findings.*

### Atomic record — `BriefOutcome`

One per terminal brief. Every field computable from the streams alone, no model:

- `brief_id`, `topology{name, version}`, `target_repo`
- `verdict ∈ {Shipped, Failed, ReworkNeeded}`, `rework_count`
- `roles[]` — per-role terminal outcome
- `findings[]` — `{category (FenceKind ∪ finding-cat), severity (Blocker|Warn),
  origin (Mechanical|Model), locus (file/qname)}`
- `refusal_count`
- `touched{files[], qnames[]}` — resolved through cfdb
- `wall_seconds`, `latency_steps[]`
- `submitted_at`, `terminal_at`, `trace_ref`

**Provenance (reality check).** Every input above is *wired today*:
`agentry:verdicts` (`lifecycle_driver.rs`), `Verdict.refusal_count`,
`ReviewFinding`, `FenceKind` (`precommit_gate.rs`), `LatencyEvent`/`TraceMetric`.
What does **not** exist: the `BriefOutcome` record, any cross-brief index, and
every derived signal below. Today every signal is per-brief only — no cross-brief
rollup (the spawner success-rate collapse from ~73% to ~10–40%, in
`docs/brief-loop-seam-audit.md`, was caught by hand for exactly this reason).

### Invariants

- **INV-1** — one terminal verdict → exactly one `BriefOutcome` (idempotent).
- **INV-2** — every field stream-derivable; if a field needs an LLM it is not in
  this set.
- **INV-3** — records immutable once terminal.
- **INV-4** — no count admissible without its exposure denominator (rate, never
  raw count).
- **INV-5** — `touched → cluster` resolves through cfdb, the one cluster
  definition.

### Failure-signature

`sig = (verdict_reason, dominant_finding_category, touched_cluster)`,
reproducible from one `BriefOutcome`. Recurrence and novelty defined on `sig`.

### Deterministic axes

Over a window `W` and grouping `g`:

- `exposure(g,W)` = #briefs ; `rate(g,W)` = failures / exposure
- `recurrence(sig,W)` = #briefs sharing `sig`
- `concentration(sig)` = Herfindahl index of `sig`'s qnames over cfdb clusters
- `trend(x,W)` = `x(W) − x(W−1)`
- `novelty(sig)` = `1 − max_sim(sig, corpus)` — deterministic on the structured
  signature; semantic novelty via Meilisearch is where determinism ends.

## §2 — Data processing & transformation

*⚠ Council (2026-05-30): stage-5 recurrence-ranking is statistical theatre at
fleet volume (novelty carries the load); fleet-regression must be
interval-based, not kσ; and the stage-9 consumption seam is actually the stage-0
bottleneck — see ## Council deliberation.*

Stages 1–7 deterministic, 8 fuzzy-advisory, 9 projection:

1. **Ingest** — terminal verdict → `BriefOutcome`. Tap `agentry:verdicts`.
2. **Signature** — compute `sig` for each Failed/ReworkNeeded record.
3. **Aggregate** — roll up by `sig × (role, topology, cluster) × W`.
4. **Derive** — `rate, recurrence, concentration, trend, novelty` per `sig`.
5. **Cross-fertilize** — named cross-terms (each with a name *and* a
   remediation):
   - `recurrence × concentration × trend>0` → **rot-velocity**.
   - `novelty high × recurrence-trend rising` → **crystallization** (producer for
     `LessonKind::CrystallizingDrift`, which has none today).
   - `rate-anomaly` → **fleet-regression** (the spawner-collapse case).
6. **Lesson materialization** — a `Lesson` is produced when a `sig` crosses a
   deterministic threshold (`recurrence ≥ k`, or crystallization, or
   fleet-regression). `Lesson = {id, sig, trigger_term, evidence, metrics,
   discovered_at}` — **data, not a remediation**, replacing today's prose
   `proposed_fence`.
7. **Rank** — deterministic composite from the cross-term that fired. Ordered;
   nothing discarded.
8. **Annotate** (only fuzzy step) — an LLM judge adds advisory
   `{semantic_leverage, timing_nature, worth_estimate}`. Does not alter rank,
   does not gate.
9. **Project as smart feedback** — ranked lessons inject as *priors* at decision
   points (e.g. authoring a brief on cluster C surfaces lessons whose `sig`
   touches C). A prior, not a fence.

**Today's reality:** only `RepeatedFailure` lessons exist, clustered on
verdict-reason (`post_mortem_clusterer.rs`), carrying prose not metrics.
`fence_proposer.rs` drafts a sentence; `lesson_council.rs` gates well-formedness,
not worth. Stages 1–9 are new.

## §3 — The phosphene question (original proposal)

*⚠ Council (2026-05-30): the phosphene factual claims below (file sizes,
"directly liftable", correlator-as-stage-5) are **corrected** by the council, and
the three options are **resolved** — see ## Council deliberation.*

### What agentry has today

Rich per-brief signal *production*, fully wired. Zero cross-brief aggregation.
One lesson kind with no metrics. The per-brief *reactive* layer (coder
self-retry, rework dispatch, the `dream_listener → meta_captain_dispatcher`
fail→meta-brief loop, watchdog/reaper) is autonomous and strong; the cross-brief
*learning* layer stops at the human Captain.

### Phosphene quality read (as originally written — see council corrections)

`agency:yg/phosphene` is genuinely good engineering: production-grade core (zero
raw `unwrap`/`expect`/`panic`/`todo` in prod paths; rich `thiserror` + outcome
enums; injectable `Clock`; bounded buffers; `AUDIT-Hx` review scars), clean
hexagonal 5-crate workspace, strict CI. The headline algorithms are real
(`fusion/belief.rs` Bayesian belief network; `fusion/correlator.rs` multi-signal
correlation; absence detection; mood FSM; least-squares TTF). Three caveats:
organs-without-nerves (daemon doesn't wire the fusion layer), the real-infra gate
is defeated (`#[ignore]`'d Redis tests), and there is no spec-first layer.

### The decision (original framing — see council resolution)

- **(a) New shell** — reshape phosphene into agentry's intelligence center.
- **(b) Import pieces** — lift proven components, leave phosphene's identity.
- **(c) Nothing** — build native; phosphene stays the operational tower.

### Open question parked (rapid intervention)

Whether a rapid-intervention capability belongs in the operational plane:
reversible + low-risk + fast → the fleet acts; irreversible / high-blast → defer.
A rapid squad **contains** (halt, isolate, circuit-break); it does not
**remediate** — the fix still goes through the normal pipeline. Containment buys
time; the valuation layer buys wisdom; neither authors the fix.

---

## Council deliberation & knowledge (2026-05-30)

A 10-lens specialist council reviewed this draft against the source (phosphene
cloned locally, agentry's specs/code/roadmap), charged to **self-discover and
verify, not trust the draft**. It converged through three rounds of
cross-examination — recorded here as agreement reached, not a forced merge. The
value is the reasoning below, not the vote.

### What each lens established

- **clean-arch** — verified phosphene's hexagonal layering is real
  (dependency-free domain leaf, ports carry only domain types). But the fusion
  modules live in the *application* crate, coupled to `crate::limbic::Signal`;
  the `DaemonLoop` composition root wires an *operational* identity
  (pipeline→classify→poke→alert) that cannot be reshaped into a valuation shell
  by parameter substitution. Ruling: **"(a) is just (c) with cross-forge overhead
  — the composition root can't be reshaped, only replaced."** The valuation layer
  belongs as a *consumer behind a port* (`BriefOutcomeStore` in
  `orchestrator-types`), never wired into a producer. One new dependency: agentry
  has no `Clock` trait — it needs one inner-layer slice before any engine lands.

- **ddd** — phosphene owns an **Operational Sensing** bounded context (live,
  per-agent, ephemeral); agentry owns **Fleet Valuation** (cross-brief,
  retrospective, durable). Distinct contexts separated on the temporal axis.
  Hosting valuation inside phosphene (a producer) is **self-certification —
  forbidden by this draft's own scope rule**, not merely risky. Homonym hazards
  if merged: `Watchdog` (phosphene = mechanical probe vs agentry = LLM judge —
  critical), `Classification`, `Signal`, `Observation`, `Mood`. Any import needs
  a `specs/concepts/valuation.md` anchor or it fails `arch-check` on day one.

- **rust-systems** — traced the concrete drag-along: `belief.rs`/`correlator.rs`
  import `crate::limbic::{Signal, SignalSeverity}` + `Clock` + `MoodState`.
  Opened at "(b) lift," then **conceded** under cross-examination: `belief.rs`
  clears its observations each cycle (`:545`) — an intra-batch classifier, not a
  recursive filter; `correlator.rs`'s `density/10.0` calibration (`:152`) is
  tuned for sub-second arrival and yields `strength≈0.00001` at weekly volume.
  Settled: lift **only `ttf.rs::linear_regression`** (`ttf.rs:775–818`, zero
  domain coupling) as the trend primitive. thiserror 1.0/2.0 skew is contained to
  `phosphene-sis`.

- **solid** — `phosphene-domain` sits in the Zone of Pain (D≈0.78). **CRP
  violation** in (a): `belief.rs`/`correlator.rs` pull `Signal` from the 38 KB
  application `mood` module, forcing valuation consumers to compile operational
  machinery they don't use. **ADP**: no clean cross-forge dependency exists (no
  tags, no registry). (a) is structurally disqualified; the deterministic-ranks /
  fuzzy-annotates / never-gates split (§2) is a clean interface segregation.

- **data-substrate** — the decisive statistical review. (i) `sig` is a product of
  ~10 × ~10–20 × dozens of categoricals; at fleet failure-volume (tens/window)
  the occupied space is near-empty (Poisson), so **recurrence-ranking ranks noise
  — "statistical theatre"**; novelty (no n-power needed) carries the load. (ii)
  **Herfindahl concentration inverts at small support** — it pins "localized" at
  recurrence=1, voiding "concentration is the discriminator" where ~all sigs
  live. (iii) `dominant_finding_category` is an argmax over 1–2 findings — flips
  on a single Warn→Blocker, so the signature is **not perturbation-stable**. (iv)
  `touched_cluster` via *mutable* cfdb breaks INV-3 unless frozen at terminal
  time. (v) `fleet-regression`'s kσ at n<30 is the textbook small-sample trap →
  **Wilson/beta-binomial interval**. phosphene's engines fuse the wrong observable
  in the wrong time domain.

- **feedback-epistemics** — the decisive exploitability review. The loop *already
  closes* (`post_mortem_clusterer` → `LessonStore` → `captain_ground`'s "## Prior
  lessons"), but the consumption endpoint is **blunt**: `relevant_for` is
  keyword-substring sorted by `discovered_at` desc, and `PriorLessonsRow` is an
  explicit no-rank, no-truncate pass-through. **The rich rank has nowhere to
  land** → *false-closure*: a richer producer feeding an unranked consumer is an
  epistemic regression (more recall, same precision, more reading load). The #1
  change is wiring rank into the consumption seam — native, phosphene-independent,
  a **stage-0 prerequisite, not a stage-9 afterthought**. Stage-6 structured
  `Lesson` (replacing the prose `proposed_fence`) — strong yes.

- **code-quality-reuse** — phosphene's core is production-grade, **but "directly
  liftable" is refuted**: `belief.rs`/`correlator.rs` are welded to
  `crate::limbic::Signal` in `mood.rs`. "Organs without nerves" confirmed and
  worse — `DaemonLoop` has no field for the fusion types; the live loop is
  all-InMemory. **Factual corrections to §3:** mood.rs is 1187 lines, ttf.rs
  1724, cascade.rs 1281 (the "nothing >700 lines" claim is false); skipped BDD is
  ~2%, not ~26% (the damning fact is the all-InMemory CI *plane*). `correlator` is
  the wrong shape (5 s window). thiserror-1.0 trap in SIS.

- **doctrine-guardian** — (a) is doctrine-blocked: runner-not-composer; **total
  spec-debt** (no `specs/`, no `.cfdb/queries/`, no arch-check — every pub item
  would fail `graph-specs` on day one); **roadmap-scope violation** (zero roadmap
  hits for the concept). Preconditions for any import: author
  `specs/concepts/valuation.md` via the architectural-control loop; re-point via
  `/prescribe`; ACL for homonyms; threshold constants as `const` (no
  baseline/ratchet/allowlist). The substrate is **direction-setting work outside
  P0–P4** → needs an owning-EPIC citation or a roadmap amendment.

- **ops-reliability** — (a) carries three hard operational blockers: a
  **redis-topology collision** with the #1268/#1270 failure mode (phosphene
  assumes one redis and points sccache at the *state* port 6380), the **banned
  LXC IP class** (`192.168.1.150`), and a **cross-forge redeploy/SHA-fence
  split-brain**. On the parked rapid-intervention question: **the containment
  squad already exists** — `watchdog` (`maybe_escalate_kill`: N consecutive stuck
  + distinct-payload guard) + the wall-clock `reaper` (BudgetExhausted → Failed →
  kill), with the act-vs-defer line **correctly at the reversible container
  boundary**. The one gap: no fleet-wide / topology-keyed *spawn* breaker (the
  73%→10-40% collapse had no "halt all spawns of topology X" reflex) — the single
  place phosphene's `circuit_breaker.rs` earns a borrow. Risk: phosphene only
  *alerts* (poke→alert); agentry *acts* (kills) — (a) would regress containment
  from "acts" to "alerts."

- **strategy-skeptic** — steelmanned (c)-now: out of roadmap scope; the fleet is
  on fire (~73%→10-40%, never recovered post-#1270; the last ~15 commits are
  band-aids); cross-brief value is unproven while the per-brief reactive layer
  already works and is spawned (`orchestratord.rs:61`). "Directly liftable" is a
  sunk-cost trap. Importing a spec-less, InMemory-gated subsystem **lowers
  agentry's doctrine floor invisibly** — the one thing agentry exists to prevent.
  Native home = EXTEND `dreaming.md`/`lessons.md` (P3). Borrow math, never the
  shell; defer until >70% again.

### The three debates that moved the verdict

1. **Is the fusion engine liftable?** — resolved *against* the draft.
   rust-systems opened at "lift belief.rs + correlator.rs," data-substrate
   produced the smoking guns (`observations.clear()`; the cardinality/Poisson
   emptiness; the sub-second calibration), and rust-systems + code-quality-reuse
   conceded both files. Outcome: **only `ttf.rs::linear_regression` transfers** —
   one function, as a trend *primitive* inside a native estimator.

2. **(b) import vs (c) build-native** — collapsed. As the importable surface
   shrank to a single function, (b) and (c) became engineering-equivalent.
   Panel-lead label ruling: **(c) build-native, plus one borrowed function** —
   "import pieces" as the draft scoped it is dead.

3. **Is the statistical design sound?** — partly, with real bugs. data-substrate
   and feedback-epistemics converged: recurrence-ranking is theatre at this
   volume; **novelty is the primary signal**; statistics must be
   interval-not-point (Wilson/beta-binomial) with shrinkage-estimated
   reliability; and **the consumption seam, not the producer, is the
   bottleneck** — wire it first or every upstream stage is noise.

### Knowledge produced (the durable takeaways)

- **Operational plane ≠ intelligence plane.** Different observable (liveness vs
  outcome), different time-constant (~5 s reflex vs ~7 d learning). Valuation
  must live *outside* every producer (self-certification rule). phosphene is the
  operational/reflex plane; the substrate is the intelligence plane.
- **At fleet volume, novelty — not recurrence-ranking — carries the signal.**
  The signature space is near-empty; ranking-of-recurrences is theatre. Build a
  deterministic novelty near-neighbour flag over the corpus agentry already has.
- **Statistics here is interval-not-point.** Wilson/beta-binomial on rates;
  least-squares slope + R² (the one borrowed primitive) for trend;
  shrinkage-estimated reliability — not naive kσ, not two-point differences, not
  hand-set scalars.
- **The bottleneck is the consumption seam, not the producer.** Smart feedback =
  a *ranked prior into the next decision*; if the rank doesn't reach
  `captain_ground`, a richer producer is a strict regression (false-closure).
- **phosphene is good engineering but the wrong tool here.** Its value to agentry
  is operational (it is the control tower); at most one trend-fit function
  transfers. Reuse is not justified by code quality — only by fit.
- **The containment "squad" already exists** (watchdog + reaper); the act-vs-defer
  line sits at the reversible container boundary; the one real gap is a
  topology-keyed spawn breaker.

### Verdict

- **(a) New shell — rejected, unanimous (10/10 rank it last).**
- **(b)/(c) → (c) build-native, plus one borrowed function**
  (`ttf.rs::linear_regression`, `ttf.rs:775–818`).
- **Native build order:** (1) wire rank/decay into the `captain_ground`
  consumption seam *first*; (2) structured `Lesson` replacing prose; (3)
  deterministic novelty-flag over the existing Meilisearch corpus; (4)
  interval-based fleet-regression.

### Fixes required before any spec-first treatment

- Freeze `touched_cluster` into `BriefOutcome` at terminal time (INV-3).
- Small-support correction for (or removal of) the concentration axis.
- Perturbation-stable signature (do not argmax over findings).
- Interval estimators; novelty as the primary signal.
- Correct §3's factual claims (file sizes, skip-count, liftability, correlator).

### Scope gate

This is outside roadmap P0–P4 and the fleet's success rate is still ~10–40%
post-#1270. It needs either an owning-EPIC citation or a roadmap amendment; its
native home is an EXTEND of `dreaming.md`/`lessons.md` (P3 — #474/#698/#928),
gated behind restoring operational health. Do not let the phosphene question gate
fixing the consumption seam. phosphene stays the operational tower; agentry
borrows at most one trend-fit function and, separately, the idea of a
topology-keyed spawn circuit breaker.

---

## Roadmap placement (editorial — added in the 2026-05-30 docs/roadmap reorg)

This appendix was added when the design doc moved into `docs/roadmap/`; it
records the forward-references the original draft lacked (the draft located
itself only against the current roadmap's P3 and never cited its scheduled
home in the next roadmap). It does **not** alter any council finding above.

- **Current roadmap** (`current-the-agentry-way.md ## P3`): listed as
  deferred, P3-adjacent, explicitly NOT in the P0-P4 drain scope; it does
  not gate retirement.
- **Next roadmap** (`next-self-extending-fleet.md ## Fleet Intelligence
  Substrate (cross-cluster valuation spine)`): the scheduled home — a spine
  across B6 (atomic data set), N2 (structured `Lesson`), N5 (corpus +
  novelty index), N6 (consumption seam). The consumption-seam-first
  constraint is recorded there as a re-sequencing input against N6's
  "secondary / late-tail" rank.
- **Next-next roadmap** (`next-next-admiral-captain-hierarchy.md ## Fleet
  Intelligence Substrate (v3 placement)`): an **L1 derived index over
  `verdicts`** in the N5 authority model; feeds the B11 QoS scheduler
  (Layer 0); the measurement facet of Strand 4.
