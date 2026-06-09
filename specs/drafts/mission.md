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

## ObjectiveState

`(P2)` The **closed lifecycle enum** for an objective's **derived** status —
computed at ORIENT and held on the `MissionState` projection, **never
persisted** on `MissionIntent`/`MissionObjective`. The seed carries no derived
field (above); the forge issue state + `BriefOutcome`s are the authority this
folds over. Consumed by an exhaustive match so a new state compile-breaks every
reader. Distinct from a per-brief verdict (`outcome.md ## Verdict` —
Shipped / Failed / …): a verdict is one attempt's terminal result;
`ObjectiveState` is the standing status of the *goal* across many attempts (a
goal holds one state while many briefs come and go beneath it).

- `Pending` — in the intent, no brief dispatched yet.
- `Active` — at least one brief is in flight advancing it. A
  failed-then-retrying objective stays `Active`: "wip" and "debugging" are
  progress detail *inside* `Active`, never their own states.
- `Achieved` — a `Shipped` `BriefOutcome` whose contract anchors resolved
  (the same bar as `MissionState.progress`; never advances on dispatch).
- `Blocked` — cannot proceed: an unmet `blocked by` dependency or an external
  blocker. Re-evaluated at each ORIENT.
- `Escalated` — handed to the operator on the must-decide-human channel
  (`must_decide_human.md`); the loop does not auto-advance it.
- `Abandoned` — descoped by an explicit decision (a forge close-as-wontfix or
  an operator directive removing the objective from the seed); a derived
  terminal, read from the forge/seed, not a stored flag.

`#[non_exhaustive]` / retire-when'd like `MissionTier`.

Maps to `pub enum ObjectiveState`.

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

## MissionState

`(P2)` The **re-derived projection, never persisted.** Built by a pure fold
`(MissionIntent, Vec<BriefOutcome>, forge/cfdb snapshot) -> MissionState` —
non-`async`, no `ConnectionManager` (the `dreaming.md ## MetaCaptain`
`synthesize_meta_brief` shape) — computed at ORIENT on every wake. Three
fields:

- `progress` — from forge issue state + cfdb + `BriefOutcome` history. A
  net-new computation, **not** `captain_freshness` (which is a drift-probe
  over issue-body refs). **Advances only on a `Shipped` `BriefOutcome` whose
  contract anchors resolved — never on dispatch**, closing the
  throughput-vanity path where re-dispatching counts as progress.
- `in_flight` — read from the derived per-repo index
  `agentry:repo:{slug}:inflight` (sadd-on-spawn / srem-on-terminal, mirroring
  `projector:streams`). Untyped Redis access, no pub type — so per-repo
  in-flight needs **no** schema change to the FSM-critical `BriefStateRecord`.
- `candidate_space` — **offensive-only in v0** (`Vec<OffensiveCandidate>`).
  The defensive arm arrives with the substrate as an additive
  `#[serde(default)] defensive: Vec<…>` field (gated — B6), never a shared
  "common element" the offensive type depends on.

`MissionState` consumes `Vec<BriefOutcome>` but does not own it —
`BriefOutcome` is a materialized index hosted by the N5/lessons tier
(`outcome.md` / lessons memory), gated with the substrate (B6). In the P2
slice the fold takes an empty outcome vector; `progress`/`candidate_space`
are computed from forge + cfdb alone.

The projection also resolves each seed objective to its `ObjectiveState`
(above) from the same inputs (forge issue state + `BriefOutcome`s) — a derived
per-objective view, not a fourth persisted field and not a flag on the seed.

Maps to `pub struct MissionState`.

## OffensiveCandidate

`(P2)` A candidate in the offensive arm of `candidate_space`: `issue_ref`
(forge anchor), `dep_ready` (all `blocked by` dependencies satisfied), and
`blast_radius` (the cfdb-resolved touched-cluster size). Whole on its own —
the gated **defensive** candidate is a strictly additive sibling field on
`MissionState`, not a variant or shared base of this type.

Maps to `pub struct OffensiveCandidate`.

## MissionTier

`(P2)` The **closed valuation-tier enum**, consumed by an **exhaustive
match** at SELECT so a new tier compile-breaks the chooser. Ranking is
**lexicographic over tiers** — a deterministic primary key; a fuzzy advisory
is admitted only as an intra-tier tiebreak, never across a tier (a single
scalar "leverage" is unsound — it squashes a deterministic objective and a
fuzzy prior onto one axis where one silently dominates).

- `Containment` — Tier 0. A `fleet-regression` **interval** breach (lower
  confidence bound over threshold). Pre-empts all work; surfaced from the
  existing watchdog/reaper boundary, not new judgment. Empty in the normal
  case.
- `OffensiveObjective` — Tier 1. Operator/roadmap priority. Deterministic key
  `(objective_priority, dependency_readiness, unblock_count)` from forge +
  cfdb. The day-1 ground floor; needs no `BriefOutcome`.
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
- **`INV-mission-valuation-reaches-select`.** The ranked tier reaches the
  chooser: a behavior test in which two `MissionIntent`s with different tiers
  produce a *different* chosen candidate, landed in the same PR as
  `MissionTier` with a matching `arch-check.sh` step (the INV↔fence bijection
  rejects a decoration-only INV). Wiring the ranked `LessonStore` method is
  **stage-0**, not a late tail — feeding a richer producer into a no-rank
  pass-through would be an epistemic regression (false-closure).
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
