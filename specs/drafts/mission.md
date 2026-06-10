---
status: draft
code_landing_pr: null
council: ratified 2026-06-02 (RFC-captain-mission-and-valuation-seam, PR #1523); transcribed to spec 2026-06-04
rfc: docs/rfc/RFC-captain-mission-and-valuation-seam.md
---

# Mission

The bounded context that owns *the Captain's standing engagement with one
`target_repo`* — the objective(s) a Captain-instance reconstitutes at wake
and advances, and the valuation seam by which ranked priors reach the
Captain's choice of *what* to advance. A `Mission` is **per-(captain_instance,
target_repo)**; cross-engagement allocation is the Admiral's, not this
context's (`next-next-admiral-captain-hierarchy.md ## Fleet hierarchy`).

Type ≠ store. `Mission` is a **re-derived projection over a tiny durable
intent seed**, split structurally so the "no durable opinion store" ban has
teeth: `MissionIntent` is the only persisted surface; `MissionState` is
recomputed at every wake by a pure fold and never persisted.

**Distinct from** (written at birth to prevent a homonym split-brain):
`intent` — authoring-intent `TaskShape` + the `IntentIndexer` past-brief
corpus + the substrate signature, all *retrospective/per-brief*, whereas
`Mission` is *prospective/standing* (never name an objective source
"intent"); `Lesson` (`lessons.md`) — the cross-brief failure pattern;
`Verdict` (`outcome.md`) — one brief's terminal result. `Mission` consumes
`BriefOutcome`s; it does not carry their per-brief grain.

Builds on RFC-captain-mission-and-valuation-seam (PR #1523, ratified) and
the Fleet Intelligence Substrate (`docs/roadmap/intelligence-substrate-design.md`).
The **P2 half** (the deterministic offensive loop) is owned by **#475** and
is in active-roadmap scope; the **gated half** (the `BriefOutcome` valuation
feed, Tier 2 defensive) is owned by next-roadmap **B6** and sits behind the
substrate's fleet-health gate. Concepts below are tagged `(P2)` or
`(gated — B6)` accordingly; only `(P2)` concepts promote into
`specs/concepts/` on the first implementing PRs.

> `MissionIntent` and `MissionObjective` are **already promoted** to
> `specs/concepts/mission.md` (slice S1, `brf_work_1597_s1_mission_durable_seed`)
> — the persisted seed. Per that doc the seed carries **no derived field**, and
> a `MissionObjective` is a *pointer + justification* (`issue_number`,
> `priority`, `rationale`, `derivation_source`) — "the forge issue stays the
> authority for content and state" — fenced by
> `arch-ban-mission-intent-derived-fields.cypher`. The concepts below are the
> **re-derived projection** over that seed; **none of them is persisted onto
> it.** (Do not re-define the seed types here — they are canonical in concepts.)
>
> `ObjectiveState`, `OffensiveCandidate`, and `MissionState` are **also promoted**
> to `specs/concepts/mission.md` (slice B1, `brf_work_1726_mission_orient_fold_v1`)
> alongside their implementing pub types. They are not re-defined here.
>
> `MissionTier` (Tier 0 + Tier 1) is **also promoted** to `specs/concepts/mission.md`
> (slice B2, `brf_work_1727_mission_select_chooser_v1`) alongside the `pub enum`
> and the `select` chooser. It is not re-defined here.
>
> `## The loop` and `## Operational invariants` are **also promoted** to
> `specs/concepts/mission.md` as prose H4 sections (Captain transcript precursor
> to the FRAME/DISPATCH slices — prose carries no pub-type coupling, so it
> pre-lands gate-green). The canonical text now lives there; the copies below
> are historical draft context only.

## Provenance

`(P2)` *(Traceability — a join over already-recorded data, NOT a new persisted
field.)* The objective→brief→premise lineage is **derived, never stored on the
seed**: a brief already carries its dispatch premise (the Captain's grounding
hypothesis — `brief_contract.md #### Grounded-fact accountability`) and its
target issue, and a `MissionObjective` already carries its `issue_number`. So
the lineage is a **join** — the briefs dispatched for an objective's issue,
each read with its premise — not a `lineage` field frozen onto the seed (that
would put derived state on `MissionObjective`, the violation
`arch-ban-mission-intent-derived-fields` forbids). This makes the **blast
radius of a false hypothesis queryable**: when a premise is later found false,
the set of briefs that shared it is that join, filtered by premise. Nothing new
is persisted — provenance is *embedded* in what the briefs and the seed already
record (`INV-mission-provenance` only guarantees the join key is stamped).

**Premise-falsification recovery (deferred — named, not built).** When a
shipped chain is later found to rest on a false premise, recovery is
**provenance + `git revert` + a must-decide-human decision** — explicitly NOT
a bespoke transaction / savepoint engine. The repo's merge history *is* the
transaction log and the rollback mechanism; a parallel ACID layer would
re-implement git and fight already-deployed state (a reverted brief that
already redeployed needs a redeploy-to-prior-SHA, not a commit revert).
Unwinding N merged briefs is rare and high-stakes — the verifier tiers catch
wrong *code* pre-merge, so only an *architecturally* wrong premise ships green
— so it is a human-gated recovery *informed by* the lineage query, never an
automated rollback. This section reserves the concept; the lineage it needs is
the join above (no new store), and the recovery machinery is out of #475 scope.

## MissionTier

`(P2)` The **closed valuation-tier enum**, consumed by an **exhaustive
match** at SELECT so a new tier compile-breaks the chooser. Ranking is
**lexicographic over tiers** — a deterministic primary key; a fuzzy advisory
is admitted only as an intra-tier tiebreak, never across a tier (a single
scalar "leverage" is unsound — it squashes a deterministic objective and a
fuzzy prior onto one axis where one silently dominates).

- `Containment` — Tier 0. A `fleet-regression` **interval** breach (lower
  confidence bound over threshold). Pre-empts all work; surfaced from the
  fleet-health regression surface, not new judgment. Empty in the normal case.
  **No v0 population path** — the existing watchdog/reaper boundary is per-agent
  *stuck*-detection, not a fleet-health regression tracker; the regression
  interval lands with the substrate (gated — B6). So in the deterministic v0
  loop Tier 0 is a **reserved, structurally-present-but-empty** variant: the
  SELECT chooser matches it exhaustively (a future tier compile-breaks the
  chooser) but ranks only the Tier-1 offensive `candidate_space`. Do NOT invent
  a v0 Containment signal source.
- `OffensiveObjective` — Tier 1. Operator/roadmap priority. Deterministic key
  `(objective_priority, dependency_readiness, unblock_count)` from forge +
  cfdb. The day-1 ground floor; needs no `BriefOutcome`. The key's components:
  `objective_priority` = `MissionObjective.priority` (joined from the seed by
  `OffensiveCandidate.issue_ref == MissionObjective.issue_number`);
  `dependency_readiness` = `OffensiveCandidate.dep_ready`; `unblock_count` = the
  count of currently-open forge issues that name this issue in their `blocked
  by` (how many issues resolving this one unblocks) — pre-computed in the
  caller-gathered snapshot from the forge dependency graph, carried on
  `OffensiveCandidate` like `dep_ready`/`blast_radius`, never derived in the
  pure fold.
- `DefensiveRemediation` — Tier 2 `(gated — B6)`. Deterministic key
  `(novelty, rate_lower_bound, trend_slope)`, novelty primary. Defensive
  candidates **annotate** the Tier-1 choice; they earn an independent slot
  only when promoted to Tier 0 by an interval breach.

The tier is the fenceable load-bearing decision; the optional fuzzy scalar is
an un-fenceable advisory and stays non-decisive. `#[non_exhaustive]` /
retire-when'd like `LessonKind`.

Maps to `pub enum MissionTier`.

## The loop (not enforced by graph-specs)

The mission-driven loop, per RFC §6. The daemon **schedules and seeds**; it
never holds mission state or judgment.

```
WAKE     CaptainTick — a per-(captain_instance, target_repo) scheduler
         (routine_tick_scheduler shape) → its OWN arm → a brief into a NEW
         agentry-captain-mission-v0 topology. NOT agentry-self-dream-v0
         (forward operational dispatch must not ride the offline/retrospective
         dreaming context); NOT fleet.idle (a dispatch cancels it).
ORIENT   read MissionIntent (L2); recompute MissionState (pure fold):
         progress, in_flight, candidate_space.
SELECT   rank the tiered candidate space; the Captain decides on the Pareto
         frontier with a recorded rationale (the irreducible judgment). In v0
         the roadmap is a total order, so SELECT is near-deterministic —
         "take the top open issue in the active cluster".
FRAME    author the brief's Contract — every objective-advancing claim
         anchored per brief_contract.md ## AssertionAnchor; captain_ground
         ranked priors inform, anchors are mandatory.
DISPATCH an anchored mission-advance brief (Contract non-empty). SELECT and
         authoring run in the spawned Captain session, never in the pure
         dispatcher composer (which stays the reused synthesize_meta_brief spine).
OBSERVE  verifier tiers rule against the Captain's anchors; verdict → BriefOutcome.
LEARN    BriefOutcome → substrate axes / Lessons (gated — B6).
PERSIST  advance the MissionIntent objectives cursor (L2 if scope changed) +
         save_state continuity (#228, L3). → sleep.
```

**Cross-context EXTENDs** (owned elsewhere, cited here): the `CaptainTick`
wake is an additive variant on `dreaming.md ## Trigger` with its own
dispatcher arm; brief composition REUSEs the `dreaming.md ## MetaCaptain`
pure-composer spine (mission-advance does not fork it); the `captain_ground`
priors reach SELECT via a **separate ranked query method** on `LessonStore`,
leaving `relevant_for`'s graph-specs-fenced signature intact.

## Operational invariants (not enforced by graph-specs)

- **`INV-mission-contract`.** A WAKE that advances an objective MUST emit a
  brief whose `Contract` is non-empty and whose anchors are non-vacuous (per
  `brief_contract.md` vacuous-anchor rejection). A wake that ranks, selects,
  and dispatches but authors no anchored contract did the cheap 90% and
  skipped the irreducible 10% — recorded as a loop no-op, never as progress.
- **`INV-mission-valuation-reaches-select`.** The ranked valuation reaches the
  chooser and changes its pick. The chooser matches `MissionTier`
  **exhaustively** (compiler-enforced; a future tier compile-breaks it — the
  real fence is the type, not a cfdb rule) and ranks lexicographically by tier.
  The behavior test: two `MissionState`s whose top candidates resolve to a
  *different* valuation produce a *different* chosen candidate. **In the v0
  deterministic loop Tier 0 has no population path** (`## MissionTier`), so the
  v0 test exercises the **Tier-1 deterministic key** — two states whose top
  Tier-1 candidate differs by `(objective_priority, dep_ready, unblock_count)`
  pick differently; the ranked valuation reaching and flipping the pick is the
  guarantee, landed in the same PR as `MissionTier`. The fuzzy `LessonStore`
  intra-tier prior is **non-decisive in v0 and deferred** — it is admitted only
  as an intra-tier tiebreak when it has a decisive role, never as a no-rank
  pass-through the deterministic key already prevents (false-closure).
- **`INV-mission-provenance`.** A mission-loop DISPATCH MUST stamp the brief
  with the selected objective's `issue_number` — the join key the
  objective→brief→premise lineage resolves on (the brief already carries its
  dispatch premise by grounded-fact accountability). Provenance is that **join,
  not a field on the seed** (## Provenance); an objective whose dispatched
  briefs cannot be recovered by the join is an untraceable advance. The matching
  `arch-check.sh` step lands with the dispatch slice. **No derived state is
  written to `MissionIntent`/`MissionObjective`** — that is the
  `arch-ban-mission-intent-derived-fields` line, not this one.
- **Homonym ACL.** The valuation surface does not reuse phosphene names
  (`Watchdog` / `Signal` / `Classification` / `Mood`); the only sanctioned
  borrow is `ttf.rs::linear_regression`.

## Sequencing (not enforced by graph-specs)

**P2 half (#475, not gated) — the deterministic offensive loop.** Promotes
`MissionIntent`, `MissionObjective`, `ObjectiveState`, `MissionState`
(offensive `candidate_space`, `progress`, `in_flight`), `OffensiveCandidate`,
`MissionTier` (Tier 0 + Tier 1) into `specs/concepts/` (`MissionIntent` /
`MissionObjective` already promoted, S1), with the derived `ObjectiveState`
view + the `Provenance` join (issue-number join key per dispatched brief, no
seed field), the `CaptainTick` trigger + `agentry-captain-mission-v0` topology
+ the
deterministic next-un-blocked-slice picker + Contract authoring. **No
`BriefOutcome` in this half** — the fold takes an empty outcome vector.

**Gated half (B6, behind the fleet-health gate) — the valuation feed.**
`BriefOutcome` (owned by the N5/lessons tier) + the deterministic axes
(novelty-first, Wilson/beta-binomial intervals) + the cfdb cluster resolver +
the defensive `candidate_space` arm + Tier 2. None of this is on the P2
critical path; the offensive loop (Tier 1 alone) is a complete, honest loop.
The split is structural (an additive gated field), not a sequencing paragraph.

## Sources

- `docs/rfc/RFC-captain-mission-and-valuation-seam.md` (ratified, PR #1523).
- `docs/roadmap/intelligence-substrate-design.md`,
  `docs/roadmap/next-next-admiral-captain-hierarchy.md`,
  `docs/roadmap/next-self-extending-fleet.md`,
  `docs/roadmap/current-the-agentry-way.md`.
- `specs/concepts/`: `outcome.md`, `lessons.md`, `captain_ground.md`,
  `captain_freshness.md`, `dreaming.md`, `brief_state_stream.md`,
  `brief_contract.md`, `must_decide_human.md`, `captain_cli.md`.
