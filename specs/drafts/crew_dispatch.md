---
status: draft
code_landing_pr: null
promote_into: specs/concepts/dreaming.md
promote_as: "### Crew dispatch (RoutineTick) (under ## DiagnosticCrew, after ### OpsDispatcher) — hard-coupled to its backing pub type, landed in the same PR"
realizes: "#606 (first crew brief, cfdb-sweeper) and the P3 RoutineTick crew-scheduler track; governing split mandate dreaming.md ## DiagnosticCrew #### A Trigger variant gets its own arm once it gains crew"
---

The RoutineTick dream-crew dispatch concept. Deferred — **unbuilt** as of
the #1594 homonym split: `meta_captain_dispatcher` routes `RoutineTick`
through the shared empty-crew arm (no crew session is spawned yet), and the
crew scheduler below (selection, three-strikes, per-member dispatch) has no
backing code. It is staged here rather than in `specs/concepts/dreaming.md`
because a `specs/concepts/` concept heading is two-way-coupled to a backing
`pub` type (`specs/dialect.md`); this concept's type lands with the first
crew brief (#606) / the P3 crew-scheduler slice, which `git mv`s this draft
into `dreaming.md ## DiagnosticCrew` in the same PR.

It was extracted from `### OpsDispatcher` by #1594: `OpsDispatcher` owns the
`FleetIdle → operational backlog brief` path only; this concept owns the
`RoutineTick → diagnostic crew fan-out` path. The two were a homonym under a
single `### OpsDispatcher` heading. They are distinct: ops-dispatcher drains
the operational backlog one coder brief at a time; crew dispatch fans the
diagnostic crew out.

## Crew dispatch (RoutineTick)

When `RoutineTick` gains crew (its own arm per *A Trigger variant gets its
own arm once it gains crew*), the dispatcher schedules the registered
diagnostic crew members under a fairness + circuit-breaker policy rather
than dispatching all unconditionally.

**Selection.** Members are ordered oldest-first by time-since-last-run,
capped at `AGENTRY_DREAMING__IDLE_MAX_CREW` members per tick (default 3).
Per-member last-run timestamps are persisted at
`agentry:dreaming:crew:<member-name>:last_run` (RFC 3339 UTC); a member with
no recorded timestamp is treated as never-run (highest priority).

**Three-strikes.** If a crew member's last three dispatches all terminated
as `VerdictKind::Failed`, the scheduler skips that member for the current
tick and emits a WARN to `agentry:dreaming:dispatcher:log`. Failure count
derives from `LessonKind::RepeatedFailure` entries attributed to the member
within `AGENTRY_DREAMING__STRIKES_WINDOW` (default 7 days); the cap resets on
the member's next terminal `Shipped` verdict.

### Per-trigger crew dispatch — one brief per member

When a non-`BriefFailed` trigger gains crew, the dispatcher composes and
XADDs **one `Brief` per registered crew member** for that trigger, each
targeting its own single-role topology (`agentry-self-dream-<member>-v0`).
One `RoutineTick` event produces N `agentry:briefs` entries —
`cfdb-sweeper`, `graph-specs-checker`, `split-brain-hunter`, and
`clean-arch-auditor` each dispatch independently. `BriefFailed` keeps its
existing single-topology model (`agentry-self-dream-v0`): the post-mortem
crew runs as one unit against one failed brief. Each crew brief is
composed by a pure non-`async`, no-`ConnectionManager` function (see
`dreaming.md ## MetaCaptain` Brief Composition Boundary); the function
decomposition (one composer per member, or one shared composer taking the
role) is an implementation choice, not a contract. **WHY:** each crew member
is an independent diagnostic aggregate — no cross-member invariant, no shared
state. A topology is a fixed role graph run by one session with one
`max_retries` (`agentry-self-dream-v0` ships `max_retries: 0`), so
co-locating crew in one shared sweep topology puts them in a single
failure domain where one member's panic blocks every later member.
Separate single-role topologies give each member its own session,
failure domain, and retry budget — a `cfdb-sweeper` crash cannot gate a
`graph-specs-checker` run.
Fence: `scripts/arch-check.sh` seed-shape check, landing with the first
crew brief (#606) — each `agentry-self-dream-<member>-v0.json` declares
exactly one role with `terminal_role` = itself and `message_graph: []`.

### Partial-failure isolation

The dispatcher XADDs each crew member's brief independently and does not
await any member's outcome before composing the next. A failed XADD is
logged at WARN and MUST NOT abort the loop over the roster; partial
dispatch is acceptable — the next tick re-runs all registered members.
**WHY:** aborting the arm on the first XADD failure makes one member's
dispatch depend on the previous member's success, so a transient Redis
error would drop the whole tick's crew. Isolation is structural
(separate brief lifetimes), not a try/catch inside a shared topology
node.
Fence: unit test, landing with the first crew brief (#606) — an injected
XADD failure on one roster member leaves the remaining members
dispatched in the same tick window.

### Crew-member Lesson attribution

Every `lessons::Lesson` a crew member emits MUST be attributable to the
emitting crew role: `LessonKind` is not a unique source key — two members
can share a kind (`cfdb-sweeper` and `graph-specs-checker` both emit
`LessonKind::DriftFromSpec`). Because each member dispatches as its own
brief (one brief per member, above), the dispatching brief identifies the
member. **WHY:** lessons are read by `captain ground` at planning time
and by the `fence-proposer`; a `SplitBrain` lesson must trace to
`split-brain-hunter`, not an anonymous sweep. The Dreaming context
declares the attribution *requirement*; the *mechanism* — carrying the
role on the `Lesson` directly versus deriving it from the lesson's brief
— is owned by the `Lessons` context (`lessons.md`) and settled by the
first crew-member brief. Dreaming does not dictate `Lesson`'s internal
shape.
Fence: deferred to the Lessons context — lands with the attribution
mechanism (a cfdb rule or unit test that every crew Lesson write carries
its role), authored where `Lesson` is owned, not here.
