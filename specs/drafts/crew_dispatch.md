---
status: draft
code_landing_pr: null
promote_into: specs/concepts/dreaming.md
promote_as: "## CrewDispatch (under ## DiagnosticCrew, after ### OpsDispatcher — as a sub-H2 via H3 nesting) — hard-coupled to its backing pub type `CrewDispatch`, landed in the same PR. NOTE: strip ## Per-member specifications and ## Open council questions headings before git mv; they have no backing pub types."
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

## CrewDispatch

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

## Per-member specifications

Each crew member below owns one signal class. The specification covers:
trigger, input, stopping criterion, output (`LessonKind` emitted + body
shape), and open questions. Implementation details (file paths, exact
CLI flags) belong to the coder; the spec names intent and boundaries.

### cfdb-sweeper

**Trigger:** `RoutineTick`.
**Signal class:** structural drift — qnames present in the codebase that
`specs/concepts/` does not cover, or spec-covered qnames that changed
kind without a corresponding spec update.

**Input:**
1. A fresh `cfdb extract` run against the agentry workspace (the same
   extraction the pre-dispatch `archaeologist-claude-agentry` uses for
   per-brief discovery, but here run against `HEAD` of the target repo
   rather than a brief's base SHA).
2. The prior cfdb snapshot stored at `agentry:cfdb:snapshots:<prev-sha>`.
   "Prior" means: the most recent snapshot whose SHA differs from `HEAD`.

**Diff logic:** the sweeper compares fresh extract vs. prior snapshot to
isolate **new drift** — qnames present in the fresh extract that were
absent or differently-kinded in the prior snapshot AND that lack a
matching H2 heading in `specs/concepts/`. It does NOT re-emit lessons for
drift the prior snapshot already flagged; re-emitting produces duplicate
`DriftFromSpec` lessons that corrupt `LessonStore::relevant_for` results.
After diffing, the sweeper persists the fresh extract as
`agentry:cfdb:snapshots:<head-sha>` (the new "prior" for the next tick).

**Stopping criterion:** one pass over the diff is the entire job. The
sweeper does not loop or retry. If the extract fails (cfdb binary
missing, workspace unreadable), the brief terminates `Failed`; the
three-strikes circuit-breaker governs re-dispatch.

**Output:** zero or more `Lesson` records with:
- `kind: LessonKind::DriftFromSpec`
- `summary`: `"cfdb-sweeper: <qname> (<kind>) has no spec coverage"` (≤120 chars).
- `evidence: vec![]` — sweep-origin lessons permit empty evidence
  (`lessons.md ## Lesson` — "sweep-origin lessons permit empty evidence
  because the pattern is derived from workspace state rather than from
  prior briefs").
- `proposed_fence: None` — fence proposal is the `fence-proposer`'s job,
  not the sweeper's.

**Distinct from `graph-specs-checker`:** the sweeper detects structural
drift at the qname level (cfdb → code facts). The checker detects
prose-level divergence (graph-specs → spec↔code heading equivalence).
Both emit `LessonKind::DriftFromSpec`; attribution via brief identifies
which surface the drift came from.

**Diff baseline: per-SHA keys with TTL (council-resolved, option b).**
Snapshots are stored at `agentry:cfdb:snapshots:<sha>` with a 30-day TTL.
"Prior" means: the most recent persisted SHA key older than HEAD. SHA
provenance is intact — a `DriftFromSpec` lesson can be correlated with the
commit that introduced the drift. A single `latest` key (option a) was
rejected: it loses provenance and a crash between extract-and-persist
produces a silent re-emit or gap on the next tick. The TTL bounds the Redis
keyspace without requiring explicit GC.

### graph-specs-checker

**Trigger:** `RoutineTick`.
**Signal class:** spec↔code heading equivalence — `graph-specs check`
violations that survive CI (i.e. exist on `HEAD` of the deployed branch).

**Input:** the agentry workspace at `HEAD`. Runs
`graph-specs check --specs specs/concepts/ --code . --format ndjson`;
reads the structured output.

**Stopping criterion:** one `graph-specs check` pass. Non-zero exit with
parse-able ndjson violations → emit lessons. Zero violations → emit
nothing, brief ships `Shipped` with empty lesson set (a clean bill is a
valid outcome).

**Output:** one `Lesson` per violation cluster (grouped by owning H1
bounded context to avoid lesson explosion on multi-violation sprints):
- `kind: LessonKind::DriftFromSpec`
- `summary`: `"graph-specs: <N> violations in <H1> context"` (≤120 chars).
- `evidence: vec![]` — sweep-origin.
- `proposed_fence: None`.

**Distinct from `cfdb-sweeper`:** checker uses the graph-specs heading
ladder (H1 → H2 → pub type equivalence); sweeper uses the cfdb structural
extract (qname → kind → spec coverage). The checker catches prose-level
divergence; the sweeper catches structural-level drift. A qname can be
cfdb-covered but graph-specs-violating (type renamed without spec rename);
a qname can be graph-specs-clean but cfdb-drift-flagged (new pub type not
yet in the prior snapshot).

### split-brain-hunter

**Trigger:** `RoutineTick`.
**Signal class:** split-brain duplication — two bounded contexts defining
the same concept (overlapping const tables, dual resolution points, alias
map divergence).

**Input:** the agentry workspace at `HEAD`. Runs `audit-split-brain`
(source: `~/workspaces/quality-architecture/`).

**Output:** one `Lesson` per detected split-brain pair:
- `kind: LessonKind::SplitBrain`
- `summary`: `"split-brain: <concept> defined in both <contextA> and <contextB>"` (≤120 chars).
- `evidence: vec![]` — sweep-origin.
- `proposed_fence: None` — fence proposal deferred to `fence-proposer`.

### clean-arch-auditor

**Trigger:** `RoutineTick`.
**Signal class:** crate-level architecture debt — per `audit-crate` findings.
**Rotation:** audits one crate per tick (oldest-last-audited first, persisted
at `agentry:dreaming:crew:clean-arch-auditor:last-crate`). Does not audit all
crates per tick — the full workspace audit would saturate one tick's wall-clock
budget and starve other crew members.

**Input:** one crate from the agentry workspace at `HEAD`, selected by the
rotation policy. Runs `audit-crate -p <crate>`.

**Output:** one `Lesson` per finding that exceeds the boy-scout threshold:
- `kind: LessonKind::BoyScoutDebt`
- `summary`: `"clean-arch: <crate> — <finding headline>"` (≤120 chars).
- `evidence: vec![]` — sweep-origin.
- `proposed_fence: None`.

### crystallizing-drift-hunter

**Trigger:** `RoutineTick`.
**Signal class:** fence-emission attenuations — Warn-severity fence rules,
baseline/ceiling files, deferral language in code comments or PR bodies.

**Input:** static scan over `crates/**/src/**/*.rs`, `.toml`, `.json`,
and forge issue bodies matching the attenuation heuristics defined in
`specs/concepts/dreaming.md ## DiagnosticCrew` (Severity Warn on a
fence-emission rule, `ratchet later`, `Slice N tightens`, `demoted until`,
baseline/allowlist/ceiling files populated or empty).

**Output:** one `Lesson` per finding:
- `kind: LessonKind::CrystallizingDrift`
- `summary`: `"cryst-drift: <file:line> — <attenuation pattern>"` (≤120 chars).
- `evidence: vec![]` — sweep-origin.
- `proposed_fence: Some("<doctrinal-correct alternative>")` — the sweeper
  IS responsible for proposing the correct alternative (Blocker-from-day-1
  or sequenced-cleanup-brief-first), because the pattern and its fix are
  mechanical and deterministic. This is the one member that populates
  `proposed_fence` directly, without delegating to `fence-proposer`.

**WHY `proposed_fence` here:** the attenuation-to-fence mapping is a
closed set of mechanical transforms (Warn → Blocker; baseline file →
delete + same-PR cleanup; deferral language → file issue + immediate
cleanup). The `fence-proposer` exists for open-ended fence design where
the lesson body does not yet specify the fence shape; attenuation patterns
have a deterministic correct alternative that the hunter can populate
directly, avoiding a round-trip through `fence-proposer`.

### fence-proposer

**Trigger:** `RoutineTick` (runs after other crew members, but ordering
is not structurally enforced — see open question below).
**Signal class:** lessons with `proposed_fence: None` — patterns identified
but not yet paired with a structural remediation.

**Input:** lessons with `status: Provisional AND proposed_fence: None`.
The fetch mechanism requires a `lessons.md` amendment before this member
can ship: `LessonStore::relevant_for` is currently specified as
"return lessons matching keywords in payload" with unspecified empty-payload
semantics (full-scan vs. empty-result). The fence-proposer needs either
(a) explicit declaration in `lessons.md ## LessonStore` that empty payload
= full scan, or (b) a dedicated `scan_provisional()` method on `LessonStore`
that returns all `Provisional` lessons regardless of keyword. Option (b) is
preferred — it makes the intent explicit and avoids tokenizer-implementation
dependency. The fence-proposer brief MUST be blocked on this `lessons.md`
amendment landing first.

**Output:** for each input lesson, one updated `Lesson` record with
`proposed_fence: Some(<fence-candidate>)` — a cypher rule path, lint rule
name, or validator spec (not the implementation; the coder writes the
implementation). The fence-proposer emits NO new `LessonKind` variants; it
only enriches existing lessons.

**Stopping criterion:** one pass over the `proposed_fence: None` set.
If the set is empty, the brief ships `Shipped` with no output (a clean
pass is a valid outcome, not a failure).

**Ordering: eventual consistency (council-resolved, option a).**
All member briefs are XADDed simultaneously — no sequencing guarantee. The
fence-proposer runs on the current `proposed_fence: None` set, which may or
may not include this tick's fresh lessons. New lessons emitted this tick
receive fence proposals on the NEXT tick. One-tick lag is accepted as the
steady-state design. Rationale: option (b) (fixed dispatch delay) would
introduce an implicit ordering dependency between member briefs, violating
the partial-failure isolation guarantee (### Partial-failure isolation). The
one-tick lag is bounded and predictable; the ordering dependency is unbounded
and fragile. The bootstrap phase (sparse corpus, most lessons `proposed_fence:
None`) does mean the fence-proposer runs multiple full-scan passes before the
corpus stabilises — this is acceptable given the `scan_provisional()` filter
bounds the cost to provisional lessons only.
