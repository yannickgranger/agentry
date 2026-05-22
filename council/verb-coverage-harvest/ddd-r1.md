# DDD lens — r1 independent assessment: verb-coverage / behavioral-drift resorption

> READ-ONLY analysis. Formed before reading any draft RFC or `.claude/worktrees/` artifact.
> Working dir: `/var/mnt/workspaces/agentry` @ `develop`.

## 0. What I verified (don't take the brief's numbers on faith)

- `daemon.rs` is **2643 LOC, 5 pub fn, 0 pub type/enum/trait/struct**
  (`crates/orchestrator-runtime/src/daemon.rs:41,60,775,831,1088`). The
  spec dialect's Rust reader parses *only* top-level `pub struct/enum/
  trait/type` (`specs/dialect.md:31-36`). A file with zero pub types is
  **structurally invisible** to graph-specs by construction — not by
  oversight.
- graph-specs runs **only Level-1 (Concept = pub-type-name) equivalence**
  today (`specs/dialect.md:46-51`; `docs/archaeology/redis/08-...md:18-23`
  lists 4 levels, agentry uses 1). Signature / Relationship / Bounded-
  context levels are "parsed but not diffed" (`specs/dialect.md:22-23`).
- The harvest pattern lives under **`#### (h4)` headings**, and the
  markdown reader **explicitly ignores `####+` headings**
  (`specs/dialect.md:27-29`). So every "Operational invariants (not
  enforced by graph-specs)" bullet is invisible to the gate *by the
  dialect's own rules*. It becomes a fence only when hand-translated to a
  cfdb cypher rule or an `arch-check.sh` grep.
- **10 specs already carry an "Operational invariants" harvest section**
  (brief_contract, spawner, brief_state_stream, repo_materialization,
  brief_classification, profile, brief_workspace, brief_lifecycle,
  tool_pack, target_repo). **Only `spawner.md` carries a "Fence-rule
  roadmap"** that maps invariants → named cypher rules
  (`spawner.md:270-287`). `brief_lifecycle.md` has the **most** h4
  invariant sections (11) and **no roadmap at all** — its invariants are
  harvested into prose and then orphaned.
- **14 cfdb ban rules**; **8 grep fences in `arch-check.sh`** (the brief
  said 6 — it's grown: reaper-conn, projector-conn, RoleStarted-emit,
  dream_listener-no-XADD, dream_listener-triggers-emit, synthesize-non-
  async, plus the two original `scripts/arch-check.sh:50-144`).
- **No spec owns "the daemon run-loop."** No `specs/concepts/*.md` H1
  declares the daemon/dispatcher/run-loop as a bounded context (grep of
  all 36 H1s returns NONE). `brief_state_stream.md` owns the *storage
  substrate*, `brief_lifecycle.md` owns the *pure FSM table* — explicitly
  "Wall-clock time, persistence, agent dispatch, and human notification
  are layered by the daemon caller" (`brief_lifecycle.md:26-27`). The
  daemon is the unowned glue.

## 1. Who OWNS the concept "behavioral invariant"? — IT IS ALREADY A SPLIT-BRAIN

This is the central DDD finding. A behavioral invariant today exists in
**three representations across three tools, with no single owning context
and no canonical resolver**:

| Representation | Lives in | Owned by | Gate |
|---|---|---|---|
| **spec prose** (`#### Operational invariants`) | `specs/concepts/*.md` h4 | graph-specs *nominally* — but the dialect IGNORES h4 (`dialect.md:27`) | none |
| **ban rule** (negative) | `.cfdb/queries/*.cypher` | cfdb | CI |
| **fence** (grep) | `scripts/arch-check.sh` | bash | CI |

These are not three views of one concept resolved by one owner — they are
**three independently-authored artifacts that must be kept in sync by hand**.
That is the textbook **split-brain**: two (here, three) resolvers for one
concept, "one future bug" per CLAUDE.md's split-brain test.

**The vocabulary is also a homonym tangle.** "concept" (a graph-specs h2 ⟺
pub-type), "invariant" (a prose bullet under h4), "ban rule" (a cypher
file), "fence" (a grep) — these words are used as if interchangeable in the
doctrine but denote four different artifacts at four different enforcement
strengths. `architectural-control-loop.md:30-33` conflates them ("The
fences must be structural: encoded in `specs/` ... and `.cfdb/queries/`").
A spec h4 bullet is NOT structural — the dialect ignores it. Calling it a
"fence" is the homonym that lets harvested-but-unfenced invariants masquerade
as enforced.

**Traceability is broken in the back-direction too.** Of 14 cypher rules,
only **6 cite an owning `specs/concepts/*.md` section**; 8 cite only a
council synthesis or a `feedback_*` memory (e.g.
`arch-ban-phase-name-strings.cypher:11` cites `council/.../synthesis.md`,
not a spec). So even where a fence exists, you cannot mechanically answer
"which bounded context owns this rule?" There is no edge from rule → owning
context for >half the rules.

**DDD verdict on Q1:** "behavioral invariant" is currently **owned by no
single context and duplicated across three tool vocabularies**. Any
resorption mechanism MUST first make ONE artifact the canonical owner and
make the other two *derived/linked*, never co-authored.

## 2. Is per-module "harvest" the right aggregate boundary? — NO, NOT FOR daemon.rs

The spawner harvest worked because **spawner.md is one bounded context =
one file = one aggregate** (`spawner.md:10-12` "The bounded context that
owns *running a single role inside a container substrate*"). The harvest
boundary coincided with the context boundary. Clean.

`daemon.rs` is the opposite. A single 2643-LOC file is the glue that wires
**at least six bounded contexts**. Concretely, its private fns and stream
keys fingerprint to:

| daemon.rs verb / stream | Owning bounded context (spec) | file:line |
|---|---|---|
| FSM driving, `:state`/`:trace`, `read_walking_view`, `await_fsm_settled` | brief_lifecycle + brief_state_stream | `daemon.rs:947,1023` |
| `agentry:briefs` XADD, dispatch, `mint_permit` | spawner + permits | `daemon.rs:2464` |
| `dol_on_brief_terminal`, `on_all_children_resolved`, `children_all_shipped`, `agentry:meta_verdict:emitted`, `:children_pending/_verdicts` | **dreaming** (dream-on-loss / MetaCaptain composition) | `daemon.rs:2043,2095,2349` |
| `resolve_repo_for_brief`, `fetch_brief_profile` | repo_materialization + profile | `daemon.rs:2497,2551` |
| `finalize_shipped_team`, `compose_verdict_parts`, `agentry:verdicts` | outcome | `daemon.rs:1826,2292` |
| `resolve_rework_target`, `downstream_subdag`, `inbound_satisfied` | brief_lifecycle (walker) | `daemon.rs:2417,2427,2451` |

A "harvest daemon.md" aggregate would **cut across all six contexts**,
creating exactly the shared-kernel-by-accident that DDD warns against: a
single doc co-owning concepts that six ratified specs already own. That is
**concept duplication** — the dreaming-composition invariants would now be
described in both `dreaming.md` AND a new `daemon.md`, and they WILL drift.

**The aggregate boundary must follow the bounded context, not the file.**
The harvest unit is the **context** (the spec), not the module. daemon.rs's
invariants must be **attributed to their owning spec** and harvested THERE:
the `dol_*` invariants into `dreaming.md`'s harvest section, the
`finalize_shipped_team` invariants into `outcome.md`, the walker invariants
into `brief_lifecycle.md`. The file is just where the code happens to sit;
the context is who owns the contract.

This also means: **the daemon needs decomposition before/with harvest, not
instead of it.** The reason daemon.rs has 0 pub types is that it never had
a context of its own — it is six contexts' adapters tangled in one file.
The right move is to extract the dispatch/reaper/projector/idle-tracker
concerns into modules each *conformist to* one owning context, leaving a
thin run-loop. But that is a clean-arch/rust-systems call; my DDD constraint
is only: **do not create a `daemon` bounded context to absorb the orphans.**
Glue is not a context.

## 3. Split-brain / duplication / parallel-implementation risks in ANY approach

Hunting the four failure modes the operator named, across resorption
approaches:

- **Vertical split-brain (same concept at two layers):** The live risk is
  encoding a behavioral rule as BOTH a spec h4 invariant AND a cypher rule
  AND a grep, with no link asserting they're the same rule. Today
  `brief_lifecycle.md:392-409` describes the "FSM rejects no events
  silently" + late-event invariants in prose; if a harvest then writes a
  cypher rule for them without a back-link, a future edit to one drifts
  from the other. **Mitigation: a rule MUST cite the owning spec h4 anchor;
  a spec h4 invariant that IS fenced MUST name its rule. Bidirectional, and
  CI-checkable (see §5).**

- **Horizontal split-brain (one rule, two contexts):** The biggest risk in
  a daemon harvest. If "every spawned container carries label
  `agentry.brief`" is fenced once for the spawner (it is —
  `arch-ban-inline-brief-label.cypher` → spawner.md) and *again* in a
  daemon harvest because daemon.rs's reaper also reads that label, you get
  the same invariant owned by two contexts. **Mitigation: the reaper is a
  CONFORMIST consumer of the spawner's published label vocabulary — it must
  not re-own the label invariant. Attribute it once, to spawner.md, and let
  the reaper conform.** `arch-check.sh:50-67`'s reaper fence already lives
  in a grey zone here — it fences a daemon.rs data-flow constraint (#748
  dedicated-connection) that is arguably owned by brief_state_stream, not by
  a daemon context.

- **Concept duplication:** The Verdict/Outcome family is the cautionary
  exemplar of how to do this RIGHT, and the trap if done wrong. Today:
  `VerdictKind`+`Verdict` (outcome.md:12,25), `EventVerdict`
  (agent_contract.md:9), `Outcome` (registry.md:239), `AgentOutcome`+
  `RunOutcome` (spawner.md:73,130) — **five names, four contexts,
  deliberately distinct**, and CLAUDE.md's spec-first section names this
  exact pair (`EventVerdict` vs `VerdictKind`) as doctrine-correct
  separation invisible to a code-only sweep. A verb-coverage harvest that
  scans `fn` signatures and sees "Verdict" five times could "helpfully"
  propose unifying them — that would COLLAPSE a correct bounded-context
  boundary. **Mitigation: any verb/type-coverage scanner MUST read the
  spec H1 + "Distinct from" callouts before flagging a homonym, exactly as
  CLAUDE.md's spec-first discipline §3 requires. The scanner is a homonym
  *detector*, never a homonym *resolver*.**

- **Unabstracted parallel implementations:** The three-tool sync problem IS
  this failure mode at the meta level — spec prose, cypher, and grep are
  three parallel encodings of "behavioral invariant" with no shared
  abstraction. **Mitigation in §4/§5: one canonical record per invariant,
  the other representations DERIVED or LINKED, never hand-duplicated.**

## 4. What I would do — the mechanism (DDD-shaped)

**Principle: make the spec h4 invariant the single canonical owner of a
behavioral invariant, and make every fence a typed, back-linked *projection*
of exactly one canonical invariant. No invariant without an owning context;
no fence without a canonical invariant; no canonical invariant silently
unfenced.**

Concretely:

1. **Promote the harvest section to a typed, anchored ledger PER SPEC.**
   Each `#### Operational invariants` bullet gets a stable anchor id, e.g.
   `INV-spawner-canonical-container-name`. The id encodes the **owning
   context** (the spec basename) in its prefix — so ownership is mechanical,
   not prose. This kills the "8-of-14-rules-cite-no-spec" traceability gap:
   a rule's filename or header MUST name the `INV-<context>-*` it projects.

2. **Add a `#### Fence status` line per invariant** with exactly one of:
   `fenced: <rule>` | `fenced: arch-check.sh:<anchor>` | `prose-only:
   <reason>`. This makes "harvested but not yet enforced" a **first-class,
   greppable state** instead of an invisible gap. Today you cannot
   distinguish "we decided this is inherently prose-only" from "we forgot to
   write the rule." brief_lifecycle's 11 invariants are all in the second
   bucket and nobody can tell.

3. **One owning context per invariant — enforced by the spec-first
   discovery already in CLAUDE.md.** Before a daemon.rs invariant is
   harvested, run the 4-step spec-first discovery (graph-specs check →
   grep specs → read H1 → cite ownership). The invariant lands in the
   owning context's spec, NOT in a daemon.md. The dol_* invariants → 
   dreaming.md; finalize_shipped → outcome.md; walker → brief_lifecycle.md.

4. **The daemon decomposition is a precursor, not a substitute.** Because
   daemon.rs is six contexts' adapters in one file, harvesting its verbs
   in place would attribute them to a context that doesn't exist. The lean
   move: each concern (dispatch / reaper / projector / idle-tracker /
   dol-composition) becomes a module that is **conformist** to its one
   owning context. Then each module's invariants harvest cleanly into the
   already-existing owning spec. (HOW to decompose is clean-arch/rust-
   systems' call; my only DDD constraint: no `daemon` context absorbs the
   orphans.)

5. **Extend graph-specs to Level-3 (Relationship) for the verb layer — or
   accept grep as the honest fallback and make it traceable.** The real gap
   is that graph-specs checks type *vocabulary* but not *verbs*
   (fn/impl/transition/data-flow). Two honest options, DDD-neutral on which:
   (a) push graph-specs toward signature/relationship equivalence so a
   spec's declared `- emits: BriefEvent::RoleStarted` edge is diffed against
   code; or (b) keep grep but require every grep fence in arch-check.sh to
   carry an `# INV-<context>-<anchor>` comment linking it to its canonical
   invariant. Either way the invariant stays owned by one context.

## 5. The CI-checkable closure (the part that makes it self-enforcing)

A new arch-check.sh stage (or cfdb rule once it can read spec h4 anchors):
**every `INV-<context>-*` anchor with `fenced: <rule>` must point to a rule
that exists AND that rule must back-cite the same anchor; every rule must
cite an `INV-<context>-*` that exists.** This is the bidirectional link that
turns "three parallel hand-synced encodings" into "one owner + derived
projections with a referential-integrity check." It directly fences the
top split-brain risk from §1. It is itself a *negative* invariant
("dangling invariant↔fence link = violation"), so it fits cfdb's ban-rule
shape and dogfoods the very pattern it enforces.

## 6. Dogfooding-first-class — DDD verdict: YES, but with a hard boundary

Resorbing this debt THROUGH agentry's own fleet (briefs dispatched into a
topology that runs the harvest + fence-authoring) is a **clean bounded-
context design IF AND ONLY IF the fleet is a CONFORMIST consumer of the
spec/cfdb contract, never a co-owner of it.** The line:

- **Clean:** a brief reads `specs/concepts/X.md`, proposes an
  `INV-X-*` invariant + a cypher rule, and the human/officer ratifies. The
  fleet is *executing* the architectural-control-loop
  (`architectural-control-loop.md`), which is published-language: the loop
  publishes the spec/cfdb vocabulary; the fleet consumes it. The
  brief_lifecycle → dreaming Context Mapping (`brief_lifecycle.md:523-539`,
  pattern `published_language`) is the exact model — and notably it was
  itself authored to keep the dependency direction downstream→upstream.

- **The invitation to disaster:** letting a fleet brief *edit the dialect,
  the graph-specs gate, or ratify its own cypher rule* — i.e. the system
  redefining the concepts it is checked against. That collapses the
  X-ray/vaccine separation (`08-...md:11`): cfdb detects, graph-specs
  prevents, and a human/architect ratifies. If the dreaming/meta-captain
  loop both *detects* drift AND *authors the rule that defines drift* AND
  *ratifies it*, the three roles fuse and the bounded context that owns
  "what counts as drift" becomes self-referential. CLAUDE.md's spec-first
  discipline already forbids this in spirit ("Human directs, fleet
  implements"; `feedback_human_directs_fleet_implements`).

- **DDD requirement for first-class dogfooding:** the resorption topology
  must have an explicit **ratification node owned by a context OUTSIDE the
  dreaming loop** (the human, or a council node), and the fleet's output is
  a *proposed* `INV-*` + rule that is INERT until ratified — exactly like a
  spec with `status: draft` (`architectural-control-loop.md:216-220`)
  suppresses gate failures until `status: ratified`. Dogfood the
  *detection and authoring*; never dogfood the *ratification*. With that
  boundary, dogfooding is first-class and clean. Without it, the system
  redefines its own concepts and the whole control loop becomes a
  tautology.

## 7. One-paragraph synthesis

The behavioral-drift debt is, in DDD terms, a **missing owner + a three-way
split-brain**: "behavioral invariant" is co-encoded as spec-prose / cypher /
grep with no canonical owner and broken bidirectional traceability, and the
worst-drifted file (daemon.rs) is **unowned glue spanning six contexts** that
graph-specs cannot even see because it has zero pub types. The fix is NOT a
per-module daemon harvest (that would forge a fake `daemon` context and
duplicate six contexts' concepts); it is to **attribute each invariant to
its owning spec, give it a typed `INV-<context>-*` anchor, make "fenced vs
prose-only" a first-class greppable state, require bidirectional rule↔
invariant links checked in CI, and decompose daemon.rs so each concern
conforms to one owning context.** Dogfood the detection/authoring through
the fleet, but keep ratification in a context outside the loop so the system
never redefines the concepts it is judged against.
