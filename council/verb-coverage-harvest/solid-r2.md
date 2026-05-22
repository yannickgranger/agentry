# SOLID / Component-Principles lens — Round 2 (critique of the draft)

Author: solid lens. Phase 2. Read: the DRAFT (`docs/rfc/RFC-verb-coverage-
harvest.md`), `ddd-r1`, `clean-arch-r1`, `rust-systems-r1`. My r1 stands; this
sharpens it against the draft and folds in the peers where they reached adjacent
conclusions.

## 0. Where the draft is right (do not relitigate)

- §0/§7's verb-to-noun framing is correct and matches my r1: `daemon.rs` =
  2,643 LOC / 0 root `pub type`, invisible to a noun-checker. Verified again.
- §1's "half-A failure mode" diagnosis is correct: only `spawner.md` finished
  its Fence-rule roadmap; 9 other specs are parked at prose with no path.
- §10's NOT-list (no baseline, no second parser, no Captain-authored specs) is
  doctrine-aligned and I endorse it verbatim.
- The dogfood-via-fleet decision (§6) is the right call — all four lenses agree.

The draft is a good A→B framing. My critique is concentrated on **§3 (the tier
tag)** and **§5 (the forcing function)** — the two CREATE items — because that
is exactly where the operator's "unabstracted parallel implementation" fear
lands, and where the draft is weakest.

## 1. §3 — the enforcement-tier TAG is the leaky enum I warned about (REJECT as drawn)

The draft's §3 makes "an explicit **enforcement-tier tag**" a first-class
CREATE (§2 ledger: "CREATE — only the enforcement-tier tag and the forcing-
function fence rule"). The tier table is a 5-valued ladder
(`prose|grep|cfdb|graph-specs|cfdb-hir`).

**This is the leaky enum from my r1 §2.** Concretely, the SOLID failures:

- **OCP violation.** The tag enumerates the *implementation mechanisms*
  (`grep`, `cfdb`, `graph-specs`, `cfdb-hir`). Every time a new enforcement
  mechanism appears — or an existing one gains a sub-mode (e.g. cfdb-hir splits
  into `:CallSite-receiver` vs `:CALLS-reachability`) — every spec carrying the
  tag must learn the new value, and the forcing-function fence that validates
  tags must grow an arm. The closed set is open to churn. A tag whose values
  are *tool names* couples the invariant ledger to the tool roster.
- **The tag couples all surfaces — the operator's exact fear.** An invariant
  tagged `[tier: cfdb]` now hard-references which tool fences it, INSIDE the
  spec prose. The spec (owned by a bounded context) now depends on the tool
  taxonomy (owned by the enforcement layer). That is a dependency from the
  stable artifact (the doctrine) toward the volatile artifact (the tool set) —
  an **SDP inversion**. When cfdb-hir lands and an invariant migrates `cfdb →
  cfdb-hir`, you must edit the *spec* to record a fact about *tooling*. The
  concept and its enforcement mechanism are now co-located and co-edited: a
  partial split-brain by construction.
- **ISP leak (matches my r1 §4).** A brief author or a CI reader who only needs
  "is this invariant enforced, yes/no, and where" is forced to understand the
  full 5-rung capability ladder to read one bullet. The consumer depends on
  more than it uses.

**The fix is the one I gave in r1 §2 and that ddd-r1 §4.2 and clean-arch-r1 §3
independently converged on: replace the tier *enum* with a per-invariant
*enforcement-locus pointer* that names the fence artifact, not the tool class.**

This is a one-axis change with large consequences. Instead of:

```
- Canonical container name … [tier: cfdb]
```

write (clean-arch's `enforced by:` phrasing, ddd's anchor-id, my retirement
condition — they compose into ONE line-shape):

```
- [INV-spawner-canonical-container-name] Canonical container name `agentry-{agent_id}` …
  enforced-by: .cfdb/queries/arch-ban-inline-container-name.cypher
```

or, when not yet mechanizable:

```
- [INV-dreaming-listener-no-briefs-xadd] dream_listener must not XADD agentry:briefs …
  enforced-by: scripts/arch-check.sh#dream-listener-no-briefs-xadd
  retire-when: cfdb gains :CallSite receiver-type qualification (then → cypher)
```

or, when inherently prose:

```
- [INV-…] …
  prose-only: <reason this can never be a fence>
```

**Why locus-pointer beats tier-tag on every SOLID axis:**

- **OCP:** a new mechanism = a new *fence file path* the pointer can name. No
  enum to extend. The runner and the link-checker never change.
- **SDP restored:** the spec now points at a *fence artifact* (a file), which is
  a stable, owned thing, not at a *tool-class label* that churns. The arrow goes
  from invariant → its own fence, both inside the doctrine's ownership.
- **Tier is RECOVERABLE, not stored.** "What tier is this?" is *derived* from the
  pointer's target (`.cypher` → cfdb; `arch-check.sh#anchor` → grep; absent +
  `prose-only:` → prose). The X-ray (§4) computes the tier histogram by reading
  pointers, exactly as it would have read tags — but the tier is never written
  down, so it can never drift from reality. **The histogram the draft wants in
  §4 is strictly MORE accurate under locus-pointers than under tags**, because a
  tag can lie (say `cfdb` after the rule was deleted) while a pointer dangles
  (and the link-checker catches the dangle).

So §3's *intent* (measure and migrate enforcement strength) is correct and must
survive; its *mechanism* (a stored tier enum on each bullet) must be replaced by
a stored *locus pointer* + a *derived* tier. This is the single most important
change to the draft.

## 2. §5 — the forcing function TAGS the 6 greps but does NOT drain them (the half-A hole is still open)

This is the sharpest defect and it is exactly the operator's "stop at half A"
fear, re-introduced by the very section meant to prevent it.

Read §5.2 literally: *"A grep-tier fence in `arch-check.sh` … with no live
`b-migration` issue reference, fails CI."* And §7's last line: *"The 6 existing
`arch-check.sh` greps are folded into priorities 1 and into the relevant specs
as `grep`-tier invariants with `b-migration` issues at first touch."*

**What this actually does: it makes each of the 6 greps LEGAL FOREVER, provided
it carries a `[tier: grep]` tag and an open `b-migration` issue.** The forcing
function does not drain the greps into first-class self-describing fences — it
*blesses them in place* and points at a tracking issue. That is half-A with a
paper trail. The 6 greps remain:

- inline in the runner body (`arch-check.sh:50-145`) — not first-class files,
- with no shared `(name)->result` contract,
- each silently disabled by a rename of its hard-coded target file
  (`daemon.rs`, `lifecycle_ports.rs`, `dream_listener.rs`,
  `meta_captain_dispatcher.rs`),
- and the "forcing" is a *human* opening and not-closing a `b-migration` issue —
  precisely "humans doing what the binary should do"
  (`08-…paired-tools.md:41`), which this very corpus names as the wrong shape.

An open issue is not a forcing function. An issue can stay open for a year. The
draft's teeth (§5.2) bite *prose* (an untagged invariant fails CI) but they do
**not** bite a *tagged grep that never migrates*. The B-debt the X-ray reports
(§4) can sit flat forever and every individual PR is green. That is the
definition of stopping at half A.

**Strengthen §5 so half-A literally cannot persist. Three concrete teeth:**

1. **Drain, don't tag.** The 6 greps move OUT of `arch-check.sh`'s body into
   first-class self-describing fence files (my r1 §6 tier-1; clean-arch's "co-
   located + discoverable from the spec"; ddd's `INV-<context>-*` anchor). Each
   file carries the SAME header discipline the cypher rules already have
   (`arch-ban-podman-outside-spawner.cypher:1-122` is the exemplar: spec source,
   rationale, exemption list, "expected 0", companion-trigger surface) PLUS a
   `retire-when:` line naming the tool feature that converts it to cypher. The
   runner loops over them exactly as it loops over `.cfdb/queries/*.cypher`
   (`arch-check.sh:23-48`). After this, "fold into the spec as a grep-tier
   invariant" is impossible — there is no inline grep to fold; there is a fence
   file the invariant's `enforced-by:` pointer references.
2. **`retire-when:` must name a CONDITION, not an issue number.** §5.2's
   `b-migration` *issue* is the weak form. The strong form is a machine-checkable
   retirement *predicate* in the fence file's header: "when cfdb's schema exposes
   `:CallSite.receiver_type`, this grep MUST be replaced by a cypher rule." When
   that tool feature lands (rust-systems' B1), a SECOND fence — a meta-check —
   fails CI for any grep whose `retire-when:` condition is now satisfied but which
   still exists. THAT is the forcing function: the tool-capability arrival itself
   trips the gate, not a human remembering to close an issue. (This is the
   ratchet-free, code-level teeth the draft's §5 reaches for but does not grip.)
3. **The verb-coverage meta-gate is zero-tolerance on a DIFFERENT quantity than
   the draft states.** The draft's DoD (§5.3) is "`grep + prose = 0`". That is
   the right *end state* but the wrong *gate* — it permits the count to plateau.
   The enforceable gate is the bidirectional referential-integrity check
   (ddd-r1 §5, my r1 §6.5): **every `INV-<context>-*` anchor with an
   `enforced-by:` pointer resolves to a fence that exists AND back-cites the same
   anchor; every fence file cites an `INV-*` that exists; every invariant with
   neither an `enforced-by:` nor a `prose-only:` waiver fails CI.** This is a
   *negative* invariant (a dangling or unowned link is a violation) — it fits
   cfdb's ban-rule shape and dogfoods the pattern it enforces. It does NOT
   require the count to be zero; it requires every invariant to be HONEST about
   its state. The count-to-zero is then the EPIC's burndown target, measured by
   the X-ray, while the per-PR gate is referential integrity. Two different
   things; the draft conflates them and gets a weaker gate as a result.

## 3. MISSING TOP TIER — "make illegal states unrepresentable" (add it, strictly preferred)

The draft's ladder tops out at `cfdb-hir` (an *external* fence). It has **no
structural tier** — the case where the invariant is enforced by the *type
system itself*, needing no fence at all because the compiler rejects the
violation. This is the strongest possible enforcement and the draft omits it.

**Add it as the top of the ladder and state the rule:**

> **Tier-0 (structural / unrepresentable) is strictly preferred above every
> external fence. If an invariant can be made a type-level impossibility, a
> fence for it is a code smell — it is enforcing in CI what the compiler could
> enforce at the type boundary. Prefer deleting the fence and changing the
> type.**

The SOLID grounding: an external fence (grep/cfdb) is *defensive* — it watches
for a bad shape and rejects it after the fact. A type that makes the bad shape
unconstructible is *generative* — the bad shape cannot be written. The latter is
the "make illegal states unrepresentable" discipline; it has zero false-
negatives (you cannot rename your way around it, you cannot delete the fence
file, the constraint travels with the type into every consumer crate for free).
Every external fence is a confession that a type was too permissive.

**Which of the 6 greps are structural-retirement candidates vs genuine CI fences:**

| # | Grep (arch-check.sh) | Verdict | Why |
|---|---|---|---|
| 1 | reaper dedicated-connection (`:50`) | **Structural candidate** | The constraint "the reaper must own a dedicated connection, not a clone of the dispatch manager" is enforceable by *type*: give the reaper constructor a `DedicatedConn(ConnectionManager)` newtype that can ONLY be produced by `redis_io::connect`, never by `dispatch_conn.clone()`. Then `RedisInventory::new` cannot be called with a clone — the grep deletes. (cfdb-hir B1 is the *fallback* if the newtype is too invasive; the type is the *preferred* fix.) |
| 2 | projector dedicated-connection (`:69`) | **Structural candidate** | Same `DedicatedConn` newtype retires both 1 and 2 at once. One type change, two greps gone. |
| 3 | translator `RoleStarted`-emit present (`:87`) | **CI fence (genuine)** | "this match arm emits this variant" is a control-flow *presence* property; no type makes "the arm still emits X" a compile error (deleting the emit still compiles). Stays a fence — but a behavioral contract-test (`fsm_entry_all_topologies_test.rs`, already cited at `arch-check.sh:96`) is the real fence; the grep is the cheap PR-time tripwire. Genuine residual; needs cfdb transition-anchoring (rust-systems row 5) to mechanize. |
| 4 | dream_listener no-XADD `agentry:briefs` (`:105`) | **Structural candidate (partial)** | "the relay must not compose/XADD operational briefs" is enforceable by *capability*: the listener's type is handed a `TriggerEmitter` (can only XADD `agentry:dreaming:triggers`) and is NOT handed the `BriefsStream` writer at all. If the listener's constructor never receives the briefs-stream handle, it *cannot* XADD it — the grep deletes. This is the ISP/capability-narrowing fix. |
| 5 | dream_listener triggers-emit present (`:120`) | **CI fence (genuine)** | A *presence* property again (the emit must still happen); deleting it compiles. Stays a fence; same family as #3. |
| 6 | synthesize_meta_brief stays non-async (`:130`) | **Structural candidate (cleanest)** | My r1 §6 example. The grep is a weak proxy for "the composer must not reach for Redis." Make it a type: `fn synthesize_meta_brief(failed: FailedBriefId, repo: TargetRepo) -> Brief` — a pure signature that *cannot name* `ConnectionManager` and *cannot* be `async` without a compile-visible signature change that graph-specs L2 (fenced-rust signature equivalence, currently dormant per rust-systems §1) would itself catch. The async-ness grep is the most obviously-retire-able of the six. |

**Net: 4 of 6 greps (1, 2, 4, 6) are structural-retirement candidates; 2 of 6
(3, 5) are genuine presence/control-flow fences that need either a contract test
(already exists for #3) or a future cfdb transition-anchor.** The draft's §7
priority-1 line ("promote the 2 reaper/projector greps + RoleStarted/meta-
dispatcher greps to tier-tagged invariants") TAGS all four where it should
STRUCTURALLY RETIRE three of them (1, 2, 6) and convert the fourth (4) to a
capability-narrowed constructor. Tagging a structurally-retire-able grep is
strictly worse: it freezes a CI fence in place where a type change would have
deleted it.

## 4. DOGFOODING — the acyclic guards are NOT stated in the draft; here is the exact wording

My r1 §7 named two cycle hazards. ddd-r1 §6 named a third (the fleet ratifying
its own rules). The draft's §6 and §10 gesture at the boundary ("the Captain
authors the briefs; the cutoff holds"; "does not have the Captain author specs
or cfdb rules directly — those are dogfooded as briefs") but **nowhere states
the acyclicity invariant that keeps the dogfood from feeding back on itself.**
The draft asserts the cutoff; it does not state *why the loop is acyclic*.

**Add this verbatim as a new §6 invariant block (it is the load-bearing safety
property of the whole dogfood):**

> **Acyclicity invariant (why dogfooding the harvest is not self-referential).**
> The fence corpus and the fence runner are **static analyzers over source
> text**, pinned and executed in CI by **external binaries** (`cfdb` @
> `.cfdb/cfdb.rev`, `graph-specs` @ `.cfdb/graph-specs.rev`, installed fresh per
> run — `arch.yml:80-88`). They never `import`, link, or execute
> `orchestrator-runtime`; they read the crate's *bytes*, not its *behavior*. A
> totally broken daemon therefore cannot corrupt the verdict — the X-ray works
> on a corpse. Three rules keep the loop acyclic:
>
> 1. **Judging stays in CI, never in the daemon.** The fleet may *author* a
>    fence (a brief that writes a `.cypher` or a fence file); the *judgment* of
>    whether code passes is done only by the pinned external binaries in
>    `arch-check.sh`. Authoring ≠ judging — the same writer-≠-judge separation
>    `~/.claude/CLAUDE.md` §5 enforces at the gate level, applied at the fleet
>    level. A drift-detection role that consulted the *live* FSM to decide
>    pass/fail would let the drifting system judge its own drift — forbidden.
> 2. **Fences are CI-time, never intake-time.** Verb-fences run on a fresh
>    `cfdb extract` per CI run (`arch-check.sh:17-21` `rm -rf` + re-extract).
>    They are NOT consulted from the daemon's intake cache
>    (`/var/lib/agentry/cfdb/<slug>/`), which goes stale (#620,
>    `feedback_daemon_cfdb_cache_stale`). A newly-landed fence is visible to the
>    next CI run by construction; it must never become a thing the daemon's
>    intake reads, or a stale cache would silently disable it.
> 3. **Ratification is owned by a context OUTSIDE the dreaming/meta-captain
>    loop** (ddd-r1 §6). The fleet's harvest output is a *proposed* `INV-*` +
>    fence that is INERT until ratified — modeled on `status: draft` suppressing
>    gate failures until `status: ratified` (`architectural-control-loop.md:216-
>    220`). Dogfood the *detection and authoring*; never dogfood the
>    *ratification*. If the loop that detects drift also authors the rule
>    defining drift AND ratifies it, the three fuse and "what counts as drift"
>    becomes self-referential.

With these three stated, the dogfood is acyclic and healthy. Without them, §6 is
an assertion of safety, not a demonstration of it — and the operator's specific
fear ("the system that enforces drift is enforced by the same drifting system")
is left unanswered in the document.

## 5. Convergence map — one mechanism, four lenses

The four r1s converge on ONE mechanism with no central registry. Folding:

- **solid (me):** locus-pointer not tier-enum (OCP/SDP); drain the 6 greps to
  first-class files with `retire-when:` predicates; structural tier on top;
  acyclic-via-source-only.
- **ddd (§4-5):** `INV-<context>-*` anchor encoding ownership; bidirectional
  rule↔invariant referential-integrity check in CI; one owning context per
  invariant (no `daemon` context — attribute daemon.rs's verbs to dreaming /
  outcome / brief_lifecycle); ratification outside the loop.
- **clean-arch (§2-3):** `enforced by:` pointer per bullet; X-ray is a cfdb
  query (read-side), vaccine is graph-specs L2 (prevent-side), arch-check.sh
  stays the ONE thin composition root — no rival `verb-coverage.sh`; slice
  vertical-by-context, never horizontal-by-artifact.
- **rust-systems (§4):** ONE spec parser (graph-specs) — the X-ray must be a
  graph-specs mode, never a second `specs/` parser; verb-anchoring is an
  additive graph-specs L2 feature; do NOT oversell it as retiring the greps
  (only a cfdb receiver-type extension retires the data-flow ones).

**The single converged shape:** each behavioral invariant is a prose bullet
with (a) a stable `INV-<context>-anchor` id encoding its owning context, (b) an
`enforced-by:` pointer to exactly one fence artifact (cypher file | fence file |
`prose-only:` waiver), and (c) where it is a fence-not-a-type, a `retire-when:`
predicate naming the tool feature OR type change that would convert/delete it.
**No central tier registry, no tier enum stored anywhere** — the tier histogram
the program tracks is *derived* by reading pointers. CI runs ONE referential-
integrity meta-check (every link resolves both ways; every invariant is owned and
either fenced or explicitly waived). The 6 greps are *drained* into fence files
(4 of them slated for structural retirement, not perpetual tagging), not blessed
in place. The X-ray is a read over facts the existing tools already hold (cfdb
code-side, graph-specs spec-side) — no new parser. Dogfood authoring through the
fleet; keep judging and ratifying outside it.

That shape is OCP-clean (extend by adding a fence file or a type, never by
editing an enum/runner), SRP-clean (prose=doctrine, fence-file=mechanized ban,
type=law, X-ray=measurement — four distinct reasons to change), CCP-grouped (by
owning context via the `INV-<context>-*` prefix), DIP/SDP-correct (specs →
fence-artifacts → CI; volatile leaves point at stable runner; nothing points at
a tool-class label), and acyclic (static analysis over source text).

## 6. Verdicts (one line each)

- §3 tier-tag: **REJECT as drawn** — leaky enum (OCP) + SDP inversion + ISP
  leak. Replace with locus-pointer; tier is derived, never stored.
- §5 forcing function: **TAGS the 6 greps, does NOT drain them** — half-A hole
  reopened. Strengthen: drain to first-class fence files; `retire-when:`
  predicate (not an issue number) that the tool-feature arrival itself trips;
  per-PR gate is referential integrity, count-to-zero is the burndown target.
- Missing top tier: **ADD Tier-0 structural** (unrepresentable), strictly
  preferred. 4 of 6 greps (reaper, projector, dream-listener-no-XADD,
  synthesize-non-async) are structural-retirement candidates; 2 (RoleStarted /
  triggers presence) are genuine residual CI fences.
- Dogfood acyclicity: **guards NOT stated in the draft** — add the three-rule
  block verbatim (judging in CI not daemon; CI-time not intake-time;
  ratification outside the loop).
