# RFC — Captain Mission + the valuation seam

**Status: RATIFIED** (council 2026-06-02, PR #1523; council-reviewed). **Owning issues:** the P2 half (the
mission-driven loop) is owned by **#475** (in-agentry composer role); the
gated half (the valuation feed) is owned by next-roadmap **B6** and sits
behind the substrate's fleet-health gate. Without the #475 anchor this RFC
is direction-setting outside the active roadmap (`CLAUDE.md ## Active
roadmap`); with it, the P2 half is in-scope and the gated half is explicitly
deferred.

Proposes the concepts that make the Captain a mission-driven role: a
**`Mission`** the Captain reconstitutes at wake (split into a tiny durable
`MissionIntent` and a re-derived `MissionState`), a **`BriefOutcome`**
analytic record, and the **valuation seam** by which ranked priors reach the
Captain's choice of what to advance. Builds on the Fleet Intelligence
Substrate (`docs/roadmap/intelligence-substrate-design.md`) and the
Admiral/Captain hierarchy (`docs/roadmap/next-next-admiral-captain-hierarchy.md`).

## 1 — The gap

**The loop today is reactive and stateless.** The wake machinery exists
(`dreaming.md ## Trigger` → `meta_captain_dispatcher`) but runs one event →
one short session → end; "the listener itself holds no per-event state." The
standing objective lives in prose a human reads. A mission-driven loop
**reconstitutes its objective(s) at wake and advances them.**

**Valuation has no consumer at the choice point.** The substrate's output is
"a prior, not a fence" — it ranks; it does not decide. Its rank has nowhere
to land when the Captain chooses *which* work to advance.

**The defensive/offensive asymmetry — why the seam is non-trivial.** The
substrate's signature is defined on `Failed`/`ReworkNeeded` outcomes, so it
values only the **defensive** candidate space (where the fleet is hurting).
Un-attempted roadmap work has no failure signature, so the **offensive**
space is invisible to it and is valued by other axes (dependency-readiness,
roadmap priority). `Mission` is the only context holding both halves; the
cross-ranking across them is irreducible Captain judgment.

## 2 — Ownership map

| Surface | Owner | This RFC |
|---|---|---|
| One brief's terminal record | `outcome.md ## Verdict` | **REUSE** — `BriefOutcome`'s trigger + partial source |
| `BriefOutcome` analytic record | **N5 / lessons memory tier** (index family, alongside `IntentIndexer`) | **CREATE** as a *materialized L1 derived index*, hosted under that context |
| Priors at authoring | `captain_ground.md` + `lessons.md ## LessonStore` | **EXTEND** — add a *separate ranked query method* (leave `relevant_for`'s fenced signature intact) |
| Wake events | `dreaming.md ## Trigger` | **EXTEND** — additive `CaptainTick` variant + its own arm |
| Brief composition | `dreaming.md ## MetaCaptain` | **REUSE** the pure-composer spine; mission-advance does not fork it |
| Per-repo in-flight | brief state | **CREATE** a derived `repo→inflight` index (do **not** add `target_repo` to the hot-path `BriefStateRecord`) |
| HITL escalation | `must_decide_human.md` | **REUSE** (operator-only closed set; cross-engagement is the Admiral's, not this) |
| Fleet tiers | `next-next-…md ## Fleet hierarchy` | **CITE** — Mission is per-Captain-instance; cross-engagement is the Admiral's |
| **Standing engagement state** | — | **CREATE — `Mission`** (own `specs/concepts/mission.md`; not folded into officer-protocol B1) |
| **Cross-candidate ranking at choice-time** | — | **CREATE — the valuation seam** (closed-enum tiers, not a scalar) |

**Dropped from the prior draft:** the "EXTEND `Lesson` with `sig`+metrics"
row — `sig` is per-brief and belongs on `BriefOutcome`; putting it on the
cross-brief `Lesson` re-imports the per-brief grain `lessons.md` explicitly
separates. `Lesson` *consumes* `BriefOutcome`s; it does not carry their `sig`.

## 3 — `BriefOutcome` (gated with the substrate, B6)

A **materialized L1 derived index** — physically a cache keyed
`agentry:outcome:{brief_id}`, semantically re-derivable at any time from
`(verdicts + :state + :body + :trace)`. `verdicts` stays the authority; the
record is a rebuildable cache, **evictable** on the same trace-authoritative
TTL as the state stream (`brief_state_stream.md`) — never a second permanent
authority. Owned by the N5/lessons tier.

**Derivation — a multi-source fold keyed on the verdict.** The verdict gives
`brief_id`, `verdict`, `refusal_count`, `terminal_at`; `:state` gives the
typed `verdict_reason`; `:body` gives `submitted_at`/`topology`/`target_repo`;
`:trace` (XRANGE) gives `roles[]`/`findings[]`. **Reuse the existing
terminal-verdict `chain_trigger` tail** (the `IntentIndexer` emission path) as
a sibling consumer — do not stand up a third verdict-tailer.

**Signature + axes (council-corrected — load-bearing, not optional):**

- `sig` carries the **finding multiset** (sorted category list), **not** an
  `argmax` "dominant category" — a single Warn→Blocker flip must not change
  the signature. Derive any "dominant" *view* downstream where instability is
  harmless.
- `touched_cluster` is **frozen at fold time** (the cfdb resolver runs once
  and the cluster id is snapshotted into the record) — cfdb is mutable, so a
  lazily-resolved cluster would silently mutate an "immutable" record.
- Every rate is a **Wilson/beta-binomial interval**, never a point estimate
  or kσ (small-sample trap). `fleet-regression` fires on the interval lower
  bound.
- **Novelty is the primary signal, not recurrence** — at fleet
  failure-volume the signature space is near-empty (Poisson); recurrence-
  ranking ranks noise.

**Idempotency** is inherited from the upstream single-verdict guarantee
(`INV-outcome-verdict-per-brief-singularity`); the `SET NX
agentry:outcome:{brief_id}` is belt-and-suspenders against tailer-restart
replay, not a second terminal-write gate.

## 4 — `Mission` (P2; own `specs/concepts/mission.md`)

Type ≠ store. `Mission` is a **re-derived projection over a tiny durable
intent seed**, split structurally so the L5 "no durable opinion store" ban
has teeth:

- **`MissionIntent` (persisted, the only durable surface).** Objectives as
  **pointers + priority + rationale** — each objective **cites its derivation
  source** (a forge issue number / roadmap reference / operator directive),
  so it stays auditable and re-derivable, never a Claude-curated wish-list.
  Forge issue numbers are already the machine anchors (the roadmap cites them
  throughout) — no new slice-ID scheme. This is **L2** (reviewed intent), not
  fleet-authored opinion. Plus the SELECT override rationale, appended to the
  existing `save_state` handoff (#228), as the L3 continuity cursor.
- **`MissionState` (re-derived, never persisted).** Built by a **pure fold**
  `(MissionIntent, Vec<BriefOutcome>, forge/cfdb snapshot) -> MissionState`
  (non-`async`, no `ConnectionManager` — the `synthesize_meta_brief` shape),
  computed at ORIENT every wake:
  - `progress` — from forge issue state + cfdb + `BriefOutcome` history. Net-
    new computation (not `captain_freshness`, which is a drift-probe over
    issue-body refs). **Advances on a `Shipped` `BriefOutcome` whose contract
    anchors resolved — never on dispatch** (closes the throughput-vanity path).
  - `in_flight` — from the derived `agentry:repo:{slug}:inflight` index
    (sadd-on-spawn / srem-on-terminal, mirroring `projector:streams`), so
    per-repo in-flight needs no schema change to the FSM-critical
    `BriefStateRecord`.
  - `candidate_space` — **offensive-only in v0** (`Vec<OffensiveCandidate>` of
    `{issue_ref, dep_ready, blast_radius}`); the **defensive** arm is an
    additive `#[serde(default)] defensive: Vec<…>` field that arrives with the
    substrate. The offensive type is whole on its own; the gated half is
    strictly additive, never a shared "common element."

**Fence:** a cypher rule bans any `progress`/`in_flight`/`candidate_space`
field on the *persisted* `MissionIntent` type — derived state must not be
frozen into the durable seed.

**Distinct from** (written at birth to prevent a homonym split-brain):
`intent` (authoring-intent `TaskShape`, the `IntentIndexer` past-brief corpus,
the substrate signature — all retrospective/per-brief; `Mission` is
prospective/standing — do **not** name an objective source "intent"),
`Lesson` (cross-brief failure pattern), `Verdict` (terminal result). Per-
`target_repo`; no cross-repo auto-promotion.

## 5 — The valuation seam (closed-enum tiers, not a scalar)

A single scalar "leverage" is unsound: it squashes a deterministic objective
and a fuzzy prior onto one axis where one silently dominates — the failure
the substrate's own scope rule forbids. SELECT instead ranks by
**lexicographic tiers over a deterministic primary key; fuzzy is admitted
only as an intra-tier tiebreak, never across a tier**:

- **Tier 0 — Containment.** A `fleet-regression` **interval** breach (lower
  confidence bound over threshold). Pre-empts all work; the existing
  watchdog/reaper boundary surfaced to SELECT, not new judgment. Empty in the
  normal case.
- **Tier 1 — Offensive objective.** Operator/roadmap priority. Deterministic
  key `(objective_priority, dependency_readiness, unblock_count)` from forge +
  cfdb. The day-1 ground floor; needs no `BriefOutcome`.
- **Tier 2 — Defensive remediation** *(gated; arrives with the substrate)*.
  Deterministic key `(novelty, rate_lower_bound, trend_slope)` — novelty
  primary. Defensive candidates **annotate** the Tier-1 choice ("the cluster
  you're about to touch has a rising rate"); they earn an independent slot
  only when promoted to Tier 0 by an interval breach.
- **Fuzzy advisory** (the substrate's stage-8 annotation) breaks near-ties
  *within* a tier and renders as visible advice; it never crosses a tier.

Where candidates are genuinely incomparable (two ready Tier-1 clusters),
SELECT exposes the **Pareto frontier** to the Captain rather than collapsing
it with weights. The Captain decides on the frontier with a recorded
rationale — that is the irreducible judgment §1 names.

**`MissionTier` is a closed `pub enum`** (`#[non_exhaustive]`-retire-when'd
like `LessonKind`), consumed by an **exhaustive match** at SELECT so a new
tier compile-breaks the chooser. The tier is the fenceable load-bearing
decision; the optional scalar is an un-fenceable advisory and stays non-
decisive.

**Rank reaches `captain_ground`** via a **separate ranked query method** on
`LessonStore` (leaving `relevant_for`'s graph-specs-fenced signature and its
one-corpus contract intact) — wiring this is **stage-0**, not a late tail,
because a richer producer feeding the current no-rank `PriorLessonsRow`
pass-through is an epistemic regression (false-closure). The ranked method
fed by lessons today; enriched by the substrate when it lands.

**Fence:** `INV-mission-valuation-reaches-select` in `mission.md ## SELECT`,
enforced by a behavior test (two `MissionIntent`s with different tiers
produce a different chosen candidate), landed in the same PR with a matching
`arch-check.sh` step (the INV↔fence bijection rejects a decoration-only INV).

## 6 — The loop

```
WAKE     CaptainTick — a per-(captain_instance, target_repo) scheduler
         (routine_tick_scheduler shape) → its OWN arm → a brief into a NEW
         agentry-captain-mission-v0 topology (NOT agentry-self-dream-v0:
         operational forward-dispatch must not ride the offline/retrospective
         dreaming context). NOT fleet.idle (a dispatch cancels it).
ORIENT   read MissionIntent (L2); recompute MissionState (L1 pure fold):
         progress, in_flight, candidate_space
SELECT   rank the tiered candidate space; the Captain decides (judgment).
         In v0 the roadmap is a total order, so this is near-deterministic —
         "take the top open issue in the active cluster"; SELECT's judgment
         becomes load-bearing only with a partial order (multiple ready
         clusters) or once the defensive feed is live.
FRAME    author the brief's CONTRACT — every objective-advancing claim
         anchored per brief_contract.md ## AssertionAnchor; captain_ground
         ranked priors inform, anchors are mandatory.
DISPATCH an anchored mission-advance brief (Contract non-empty) — SELECT and
         authoring run in the spawned Captain session, never in the pure
         dispatcher composer.
OBSERVE  verifier tiers rule against the Captain's anchors; verdict →
         BriefOutcome.
LEARN    BriefOutcome → substrate axes / Lessons (gated).
PERSIST  advance the MissionIntent objectives cursor (L2 if scope changed) +
         save_state continuity (#228, L3). → sleep.
```

The daemon **schedules and seeds**; it never holds mission state or judgment.

**`INV-mission-contract`:** a WAKE that advances an objective MUST emit a
brief whose `Contract` is non-empty and whose anchors are non-vacuous (per
`brief_contract.md` vacuous-anchor rejection). A wake producing no anchored
contract advanced nothing — a loop no-op, recorded as such, never as
progress. *The trigger says when to wake; `Mission` says what the Captain is
for; the `Contract` is the proof it did its job — a wake that ranks, selects,
and dispatches but authors no anchored contract has done the cheap 90% and
skipped the irreducible 10%.*

## 7 — Sequencing

**P2 half (#475, not gated) — the deterministic offensive loop:**

- `MissionIntent` (objectives = forge-anchored pointers) + the `repo→inflight`
  index.
- `MissionState` pure fold (offensive `candidate_space`, `progress`,
  `in_flight`) — **no `BriefOutcome` in this slice.**
- `CaptainTick` + the `agentry-captain-mission-v0` topology + the deterministic
  next-un-blocked-slice picker.
- Contract authoring (`INV-mission-contract`) + the `captain_ground` ranked-
  query seam fed by lessons.

**Gated half (B6, behind the fleet-health gate, ~10–40% → >70%) — the
valuation feed:** `BriefOutcome` + the deterministic axes (novelty-first,
interval stats) + the cfdb cluster resolver + the per-step latency producer +
the defensive `candidate_space` arm + Tier 2. None of this is on the P2
critical path; the cluster resolver and latency producer ship *with* the
substrate, not before.

The offensive loop is honest on its own (Tier 1 alone is a complete loop);
Tier 2 lights up when the substrate is unlocked. The split is structural (an
additive gated field), not just a sequencing paragraph.

## 8 — Relation to existing work

- **#475** in-agentry composer role — owns the P2 half (`Mission` is the
  standing state the composer reconstitutes at wake). **#612** Commandant —
  the persistence the loop assumes. **#692** ops-dispatcher — the wake/dispatch
  precursor (B11 extends it).
- **B6** (`BriefOutcome`) owns the gated half; **N2** consumes structured
  lessons; **N5** hosts the corpus + novelty index; **N6** is the read surface.
- **B1** officer-protocol (Captain as a role) and the **Admiral** tier
  (cross-engagement allocation, above `Mission`).

## 9 — Open questions

- The **tier order** (§5) is to ratify, not a formula to calibrate — there is
  no scalar currency to validate against data.
- The `captain_ground` rank seam: a **separate ranked method** (chosen here,
  lower-risk) vs updating `relevant_for`'s fenced signature in-place. Confirm
  the method shape at the slice spec.
- v0 SELECT is near-deterministic against a total-ordered roadmap; revisit
  when the candidate space becomes a genuine partial order.

## 10 — Fences this RFC commits to

- `MissionIntent` persisted type carries **no** derived field
  (`progress`/`in_flight`/`candidate_space`) — cypher ban.
- `INV-mission-valuation-reaches-select` — behavior test + `arch-check.sh`
  step + INV↔fence bijection row, same PR as the type.
- `INV-mission-contract` — a no-anchored-contract wake is a recorded no-op.
- Homonym ACL: the valuation surface does **not** reuse phosphene names
  (`Watchdog`/`Signal`/`Classification`/`Mood`); the only sanctioned borrow is
  `ttf.rs::linear_regression`.

## Sources

- `docs/roadmap/intelligence-substrate-design.md`,
  `docs/roadmap/next-next-admiral-captain-hierarchy.md`,
  `docs/roadmap/next-self-extending-fleet.md`,
  `docs/roadmap/current-the-agentry-way.md`.
- `specs/concepts/`: `outcome.md`, `lessons.md`, `captain_ground.md`,
  `captain_freshness.md`, `dreaming.md`, `brief_state_stream.md`,
  `brief_contract.md`, `must_decide_human.md`, `captain_cli.md`.
