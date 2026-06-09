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
