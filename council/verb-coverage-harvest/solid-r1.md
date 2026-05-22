# SOLID / Component-Principles lens — verb-coverage-harvest (Round 1, independent)

Author: solid lens. Phase 1, formed without reading the draft RFC or any
`.claude/worktrees/*` artifact. All citations are to `develop` tip.

## 0. The problem in one paragraph (verified, not restated)

`graph-specs check` = `0 violations`, but it enforces only **Concept-level
equivalence**: every `## H2` in `specs/concepts/*.md` ⟺ exactly one root-level
`pub struct/enum/trait/type` in `crates/`
(`docs/archaeology/redis/08-graph-specs-and-cfdb-paired-tools.md:30`,
`docs/architectural-control-loop.md:208-214`). That is a **noun checker**.
`crates/orchestrator-runtime/src/daemon.rs` is 2,643 LOC with **0 root
`pub type`** (verified: `grep -cE '^pub (struct|enum|trait|type)' daemon.rs`
= 0) and 31 functions, including `handle_brief` (`daemon.rs:1126-1798`, ~670
LOC), `run` (`daemon.rs:78-708`), `compose_meta_verdict` (`daemon.rs:2202`),
`on_all_children_resolved` (`daemon.rs:2095`), `dol_on_brief_terminal`
(`daemon.rs:2043`). **None of this is visible to graph-specs.** The brief's
end-to-end behavior — dispatch ordering, meta-verdict composition, dreaming
resolution, FSM driving — is an unfenced verb surface. The runtime crate as a
whole is 16,331 LOC / 144 pub fn / 49 pub type (verified): the noun:verb ratio
the checker covers is ~49 nouns vs ~144 verbs, and the highest-value verbs
(daemon control flow) carry zero nouns.

The behavioral invariants that DO get written down live in **11 spec files**
under `#### … (not enforced by graph-specs)` prose blocks (verified:
`grep -rl 'not enforced by graph-specs' specs/concepts/` = 11 files;
`brief_lifecycle.md` alone has 8 such blocks, `spawner.md` has its
Operational-invariants + Fence-rule-roadmap pair). This is the operator's
"invariant-harvest" exemplar (`spawner.md:185-287`): name the prose contract →
queue a cypher fence → land it one-per-PR. Spawner finished the harvest;
daemon/FSM never started it.

## 1. CENTRAL QUESTION — are the three surfaces a parallel implementation?

**Verdict: NO. They are three legitimately-separate responsibilities with ONE
real SRP defect — the 7 ad-hoc greps in `arch-check.sh` — and ONE missing
abstraction (a fourth, structural tier). The operator's fear of "unabstracted
parallel implementations" is correctly aimed, but the parallel implementation
is NOT graph-specs-vs-cfdb-vs-grep. It is the seven hand-rolled greps that have
quietly become a fourth enforcement engine with no shared contract.**

### 1a. Why graph-specs and cfdb are NOT a parallel implementation (different reasons to change → SRP-clean)

The two tools answer **different questions over different domains** — the
textbook SRP test ("what is the single reason this changes?"):

| Surface | Domain it reads | Question it answers | Reason it changes |
|---|---|---|---|
| graph-specs | spec `## H2` ↔ code root `pub type` | "Does every named concept (noun) exist as a type, and vice-versa?" | A concept is born/renamed/deleted |
| cfdb cypher | code-fact graph (`:Literal`, `:CallSite`, `:Item`) | "Does a banned literal/call appear in prod scope?" | A *banned shape* is identified |
| arch-check grep | raw bytes of a named file | "Does this exact byte-pattern appear/not-appear in this exact file?" | cfdb's schema cannot model the constraint |

These are not three copies of one fence. They are a **layered fallback chain**
explicitly designed as such: `architectural-control-loop.md:133-143` (the
"verifiability gate") instructs the council, per invariant, to ask "can cfdb
encode this? If yes, file the rule. If no, document why it is inherently
prose-only." The doc even names the anti-pattern of confusing them
(`architectural-control-loop.md:265-292`). So the *design intent* is a
**Chain of Responsibility** over enforcement strength, not parallel impls.

The cleanest evidence they are NOT split-brain: each surface is **strictly more
expressive than the one below it on a different axis**, and the handoff is
documented at the exact point of incapacity. `arch-ban-podman-outside-spawner.
cypher:27-35` documents *why* the constraint cannot move down into pure
call-graph matching (cfdb's `:CallSite.callee_path` carries the method name
only — `"new"` — with no receiver type, so `Command::new("podman")` is
indistinguishable from `Vec::new`), and *why* it cannot stay as pure prose (it
must block a merge). The `:Literal` proxy is the documented compromise. That is
a **deliberate seam**, not accidental duplication.

### 1b. Where the parallel implementation ACTUALLY is — the 7 greps (SRP violation)

`scripts/arch-check.sh:50-145` carries SEVEN bespoke greps, each its own
ad-hoc engine:

1. reaper dedicated-connection (`:60-67`)
2. projector dedicated-connection (`:69-85`)
3. translator `RoleStarted`-emit present (`:87-103`)
4. `dream_listener` must NOT XADD `agentry:briefs` (`:105-118`)
5. `dream_listener` MUST emit `agentry:dreaming:triggers` (`:120-128`)
6. `meta_captain_dispatcher::synthesize_meta_brief` stays non-async (`:130-144`)
7. (the cfdb-loop itself, `:23-48`, which is principled)

Greps 1-6 are the parallel implementation the operator should fear. Each
re-implements, from scratch and in shell, the same sub-responsibilities cfdb
already owns: "scope to prod file X", "match/anti-match a pattern", "report
file:line", "fail the build". They are cfdb rules that **could not be written
because cfdb's schema has no node for a transition, an emit, a data-flow edge,
or an async-ness attribute** — exactly the verb surface this council exists to
close. They drift independently (each grep hard-codes its own file path; a file
rename silently disables the fence with no test), they share no contract, and
they are invisible to anything that reasons about "the set of fences" (cfdb
`violations` enumerates `.cypher` files; these greps are not in that set).

**This is the SRP/CCP defect to resorb.** Not "merge the three tools" — that
would be the wrong fix (it would couple a noun-checker to a byte-grepper). The
right fix is to give the verb surface its own *tier* with a real abstraction,
and drain greps 1-6 into it.

## 2. The missing abstraction — a 4th tier, behind ONE seam (OCP, not a leaky enum)

The mandate asks whether an "enforcement tier" concept (prose < grep < cfdb <
structural) is a clean OCP abstraction or a leaky enum coupling all surfaces.

**A tier *enum* would be leaky** — if `EnforcementTier::{Prose,Grep,Cfdb,
Structural}` became a Rust type every fence had to tag itself with, every new
fence kind would edit that enum (OCP violation) and every consumer (CI, captain,
brief author) would match all four arms (ISP violation). Reject the enum.

**But a tier *contract* is clean** and is the resorption mechanism. The seam
already exists and is load-bearing: `arch.yml:93` shells out to a SINGLE entry
point, `bash scripts/arch-check.sh`. CI depends on exactly one symbol. That is
the Dependency-Inversion boundary. Everything below it is swappable without CI
knowing. So the abstraction is:

> **One fence runner (`arch-check.sh` today) that fans out to N pluggable
> checkers, each conforming to a uniform `(name) -> {ok | violations[]}`
> contract, where the checker's *kind* (graph-specs / cfdb / verb-grep /
> future structural) is an implementation detail invisible above the seam.**

The 7 inline greps violate this because they are **inlined**, not **plugged
in**: they live in the runner's body rather than behind the contract. The
minimum resorption is mechanical and doctrine-aligned: move each verb constraint
into a first-class, self-describing checker file under a new
`.cfdb/queries/`-sibling directory (e.g. `arch/verb-rules/*.sh` or, better, a
single `cfdb`-style manifest), each with the SAME header discipline the cypher
rules already carry (spec source, rationale, exemption list, "expected 0",
companion-trigger surface — see `arch-ban-podman-outside-spawner.cypher:1-122`
for the exemplar header). The runner loops over them exactly as it already loops
over `.cfdb/queries/*.cypher` (`arch-check.sh:23-48`). New verb fence → new file,
runner unchanged. **That is OCP: open for extension (drop a file), closed for
modification (runner body frozen).**

This is also the answer to "if they should NOT be unified, what is the clean
seam?": the seam is the `arch-check.sh` process boundary + the per-checker
`(name)->result` contract. graph-specs, cfdb, and the verb-tier each sit behind
it as a separate Strategy. They do not merge; they conform.

## 3. Component-principles analysis of the fence-rule SET

Treating each fence as a "component" consuming the spec corpus + code graph:

- **CRP (common reuse):** the cfdb rules are cohesive — every rule reuses the
  same three nodes (`:Literal` / `:CallSite` / `:Item`) and the same
  `cfdb violations` runner. A consumer (CI) that wants "podman fence" does not
  drag in unrelated machinery. CRP is satisfied for cfdb. The greps **violate
  CRP**: each is a bespoke pipeline reused by nobody, sharing no helper.
- **CCP (common closure):** rules that change for the same reason are NOT yet
  grouped. The 3 spawner-substrate cypher rules (`inline-container-name`,
  `inline-brief-label`, `podman-outside-spawner`) all change when the spawner's
  container-naming doctrine changes — they belong to one closure (CCP). They
  are co-located only by `arch-ban-*` prefix, not by an explicit grouping.
  The 6 daemon/FSM greps change when daemon control-flow changes — a second
  closure. **Recommendation: the verb-tier directory should be partitioned by
  bounded context (spawner / brief_lifecycle / dreaming), mirroring
  `specs/concepts/` ownership, so a context's fences change together.**
- **REP (release equivalence):** the `.cfdb/*.rev` pins
  (`arch.yml:80-81`) already give cfdb + graph-specs independent, versioned
  release granules. The grep-tier has **no release granule at all** — it ships
  inline with the script. Giving it files-with-headers gives it a granule.
- **SDP (stable-dependencies):** dependencies must point toward stability. Today
  `arch-check.sh` (volatile — edited every time a grep is added) is depended on
  by `arch.yml` (stable — rarely touched). That is correct DIP direction.
  **But within the script, the volatile greps are MORE depended-upon than the
  stable cfdb loop**, because adding a fence means editing the script body
  rather than dropping a file. Draining greps into files inverts this:
  `arch-check.sh` becomes stable (a frozen loop), the per-fence files become the
  volatile leaves. Dependencies then point from volatile leaf-files → stable
  runner → stable CI. SDP satisfied.
- **SAP (stable-abstractions):** the runner should be stable AND abstract (it
  knows only "run checker, collect result"). Today it is stable-ish but
  **concrete** (it knows the literal grep for `synthesize_meta_brief` async-ness,
  `arch-check.sh:139`). D-distance is high — a stable component full of
  concrete detail sits in the Zone of Pain. Pushing the concrete patterns into
  leaf files and leaving the runner abstract moves it toward the main sequence.

**Net component verdict:** cfdb's rule set is component-clean (CRP/CCP/REP all
satisfiable, only CCP-grouping cosmetic). The grep set is component-broken on
every axis. Resorption = promote the greps to a real component with the same
discipline cfdb already has.

## 4. ISP — do fence consumers depend on more than they use?

Three consumers:

- **CI (`arch.yml`):** depends on EXACTLY one symbol, `arch-check.sh`
  (`arch.yml:93`). ISP-perfect. It does not know graph-specs from cfdb from
  grep. Do not disturb this.
- **The Captain (brief author):** `architectural-control-loop.md:184-196`
  requires every brief's acceptance to run `cargo clippy --all-targets` AND
  `bash scripts/arch-check.sh`, and each verb to cite both its
  `specs/<concept>#<heading>` AND the cfdb rule that gates it. The Captain
  therefore depends on the WHOLE fence corpus to author one brief — but it only
  *uses* the subset of rules touching the brief's files. **Mild ISP smell**, but
  acceptable: the dependency is on the runner's pass/fail, not on individual
  rules, so the Captain is shielded by the same seam CI uses. The verb-tier must
  preserve this — a brief author should cite `spec#heading + fence-file`, never
  reach inside a fence.
- **Briefs (the coder):** the coder runs the acceptance command, which calls the
  runner. Coder depends only on "did arch-check pass". ISP-clean.

**ISP conclusion:** the existing process-boundary seam keeps all three consumers
correctly thin. The danger is the verb-tier breaking this by exposing
fence internals (e.g. a brief that greps the daemon itself instead of citing a
named fence). The contract must keep the verb-tier behind the same `(name) ->
result` facade.

## 5. Split-brain / concept-duplication hunt (explicit)

- **Vertical split-brain (one concept across layers):** the strongest live
  example is `agentry:active_briefs`. `arch-ban-active-briefs-legacy.cypher`
  bans the literal because `brief_state_stream.md` deprecated it in favor of
  reading `:state` + `BriefState` discriminant. The fence makes the dedup
  *durable* — that is the model behavior. Not a split-brain; a healed one with a
  fence on the scar.
- **Horizontal split-brain:** the `parse_target_repo` /
  `sanitize_target_repo_slug` / `split_target_repo` trio
  (`arch-ban-parse-target-repo-free-fn.cypher:8-14`) WAS a 3-way horizontal
  split-brain (three parsers for one routing-key concept across two crates),
  collapsed to `TargetRepo::from_str` with both legacy callsites fenced. Again:
  healed + fenced. The methodology works when applied.
- **The UNHEALED split-brain this council must name:** the **enforcement
  mechanism itself**. "Block a merge when prod code violates a behavioral
  contract" is ONE concept implemented in cfdb-cypher AND in 6 hand-greps AND in
  prose-that-blocks-nothing. The cypher↔grep pair is a genuine *partial*
  duplication of one responsibility, separated only by cfdb's expressive
  ceiling. It is not yet a split-brain because the greps fence things cfdb
  *cannot* express (disjoint scope) — but it is **one schema-extension away**
  from becoming one. The moment cfdb grows a `:Transition` or `:Emit` node, every
  grep becomes a cypher-expressible rule, and keeping the grep is then pure
  duplication. **Recommendation: the resorption should treat the grep-tier as
  explicitly TRANSITIONAL — each grep file's header must name the cfdb schema
  feature that would retire it (mirroring how `podman-outside-spawner.cypher:90-94`
  already names "narrow by call-site context once cfdb supports receiver-type
  qualification"). A grep with no named retirement path is debt; with one, it is
  a documented waypoint.**
- **`role_kind` / phase-name homonym risk:** `brief_lifecycle.md:509-521`
  (L-2 invariant) and three cypher rules (`briefstate-variants`,
  `rundata-phase-names`, `phase-name-strings`) all guard the SAME doctrine — "no
  methodology phase names leak into the FSM type/literal layer." Three rules,
  one concept, three node-types (`:Item`, `:CallSite`, `:Literal`). This is NOT
  a split-brain: it is *defense in depth* across the three ways a phase name can
  enter code (a variant decl, a constructor call, a bare string). CCP says they
  should be grouped/labelled as one closure ("phase-name-leak fence") — cosmetic,
  not corrective.

## 6. My proposed self-enforcing mechanism (propose, not just critique)

**"Verb-coverage harvest" = run the spawner methodology on the daemon/FSM, with
a 4th tier behind the existing seam.** Concretely:

1. **Tier-0 (prose, exists):** keep the `#### … (not enforced by graph-specs)`
   blocks as the authoring surface — they are the operator's invariant ledger
   (`spawner.md:185-287`, `brief_lifecycle.md` ×8). No change.
2. **Tier-3 (structural, new, top of chain):** where a verb invariant can be
   made a *type* (make illegal states unrepresentable), do that FIRST — it needs
   no fence at all because the compiler is the fence. E.g. the
   "synthesize_meta_brief must not be async" grep (`arch-check.sh:139`) is a
   weak proxy for "the composer must not touch Redis"; the structural fix is a
   `PureComposer` newtype or a `fn(FailedBriefId, TargetRepo) -> Brief` type
   alias that cannot name `ConnectionManager`. Prefer this; it deletes a grep.
3. **Tier-2 (cfdb cypher, exists):** for verb invariants expressible as
   literal/call bans, write the cypher rule with the full header discipline.
   This is where most spawner invariants already landed.
4. **Tier-1 (verb-grep, PROMOTED from inline to first-class):** drain
   `arch-check.sh:50-145`'s six greps into
   `.cfdb/verb-rules/<context>/<name>.sh` (or a manifest), each with: spec
   source citation, rationale, the exact file it guards, "expected 0/clean",
   AND a **named cfdb-schema retirement condition**. Runner loops over them like
   the cypher loop. CI seam (`arch.yml:93`) unchanged.
5. **Coverage metric (the harvest's own fence):** add a meta-checker that asserts
   **every `#### … (not enforced by graph-specs)` block in `specs/concepts/`
   maps to at least one Tier-1/2/3 fence OR carries an explicit
   `<!-- prose-only: <reason> -->` waiver.** This is the "verb coverage" gate —
   it makes the harvest non-optional going forward: a new prose invariant with
   no fence and no waiver fails CI. Zero-tolerance, no baseline (per
   `CLAUDE.md` §6.8 / the project's "no ratchet" rule). This single gate is what
   stops the daemon's verb surface from re-growing unfenced.

This is **OCP-clean** (new fence = new file), **SRP-clean** (each tier has one
reason to change: prose=doctrine, cfdb=banned-shape, grep=cfdb-can't-yet,
structural=type-law), **CCP-grouped** (by bounded context), and **DIP-correct**
(CI → stable runner → volatile leaf files).

## 7. Dogfooding verdict — healthy dependency or cyclic?

The mandate's sharpest question: if agentry's own fleet authors the resorption
(specs + cfdb rules via briefs), is "the system that enforces drift enforced by
the same drifting system" a cycle?

**Verdict: it is an ACYCLIC, healthy dependency PROVIDED one structural rule
holds — the fence definitions and the fence runner must live OUTSIDE the
agentry runtime's behavioral surface, and the daemon must never be a build- or
run-time dependency of the checker.** Today that holds: `arch-check.sh` +
`.cfdb/queries/*.cypher` + the pinned cfdb/graph-specs binaries (`arch.yml:80-88`)
are **static analyzers over source bytes**. They do not import, link, or execute
`orchestrator-runtime`. So even a totally broken daemon cannot corrupt the
verdict — the X-ray works on a corpse. That is the ADP-acyclic property: the
enforcement layer depends on *the source text of* the runtime, never on *the
running runtime*. Source-text is stable (it is just bytes); the running daemon
is volatile. SDP is satisfied (dependency points toward the stable artifact).

**Where dogfooding WOULD become cyclic — two failure modes to fence:**

1. **If the verb-coverage gate were enforced by the daemon itself** (e.g. a role
   that runs at brief time and consults the live FSM to decide pass/fail), then a
   daemon FSM defect could pass a brief that should fail — the drifting system
   judging its own drift. **Avoid:** the gate stays in `arch-check.sh` / CI,
   executed by the pinned external binaries, exactly as today. The fleet may
   *author* the fence files (a coder brief that writes a `.cypher`), but the
   *judging* is done by the static, pinned, source-only analyzer in CI. Authoring ≠
   judging — this is the same separation `CLAUDE.md` §5 enforces ("the agent that
   writes code cannot judge its own code") applied at the fleet level.
2. **The cfdb-cache-staleness cycle** (`feedback_daemon_cfdb_cache_stale.md`,
   issue #620): the daemon's intake rejects briefs anchored on freshly-merged
   qnames because `/var/lib/agentry/cfdb/<slug>/` is stale. If the resorption
   adds verb-fences that the daemon's *intake* consults from a stale cache, a
   newly-landed fence would be invisible to the next brief. **Avoid:** verb-fences
   are CI-time (post-merge, on fresh extract per `arch-check.sh:17-21` which
   `rm -rf`s and re-extracts), NOT intake-time. The intake cache and the fence
   corpus must stay separate surfaces — do not let the daemon's intake become a
   consumer of the verb-rule directory.

**Net:** dogfooding the *authoring* of fences is healthy and is exactly the
loop `architectural-control-loop.md:42-66` already prescribes (council → spec →
cypher → CI). Dogfooding the *judging* would be the cycle. The seam that keeps
it acyclic is: **fences are static analyzers over source text, pinned and run
in CI by external binaries, never imported or executed by the runtime they
guard.** Preserve that and the resorption strengthens the control loop instead
of feeding it back on itself.

## 8. One-line summary of each verdict

- 3-surface parallel-implementation: **NO** — graph-specs/cfdb/prose are SRP-
  distinct, layered fallback chain (verifiability gate, control-loop:133-143).
- Real defect: **the 6 inline greps in `arch-check.sh:50-145`** are an
  unabstracted parallel enforcement engine — CRP/CCP/REP/SDP/SAP all broken.
- Fix: **4th tier behind the existing `arch-check.sh` seam**, greps promoted to
  first-class self-describing fence files + a verb-coverage meta-gate. OCP-clean.
- Tier enum: **leaky, reject**; tier *contract* (`(name)->result` facade):
  clean, adopt.
- Dogfooding: **acyclic & healthy** iff fences stay source-only static analyzers
  run by pinned external binaries in CI (author via fleet, judge via CI).
