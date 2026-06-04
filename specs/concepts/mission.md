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

## MissionObjective

One objective pointer inside `MissionIntent`: a **forge-anchored pointer** (issue
number — the machine anchor the roadmap already cites), a `priority`, a `rationale`,
and the `derivation_source` it cites (a forge issue / roadmap reference / operator
directive). An objective is a pointer + justification, never a copy of the work —
the forge issue stays the authority for content and state.
