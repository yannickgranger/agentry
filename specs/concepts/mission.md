# Mission

**Status:** ratified — RFC-captain-mission-and-valuation-seam (PR #1523, 2026-06-02).
**RFC:** `docs/rfc/RFC-captain-mission-and-valuation-seam.md`.

The bounded context that owns *the Captain's standing engagement with one
`target_repo`* — the objective(s) a Captain-instance reconstitutes at wake and
advances. A `Mission` is **per-(captain_instance, target_repo)**; cross-engagement
allocation is the Admiral's, not this context's.

Type ≠ store. `Mission` is a re-derived projection over a tiny durable intent
seed: `MissionIntent` is the only persisted surface; the re-derived
`MissionState` (a later slice) is recomputed at every wake and never persisted.

**Distinct from**: `intent` (the authoring-intent `TaskShape` + the `IntentIndexer`
past-brief corpus — retrospective/per-brief, whereas `Mission` is
prospective/standing; never name an objective source "intent"); `Lesson`
(`lessons.md`, the cross-brief failure pattern); `Verdict` (`outcome.md`, one
brief's terminal result).

#### The loop (#475 — not enforced by graph-specs)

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

## QnameGroundingOutcome

The rich outcome of grounding one `Cfdb` anchor qname against the SHA-pinned
cfdb snapshot during FRAME contract composition (`INV-mission-qname-grounding`).
Three outcomes, one per rung of the grounding ladder: the qname resolved
**exactly** and is kept untouched; the qname resolved as a **unique suffix**
and is canonicalized — the outcome carries the full canonical qname that
replaces the composed one; the qname **did not resolve or was ambiguous** and
the assertion downgrades to a `Behavior` anchor. Never a bare `bool`: the
canonicalized qname and the downgrade reason are what the mission trace event
carries, so a stalled objective's grounding history is readable from the
stream.

Distinct from `anchor_resolver.md ## AnchorResolution`, which is the
*intake-side, daemon-owned* verdict on a submitted brief's anchors
(resolve / `FactAbsent` reject / `ToolUnavailable` retry): grounding is
*composer-side and corrective* — it runs pre-submit and rewrites the contract
so intake's verdict never fires on a guessable defect. Both walk the same
snapshot; only intake's verdict is authoritative.

Maps to `pub enum QnameGroundingOutcome`.

#### Operational invariants (not enforced by graph-specs)

- **`INV-mission-contract`.** A WAKE that advances an objective MUST emit a
  brief whose `Contract` is non-empty and whose anchors are non-vacuous (per
  `brief_contract.md` vacuous-anchor rejection). A wake that ranks, selects,
  and dispatches but authors no anchored contract did the cheap 90% and
  skipped the irreducible 10% — recorded as a loop no-op, never as progress.
- **`INV-mission-anchor-surface-existence`.** FRAME selects each assertion's
  anchor family by **surface existence at the dispatch base SHA**, never by
  AC prose alone. `Cfdb` and `SpecConcept` anchors are valid ONLY for
  surface (a qname, a spec file + section) resolvable in the tree intake
  snapshots; surface the brief itself CREATEs takes `Behavior` anchors (or
  anchors on existing adjacent surface). Anchors resolve at the pre-mint
  gate against the base SHA, so a CREATE-scope advance framed on its own
  to-be-created qnames is rejected deterministically (`AnchorUnresolved`) —
  and because the mission brief ships before the child's intake verdict
  lands, every tick re-frames identically and the loop silently stalls on
  the objective (#1863: 4 of 6 assertions named artifacts the brief was to
  CREATE). The FRAME prompt MUST carry this selection rule to the
  composer. This invariant is the spec-layer promotion of the existing
  anchor-selection-by-surface rule ("anchoring on a qname the brief
  CREATEs is invalid").
- **`INV-mission-qname-grounding`.** FRAME grounds every `Cfdb` anchor
  qname **mechanically** against the same SHA-pinned cfdb snapshot that
  intake gate-6 re-executes, BEFORE submit — prompt wording alone is never
  the fence (per `brief_contract.md #### Grounded-fact accountability`: a
  plausible qname is surface-identical to a true one; only re-execution
  catches it). The grounding ladder per qname: an **exact** snapshot match
  is kept untouched; a **unique suffix** match (a module-path-less qname
  resolving to exactly one item) is canonicalized to the full qname; a
  **non-resolving or ambiguous** qname downgrades that assertion to a
  `Behavior` anchor (the same downgrade family
  `INV-mission-anchor-surface-existence` mandates for to-be-created
  surface). A composed contract whose `Cfdb` qname does not resolve in the
  base-SHA snapshot therefore never reaches submit unchanged. The
  exists-in-snapshot predicate is canonical with the intake resolver path
  (`anchor_resolver.md`) — composer-side grounding must not fork a second
  resolution semantics. This invariant mechanizes
  `INV-mission-anchor-surface-existence` on the composer side: #1917
  showed three consecutive `AnchorUnresolved` intake rejections of
  mission-advance children for one objective (module-path-less and
  nonexistent-crate qnames authored freehand), which combined with the
  ship-before-child-verdict gap (#1892) stalls the loop silently on every
  tick.
- **`INV-mission-valuation-reaches-select`.** The ranked valuation reaches the
  chooser and changes its pick. The chooser matches `MissionTier`
  **exhaustively** (compiler-enforced; a future tier compile-breaks it — the
  real fence is the type, not a cfdb rule) and ranks lexicographically by
  tier. The behavior guarantee: two `MissionState`s whose top candidates
  resolve to a *different* valuation produce a *different* chosen candidate
  (realized in slice B2 with `MissionTier` + the `select` chooser). The fuzzy
  `LessonStore` intra-tier prior is **non-decisive in v0 and deferred** — it
  is admitted only as an intra-tier tiebreak when it has a decisive role,
  never as a no-rank pass-through the deterministic key already prevents.
- **`INV-mission-provenance`.** A mission-loop DISPATCH MUST stamp the brief
  with the selected objective's `issue_number` — the join key the
  objective→brief→premise lineage resolves on (the brief already carries its
  dispatch premise by grounded-fact accountability). Provenance is that
  **join, not a field on the seed** (see the L2-binding paragraph under
  `## MissionIntent` and the lineage prose in the RFC); an objective whose
  dispatched briefs cannot be recovered by the join is an untraceable
  advance. The matching `arch-check.sh` step lands with the dispatch slice.
  **No derived state is written to `MissionIntent`/`MissionObjective`** —
  that is the `arch-ban-mission-intent-derived-fields` line, not this one.
- **`INV-mission-rejection-feedback`.** A mission-advance child brief rejected
  at the pre-mint intake gate MUST leave a durable, objective-keyed record the
  next ORIENT consumes (#1892, the structural fix for the
  ship-before-child-verdict stall named under
  `INV-mission-anchor-surface-existence`). The intake reject path records the
  rejection against the objective best-effort (the `issue_number` provenance
  join from `INV-mission-provenance`; a record-write failure never blocks the
  reject); an accepted child dispatch for the same objective resets the
  consecutive run. The ORIENT gather includes the rejection records in the
  caller-gathered snapshot, and the pure fold maps an objective at the stall
  threshold (consecutive identical rejections at a `const` in tool source,
  aligned with the three-strikes doctrine) to `Blocked` with the rejection
  cause visible on mission state — SELECT skips a stalled objective instead of
  re-framing it identically forever, and the stall is detectable from mission
  state alone (no log archaeology). The record type is
  `ObjectiveRejectionRecord` (draft `specs/drafts/objective_rejection_record.md`;
  promoted beside `## MissionState` by the realizing slice). Distinct from
  `BriefOutcome` (gated B6): an outcome rules on work that ran; an intake
  rejection means no work ever started.
- **Homonym ACL.** The valuation surface does not reuse phosphene names
  (`Watchdog` / `Signal` / `Classification` / `Mood`); the only sanctioned
  borrow is `ttf.rs::linear_regression`.

## MissionIntent

The **only durable surface** — the tiny seed `MissionState` is re-derived from.
A persisted set of `MissionObjective` pointers plus the SELECT override rationale
(the L3 continuity cursor, appended to the `save_state` handoff, #228). This is
**L2 reviewed intent**, not fleet-authored opinion: every objective cites a
derivation source, so the seed stays auditable and re-derivable. Per-`target_repo`;
no cross-repo auto-promotion.

The persisted `MissionIntent` carries **no** derived field — no `progress`, no
`in_flight`, no `candidate_space`. Derived state is recomputed on `MissionState`,
never frozen into the durable seed. Fenced by
`.cfdb/queries/arch-ban-mission-intent-derived-fields.cypher`.

**L2 artifact binding.** `MissionIntent` persists as `.agentry/mission.toml`
at the target repo root — the same reviewed per-repo surface as
`.agentry/profile.toml` (`profile.md`) and `.agentry/lessons.md`
(`lessons.md ## LessonStore`), so the L2 review gate is the target repo's own
PR flow, with authority outside any agent. The mission wake (ORIENT) **reads**
the artifact and never writes it: scope changes (objectives added / removed /
re-prioritized) are operator- or Captain-authored PRs against the artifact,
and the wake-to-wake continuity cursor rides L3 (`save_state`, #228), never
this file. A target repo without `.agentry/mission.toml` has **no standing
mission** — the wake is a clean logged no-op (no dispatch, success), not an
error. v0 is single-captain: the artifact is the one captain-instance's
intent; multi-captain sharding is cross-engagement allocation and belongs to
the Admiral, outside this context.

## MissionObjective

One objective pointer inside `MissionIntent`: a **forge-anchored pointer** (issue
number — the machine anchor the roadmap already cites), a `priority`, a `rationale`,
and the `derivation_source` it cites (a forge issue / roadmap reference / operator
directive). An objective is a pointer + justification, never a copy of the work —
the forge issue stays the authority for content and state.

## ObjectiveState

The **closed lifecycle enum** for an objective's **derived** status — computed at
ORIENT and held on the `MissionState` projection, **never persisted** on
`MissionIntent`/`MissionObjective`. The seed carries no derived field (above); the
forge issue state + `BriefOutcome`s are the authority this folds over. Consumed by
an exhaustive match so a new state compile-breaks every reader. Distinct from a
per-brief verdict (`outcome.md ## Verdict` — Shipped / Failed / …): a verdict is
one attempt's terminal result; `ObjectiveState` is the standing status of the *goal*
across many attempts (a goal holds one state while many briefs come and go beneath
it).

- `Pending` — in the intent, no brief dispatched yet.
- `Active` — at least one brief is in flight advancing it. A failed-then-retrying
  objective stays `Active`: "wip" and "debugging" are progress detail *inside*
  `Active`, never their own states.
- `Achieved` — a `Shipped` `BriefOutcome` whose contract anchors resolved (the same
  bar as `MissionState.progress`; never advances on dispatch). Set by the B6
  valuation feed; always `Pending` or `Active` in the P2 fold (empty outcome vector).
- `Blocked` — cannot proceed: an unmet `blocked by` dependency or an external
  blocker. Re-evaluated at each ORIENT. In P2, signalled by `dep_ready = false` on
  the corresponding `OffensiveCandidate`.
- `Escalated` — handed to the operator on the must-decide-human channel
  (`must_decide_human.md`); the loop does not auto-advance it.
- `Abandoned` — descoped by an explicit decision (a forge close-as-wontfix or an
  operator directive removing the objective from the seed); a derived terminal, read
  from the forge/seed, not a stored flag.

`#[non_exhaustive]` / retire-when'd like `MissionTier`.

Maps to `pub enum ObjectiveState`.

## OffensiveCandidate

A candidate in the offensive arm of `candidate_space`: `issue_ref` (forge issue
number, matching `MissionObjective.issue_number`), `dep_ready` (all `blocked by`
dependencies satisfied), `blast_radius` (the cfdb-resolved touched-cluster size
as a count), and `unblock_count` (the count of currently-open forge issues that
name this issue in their `blocked by` — how many resolving it unblocks; the
third component of the Tier-1 SELECT key, `## MissionTier`). `dep_ready`,
`blast_radius`, and `unblock_count` arrive **pre-computed** in the
caller-gathered snapshot and are copied onto the candidate by the ORIENT fold —
the cfdb cluster resolver and blocked-by parsing are out of scope here.

Whole on its own — the gated **defensive** candidate is a strictly additive sibling
field on `MissionState` (gated — B6), not a variant or shared base of this type.

Maps to `pub struct OffensiveCandidate`.

## MissionTier

The **closed valuation-tier enum**, consumed by an **exhaustive match** at SELECT
so a future tier compile-breaks the chooser — the type is the fence, not a cfdb
rule. Ranking is **lexicographic over tiers**; a fuzzy advisory is admitted only
as an intra-tier tiebreak, never across a tier.

- `Containment` — Tier 0. Fleet-regression interval breach. **Reserved-empty in
  v0** — no population path until the substrate lands (gated B6); the SELECT
  chooser matches it exhaustively but finds no candidates and falls through.
- `OffensiveObjective` — Tier 1. Operator/roadmap priority. Deterministic SELECT
  key `(objective_priority, dependency_readiness, unblock_count)`. The day-1
  ground floor; needs no `BriefOutcome`. `objective_priority` is joined from
  `MissionIntent.objectives` by `issue_ref == issue_number`; `dep_ready` and
  `unblock_count` are carried on `OffensiveCandidate`.

`#[non_exhaustive]` — a future variant added inside the crate compile-breaks every
in-crate exhaustive match, including the SELECT chooser. Gated Tier 2
(`DefensiveRemediation`) is out of B2 scope.

Maps to `pub enum MissionTier`.

## ObjectiveRejectionRecord

One child intake rejection, recorded against the objective the child was
advancing: `brief_id` (the rejected brief's id), `reason_kind` (the intake
reject reason kind, e.g. `AnchorUnresolved`), and `rejected_at` (the rejection
timestamp). Written best-effort by the
intake reject path when the rejected brief carries an objective join key (the
`issue_number` provenance the mission dispatcher stamps) — a write failure
never blocks or alters the reject itself. Records for an objective accumulate
consecutively; an accepted child dispatch for the same objective resets the
consecutive run (acceptance proves the frame moved past the rejection). The
consecutive-identical count derived from the run is the stall signal ORIENT
consumes: at the stall threshold (a `const` in tool source, aligned with the
three-strikes doctrine), the objective's derived `ObjectiveState` is `Blocked`
with the rejection cause visible in mission state — SELECT skips it and the
stall is readable from mission state alone, no log archaeology.

Distinct from the per-brief terminal `:state` record (`Failed { IntakeRejected
}` with `parent_brief_id`) — that is brief-keyed and answers "what happened to
this brief"; the rejection record is objective-keyed and answers "is this GOAL
stalled across many child briefs". Distinct from `BriefOutcome` (`outcome.md`,
gated B6) — an outcome is a verifier-tier ruling on work that ran; an intake
rejection means no work ever started.

Maps to `pub struct ObjectiveRejectionRecord`.

## MissionState

The **re-derived projection, never persisted.** Built by the pure `orient` fold
`(MissionIntent, caller-gathered snapshot) -> MissionState` — non-`async`, no
`ConnectionManager` (the `dreaming.md ## MetaCaptain synthesize_meta_brief`
shape) — computed at ORIENT on every wake. Four fields:

- `progress` — count of `Achieved` objectives. Advances only on a `Shipped`
  `BriefOutcome` whose contract anchors resolved — never on dispatch, closing
  the throughput-vanity path. In P2 (empty outcome vector) always `0`.
- `in_flight` — brief IDs currently in flight for this repo, read from the derived
  per-repo index `agentry:repo:{slug}:inflight` (sadd-on-spawn / srem-on-terminal,
  mirroring `projector:streams`). Untyped Redis access by the caller; the fold
  receives `Vec<BriefId>` and stores them directly.
- `candidate_space` — **offensive-only in v0** (`Vec<OffensiveCandidate>`). The
  defensive arm arrives with the substrate as an additive `#[serde(default)]
  defensive: Vec<…>` field (gated — B6), never a shared "common element" the
  offensive type depends on.
- `objective_states` — derived per-objective view: one `(issue_number,
  ObjectiveState)` pair per seed objective, in seed order. Not persisted — it is
  recomputed by the fold from the same snapshot that drives the other three fields.

`MissionState` consumes `Vec<BriefOutcome>` conceptually (in B6) but the P2 fold
takes an empty outcome vector; `progress` and `candidate_space` are computed from
forge + cfdb snapshot data alone. `BriefOutcome` is a materialised index hosted by
the N5/lessons tier (`outcome.md` / lessons memory), gated with the substrate (B6).

Maps to `pub struct MissionState`.
