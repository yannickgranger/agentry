# RFC — Agent accountability by daemon re-execution (position-stripped briefs as a consequence)

> **Revised spine — read §0 first; it governs.** The core is NOT
> position-stripping. It is **accountability by re-execution**: every agent's
> output carries a re-runnable evidence trail the **daemon re-executes**, so no
> claim is trusted and **no human is in the loop** — the bottleneck becomes CPU,
> not attention, which is what lets one orchestrator run **50+ projects**.
> Position-stripping (the original title, §§1–16) is one *consequence* — a
> position is a fact; facts are carried as queries. §16's verification found the
> positionless framing fixes only the *non-dominant* #1624 failure; §0's
> Captain-accountability gate fixes the dominant one (an approximative brief
> handed to the coder).
>
> **§0 is now itself council-ratified — see §16 (AUTHORITATIVE for §0).** The
> accountability-spine council (2026-06-06, unanimous, no dissents) ratified §0
> *as amended by §16 R1–R8*; where §0's original prose below differs from §16,
> §16 governs. The two load-bearing corrections to read §0 through: §0 is
> realized by **EXTENDING `Assertion`/`AssertionAnchor` + reshaping `Citation`,
> never a new `GroundedFact` type** (R1), and the daemon re-execution lives in
> **gate-6 anchor resolution, not the captain-side freshness gate**, with a
> typed position-free query and a `FactAbsent`/`ToolUnavailable` split that
> makes "auto-reject on non-reproduction" actually buildable (R2/R3).
>
> Status: **COUNCIL-RATIFIED (ACCEPT-WITH-AMENDMENTS)** — 4-lens unanimous, no
> standing dissents, 2026-06-06. Reality-stress-hardened (§11) + council-
> deliberated (§14). Ratifies the DESIGN; implementation gated on blockers B1
> + B2 (§14). Author: Captain. Surface: the brief schema (`orchestrator-types`),
> the coder prompt (`agentry_role_runtime::prompt::build_coder_prompt`), the
> structural index (`cfdb` / `ra-query`), and the brief-authoring doctrine
> (`CLAUDE.md ## Brief discipline`). Does NOT touch graph-specs (kept as the
> bridge) or the existing arch contracts.
> Motivating thread: eight failed dispatch cycles on #1624 (S1 role-classification
> inversion), where the brief pinned positions (`contract.rs:45`, `lib.rs:45`,
> `intake_validation.md:49-51`) that the coder then parroted or fought, and the
> session re-dispatched into the same wall rather than diagnosing it.
>
> **Reading order:** §§1–10 are the initial proposal; **§11** is the reality-
> stress hardening (2 adversarial sub-agents vs the real tree); **§§12–13** the
> consolidated design + contested items; **§14 is the authoritative ratified
> ledger** — where §§12–13 differ from §14, **§14 governs**. **§15** is the
> implementation dry-run — it corrects two premises (C1's "parsed not diffed";
> the schema "strip" no-op) and re-orders the work; **§16** is the grounded
> verification council. **§0 (below) is the revised spine and governs over all
> of §§1–16** — read it first.

## §0 — Revised spine: accountability by daemon re-execution (no HITL, fleet scale)

The fleet must run **50+ projects with no human in the loop**. That requirement,
not position-stripping, is the spine. An agent is accountable iff its claims are
**falsifiable by re-execution** — and re-execution is what removes the human.

### §0.1 — The disease, stated correctly (not reduced to file:line)

Two agents, one failure (the third, the mechanical reviewer, is out of scope):

- **Captain** — paraphrases the issue into verbs without touching the territory
  it owns (the code, the specs). The brief is *approximative*; it "acts as
  coder" because the only way to make an un-grounded brief concrete is to **guess
  the code**.
- **Coder** — treats the brief as ground truth (*oracle*), never reconciling
  against the tree.

The grounding STEPS already exist — the Captain runs a **grounding pass** (the
native `captain ground` surface; the host-side `/discover` skill is merely one
Claude-Code way to drive it, **not** an agentry mechanism — §16 R7), the coder
has a recon phase. The failure is they are **performed without being true**: a
plausible discovery, a recon that echoes the brief. Grounded prose and
fabricated prose are **surface-identical** — you cannot catch the gap by reading
the artifact. So accountability cannot be "review the brief"; it must be
mechanical.

### §0.2 — The mechanism: a fact is accountable iff falsifiable by re-execution

No bare assertions. Every grounded fact is a triple
**`(claim, query, captured_result)`**, where `query` is a *deterministic* tool
call (`rg` / `cfdb` / `ra-query` / `graph-specs`). The **daemon re-runs the query
and compares** to `captured_result`. A true fact reproduces; a fabricated or
stale one does not. The difference is mechanical, not editorial — it needs no
human reader. **The fact and its verification are the same object.**

> **§16 R2 narrows "deterministic tool call":** the `query` is a **typed,
> closed, position-free `QueryKind`** the daemon owns the template for (the
> brief supplies typed operands only, naming an allowlisted tool —
> `rg`/`cfdb`/`ra-query`/`graph-specs`); the compare is **structural —
> "claim still holds against the SHA-pinned snapshot"**, never exact-match of
> stdout, never against live HEAD; and non-reproduction **splits** into
> `FactAbsent` (tool ran, fact absent over a valid snapshot → reject) vs
> `ToolUnavailable` (infra → bounded retry → fail-open). Without that split,
> "auto-reject on non-reproduction" is unbuildable on the existing fail-open
> substrate (it cannot tell fabrication from an infra flake).

### §0.3 — Per-agent accountability contract

**Captain.** The brief's discovery is a set of `(claim, query, result)` triples;
verbs are derived from and cite them. At intake the **daemon re-executes every
triple** and auto-rejects (`rework_needed: stale-or-fabricated-fact <id>`) any
that does not reproduce — widening the existing
`captain_freshness` / `run_verb_freshness_gate` from "the refs exist" to "every
fact reproduces." A brief with verbs but no reproducing discovery is
approximative *by construction* → not dispatchable. The Captain runs
**unattended** because its output is self-checking; "acting as coder" has no slot
— only facts that reproduce, never imagined code.

**Coder.** The recon phase emits a **reconciliation table BEFORE the diff** — one
row per brief-fact: `(brief asserts X, coder's own query against /workspace,
result, CONFIRM | DISAGREE)`. The daemon re-runs the coder's queries; a recon
with **no independent queries** (pure echo of the brief) or non-reproducing
queries is un-grounded → the diff is not accepted. The coder cannot oracle-parrot
without leaving a re-runnable trail proving it queried the *tree*, not the brief.

> **§16 R1/R3 correct the realization:** this is **not** a new `GroundedFact`
> schema type — the triple already exists as `contract::Assertion` /
> `AssertionAnchor`, daemon-re-executed at **gate-6** (`validate_intake_full` →
> `anchor_resolver::resolve_cfdb_anchor`). The Captain side EXTENDS `Assertion`
> with a `Premise|PostCondition` scope (premise replayed at intake/base-SHA) and
> `AssertionAnchor` with position-free `Rg`/`RaQuery` variants; the coder side
> reshapes `recon::Citation` to carry a re-runnable query+result. The
> re-execution home is **daemon gate-6**, not the captain-side
> `run_verb_freshness_gate` (that stays an optional pre-submit early-warning).

### §0.4 — Disagreement self-adjudicates (the no-HITL core)

When a recon row is **DISAGREE**, the daemon re-runs BOTH the brief's query and
the coder's query against the current tree. The **code-side query (coder, against
`/workspace`) is ground truth → it wins**; the brief/spec auto-reconciles (the
two-way rule); the coder proceeds. This **replaces** the current
`CoderDisagreed → Walking{OperatorDecision}` HITL escalation (`lifecycle.rs:481`)
for *factual* disagreements. Only a **semantic** conflict — both queries
reproduce, the intents contradict — escalates, and that is one of the three
standing critical-problem classes: rare, and flat in project count.

### §0.5 — Why this is the no-HITL / 50-project substrate

Three HITL bottlenecks are removed: (1) "the dispatching Captain is the only
barrier" (intake-fence doctrine) → **daemon re-execution**; (2)
`CoderDisagreed → OperatorDecision` → **mechanical adjudication**; (3) human
review of briefs/diffs → **gone** (self-checking). The bottleneck moves from
human attention (`O(1)` — fixed, scarce) to **CPU** (`projects × briefs ×
queries`, on machines). Human load collapses to `O(genuine-semantic-conflicts)`
— rare and flat in project count. That is the unlock: one orchestrator holds 50+
projects because every agent (the Captain included) is accountable to a
re-runnable trail the daemon checks, so none needs a human watching it.

### §0.6 — Positionless (§§1–16) is a special case

A position is a fact; under §0.2 a position is never asserted, only carried as a
query the daemon/coder re-runs — so position-stripping falls out of the general
mechanism **for free**, without the §14/§15 relational-edge substrate (the
~400–500 LOC `graph-specs-rust` fork + the ~78-bullet migration), which §0 makes
**optional, not load-bearing**. And §0 fixes what positionless did not (§16): the
dominant #1624 failure was the Captain dispatching an unsatisfiable, ungrounded
brief — §0.3's intake re-execution rejects it *before the coder ever sees it*.
§§1–16 stand as the ratified analysis of the position sub-case; **§0 governs.**

> **§16 R5 corrects the causality:** position-free queries are a
> **precondition** of §0's deterministic compare-step (R2), **not** a free
> consequence of it — §0 *abandons* concept-resolution-from-spec-edges (so the
> B2 graph-specs-rust fork + the C3 49-spec backfill are confirmed **off the
> §0 critical path**, superseding §14's "gated on B1+B2"), it does not derive
> the edge substrate "for free."

### §0.7 — Actionable, agentry-self only (no separate-repo dependency)

1. `GroundedFact { claim, query, result }` in the brief schema
   (`orchestrator-types`); verbs cite fact-ids.
2. Daemon intake re-executes the triples (extend `run_verb_freshness_gate`) —
   auto-reject on non-reproduction.
3. Coder recon emits the reconciliation table; daemon re-runs the coder's queries
   — reject on no-trail / non-reproduction.
4. Factual `CoderDisagreed` self-adjudicates by re-execution (code-side wins);
   retire the `OperatorDecision` escalation for factual rows.

None require the `graph-specs-rust` fork or the edge backfill — they are
`orchestrator-types` + daemon-intake + `build_coder_prompt` changes, all
agentry-self.

> **§16 R1 supersedes item 1's "new `GroundedFact` struct":** these four
> actionables are realized as **EXTEND deltas on existing types, with zero new
> top-level kernel type** — `Assertion` gains `scope` + `captured_result`,
> `AssertionAnchor` gains `Rg`/`RaQuery`, `recon::Citation` is reshaped to carry
> a query+result, and the gate-6 resolver gains the `FactAbsent`/`ToolUnavailable`
> split. A fresh `GroundedFact` type would be a split-brain against `Assertion`
> (and a homonym of `Citation`). See §16's teeth map for the EXTEND set.

## §1 — The defect: the verb is a frozen positional assertion

A brief verb of the form *"CREATE `AnchorKind` at `contract.rs:45`"* is a **fact
about code, frozen at authoring time.** It decays: by the time the brief is
dispatched, the line has moved, the neighbour was renamed, the signature
changed. Every recurring failure in the dogfood record reduces to **an agent
trusting a decayed positional fact**:

- **Captain pins `:45` from stale memory** — its "implementation bias / laziness"
  is precisely *asserting a position it never verified against the live tree*.
  The Captain is spec-centric and structurally distant from the code
  (`CLAUDE.md ## Captain role`); a position is exactly the thing it is least
  equipped to assert, yet the verb format invites it to.
- **Coder parrots `:45`** instead of resolving it — the coder-as-oracle failure
  (#1569). An imperative positional list reads as a checklist to satisfy
  verbatim, because at the token level *a precise verb IS an instruction*.
- **Coder counters *"it's `:51`, not `:45`"*** — the decay surfacing as
  **positional noise**. The "perpetual disagreement" channel is clogged with
  `n-vs-p` corrections that carry no design signal.
- **Fences mop up the wreckage** post-hoc (orphan-pub gate, gate-collision,
  3-strikes), and **token-discovery** (the coder reading whole files to
  re-derive structure) is the expensive substitute for a fact nobody held.

One root under all of it: **somebody asserted a position.** Positions belong to
the code-owner and are only true *now* — they cannot be stated ahead of time,
only **resolved at the moment of use**. Fences and token-discovery are both
expensive symptoms of the same absence: there is no shared, live, authoritative
model of *where things are* that both owners reference. So the Captain guesses
(stale), the coder re-derives (sweeps), and the fences catch the fallout.

## §2 — Two owners, two coordinate systems, one bridge

The cure is not another fence. It is a **reassignment of authority by coordinate
system**, so that the errors become *unrepresentable* rather than *caught*.

| Owner | Coordinate system | Decays? | Source of truth |
|---|---|---|---|
| **Captain** (spec owner) | **Concepts** — `## AnchorKind`, an invariant, a boundary, an edge to another concept | No | `specs/concepts/*.md` |
| **The tree** (code owner) | **Positions** — file : line : signature | Yes (every commit) | the live structural index (`cfdb` / `ra-query`) |
| **graph-specs** (the bridge) | concept-heading ⟷ pub-type | — | guarantees every concept the Captain names *resolves* to a real position |

graph-specs is **not a fence** in the sense this RFC retires — it is the
*equivalence* that makes a concept name resolvable to a position. It stays.

## §3 — Principle

1. **Positions are never asserted, only resolved.** No agent states a `file:line`
   ahead of use. The code-owner resolves it live at the moment of edit.
2. **Illegal (positional) states are unrepresentable — a type, not a fence.**
   The brief schema has *no `file` / `line` / signature field*. The Captain
   cannot pin `:45` for the same reason it cannot pin a colour: there is no
   slot. (A fence rejects bad values at runtime; a type makes them un-writable —
   *make illegal states unrepresentable*, the principle this codebase already
   runs on.)
   > **Corrected by §15 P2:** this is already true *by construction* — the
   > `Brief` type carries no positional field and `payload` is opaque JSON, so
   > the positional leak lives in the prose `issue_body` string the type system
   > cannot reach. The discipline is therefore enforced by **prompt + doctrine**
   > over that string, NOT a new type slot — unless `issue_body` verbs are
   > promoted to a typed `Vec<Verb>` (a larger change this RFC does not scope).
3. **Discovery-by-reading → resolution-by-query.** The coder does not sweep
   files to re-derive structure; it issues one cheap structured query against
   the live index per concept it must touch, and reads *only* the lines it
   edits, located by the index.

## §4 — The brief becomes relational

A brief carries exactly: **intent + concept-references + edges + boundaries +
invariants.** Never a position. The verbs (`CREATE | DELETE | REPLACE | UPDATE |
MOVE`) are re-read as **operations on the concept graph**, not on the file
system:

| Verb | Concept-graph operation | What the coder resolves |
|---|---|---|
| **CREATE** | add a node + its edges | the node's *neighbours* (existing concepts it attaches to) |
| **DELETE** | remove a node | the node's own position + its callers |
| **REPLACE / MOVE** | re-point an edge from concept-A to concept-B | both A and B (existing) |
| **UPDATE** | change a node's invariant | the node's position |

Example (the real #1624 CREATE):

> `CREATE AnchorKind` — payload-free **discriminant of `AssertionAnchor`**,
> **owned by `brief_contract.md`**, with `kind()` as **single source of truth**.

Three edges, zero positions. Everything the old verb smuggled positionally is
now a *relationship*, which is the Captain's native (cheap, bounded) layer.

## §5 — Resolution semantics (the heart)

### MODIFY — resolve the concept

The concept backs an existing pub type. graph-specs → pub-type → `cfdb` →
position → edit the resolved lines. Nothing to parrot (the brief holds no
facts), nothing to disagree about positionally (it asserts no position).

### CREATE — resolve the neighbours, not the new thing

A new concept has no position, but its **neighbours do**, and the spec declares
the edges. The coder resolves the neighbours, reads *only* them (bounded by the
index — never a sweep), and derives:

- **WHERE** — from the neighbours' resolved positions + the edge (`discriminant
  of X` → beside X; `owned by context Z` → Z's crate).
- **HOW** — from the neighbours' shape + the edge semantics (`discriminant of
  AssertionAnchor` → an enum mirroring its variants; `port for Y` → a trait with
  the methods Y implies).

A strict, always-terminating precedence for WHERE:

1. **Attaches to existing concepts** → resolve neighbours, derive from edges. *(common)*
2. **Co-created with siblings in one slice** → the small new sub-graph shares at
   least one edge to existing ground (the context/crate that owns them, which
   exists).
3. **Greenfield bootstrap** → the **naming convention** turns the concept name
   into the position (screaming architecture: module named for the concept).
   *(rarest — CREATE is already the rarest decision.)*

The graph-specs hard-coupling holds: a new top-level pub type and its `##`
heading land in the same PR; the heading pre-exists in `specs/drafts/`
(gate-ignored) and the slice promotes it into the owning concept doc *with* the
type.

A concept authored with **no edges** is unplaceable — the coder cannot resolve a
neighbour — and *that surfaces as tension*, not a parroted guess. An edgeless
concept is almost always not a real concept; the model makes that defect loud.

### DELETE / MOVE / cross-cutting

- **DELETE** (#1627): resolve the concept's position + its callers via the
  index, remove. Any accompanying fence (the `no-role-name-literal` cfdb rule)
  is a *new invariant-concept*, authored relationally and realized in the same
  slice.
- **MOVE / REPLACE** (#1625/#1626): re-point an edge between two existing
  concepts (`coder sub-events key on DoneReason.cause, not role_kind`). Both
  endpoints resolve.
- **Cross-cutting sweep** (one concept, 50 call sites): resolve the callers via
  the index, edit each. This *scales better* than pinning 50 lines — no sweep,
  no decay across 50 frozen facts.

## §6 — The live index is load-bearing (this is where the effort goes)

The model trades fences + discovery for **one** dependency: the structural index
must be **fresh at resolution time**. A *stale* `cfdb` is worse than none — it
re-becomes the `:45` oracle, just centralized, and reintroduces every decay
failure this RFC removes. The known staleness of the daemon cfdb cache
(`feedback_daemon_cfdb_cache_stale`) is therefore not a side-issue — it is the
**critical path**. The investment this RFC asks for is not new fences; it is:

- `cfdb` (and the `ra-query` surface) become a **live resolution substrate**,
  fresh per brief at resolution time (incremental maintenance, or fast
  re-extract gated on HEAD), not an ad-hoc discovery dump the coder primes by
  reading.
- The coder prompt (`build_coder_prompt`) hands the coder a **live-index handle +
  the concept-refs**, and instructs *"resolve these concepts against the live
  tree"* — not *"execute these verbs"*.

## §7 — What is deleted, what stays

**Deleted (or never built):**

- Positional content in the brief — **but see §15 P2**: the schema has no
  positional *field* to delete; positionality lives in the opaque prose
  `issue_body`, so the lever is **prompt + doctrine**, not a schema-type change.
- The Q2 fences this seam was going to need: pre-dispatch gate-collision scan,
  intake code-altitude regex fence, mechanical 3-strikes STOP. They were nets
  for a fish that can no longer enter the water. *(The 8-cycle gate-collision
  cannot recur: the Captain never named `ValidateIntakeFull`'s position, so it
  cannot pin a collision; the coder resolves the live pub surface and sees the
  orphan itself — a semantic signal back to the spec, not a verb to re-tweak.)*

**Stays:**

- **graph-specs** — the bridge, not a net.
- The existing arch contracts (clean-arch / screaming-architecture / cfdb
  fences) — they *define* the conventions resolution relies on (the naming
  convention that places greenfield concepts is the architecture).

## §8 — The tension channel, purified

With no position asserted anywhere, the only disagreements that can cross the
seam are **semantic**: "the spec says this new concept is a discriminant of X,
but X's shape can't support that," or "the tree has outgrown this concept's
boundary." These are the disagreements worth having; they route **back to the
spec owner as corrections** (the two-way reconciliation already in doctrine —
`CLAUDE.md ## Spec-first discipline`, "two-way"). The "perpetual disagreement"
stops being `n-vs-p` noise and becomes the spec-owner / code-owner tension the
operator asked for — productive, because it is purely about *meaning*.

## §9 — Scope, non-goals, migration

**In scope:** every **concept-bearing** change — a change where some concept is
created, deleted, re-pointed, or has its invariant altered.

**Out of scope (explicit):** **pure-mechanical refactors with no concept change**
— file splits, renames, dedup, type-strengthening. These retain the
**Mechanical-shape path** (`TaskShape::Mechanical`, per `brief_classification.md`;
the host-side `/fix-mechanical` skill is one Claude-Code way to drive it, not an
agentry mechanism — §16 R7. This substitution applies to every `/fix-mechanical`
mention in §§9–12 below.) and *may* carry positional instructions, because there is no semantic intent for
a position to corrupt — *the position IS the intent* (moving bytes is not a
concept). The dividing line is the one question: **does this change a concept?**
Yes → position-stripped relational brief. No → `/fix-mechanical`. The historical
danger was *mixing* them — pinning positions inside a concept brief. Keeping them
separate makes each clean.

**Migration:** (a) tighten the coder prompt + doctrine against positional
content in `issue_body` (**§15 P2**: there are no positional *schema* fields to
strip); (b) make `cfdb`
a live resolution substrate; (c) rewrite `build_coder_prompt` as concept-
resolution; (d) rewrite `CLAUDE.md ## Brief discipline` so verbs are concept-graph
operations. Sequenced as vertical slices; the live-index slice (§6) gates the
rest, because resolution without a fresh index is the oracle in disguise.

## §10 — Open questions (to be hardened by reality-stress + dry-run)

- **Index freshness mechanism** — incremental vs re-extract-on-HEAD; cost per
  brief; how the coder is *guaranteed* a fresh handle (not a cached one).
- **Greenfield bootstrap** — when a brief creates the *first* concept of a new
  context, is the naming convention sufficient, or does the Captain still make
  one irreducible placement decision (which is concept-level: "this is a new
  bounded context")?
- **Mechanical/feature mixes** — a slice that is *mostly* concept-bearing but
  needs an incidental file-split to fit under a LOC ceiling. Does it split into
  two briefs, or does the coder own the incidental mechanical part?
- **Multi-concept co-creation** — the recursion in §5.2: is "at least one edge
  to existing ground" always true, and what happens if it is not?
- **Resolution failure mid-brief** — a neighbour the spec names does not resolve
  (renamed, deleted by a sibling slice). Is this a hard stop, a re-frame signal,
  or carried as an annotated prior (the `build_coder_prompt` equilibrium)?

## §11 — Reality-stress: findings and required revisions

Stressed by two adversarial sub-agents against the real tree (cfdb 0.5.0 /
ra-query 0.3.2, 43.5k nodes), the four #1624–#1627 slices, and four dispatched
briefs from `.briefs/`. **Verdict: sound-with-caveats.** Directionally right for
the clean majority — and there is an **existence proof**:
`brf_work_1606_mission_s2a_repo_inflight_index_v2` is a real CREATE+cross-cut
brief *already written position-free* ("this brief pins no expression, binding,
or line"; "sibling of `INV-…-projector-streams-set-bounded`"; "mirror the
`projector:streams` sadd/srem sites"). But the model is **structurally blocked
on a recurring ~40%** — three of the four most-recently-dispatched real briefs
(#1601-sA, #1587 v3, #723) — until the substrate in R3/R4 is built. The
revisions, each labelled with the section it amends:

### R1 — WHERE resolves to the nearest sibling FILE, not the owning crate *(amends §5.1; highest-severity break)*
"Owned by context Z → Z's crate" under-determines: `orchestration.md` owns
`orchestrator-runtime` = **56 files**; a CREATE resolves to a crate with ≥5
plausible neighbour files and the coder guesses — *silently, with no tension
signal*. That relocates the ambiguity from "wrong line" to "wrong file in the
right crate," which is harder to detect and equally wrong. **Revision:** WHERE
resolves via the **nearest resolved sibling concept's file** (`beside
AssertionAnchor` → AssertionAnchor's file). The placement edge is
concept→**module**, never concept→crate. When only the crate-level edge
resolves, that under-determination is itself a re-frame signal, not a guess.

### R2 — Compiler-resolved cross-cuts route to the verifier, not a-priori resolution *(amends §5, §7; the headline weakness)*
The index resolves *"who references X"* but **not** *"which match on X lacks a
`_` arm and won't compile when a variant is added"* — a type-checker fact cfdb
provably does not carry (real case: `EventKind::InfraBlocker`, **38** reference
sites, exactly **3** exhaustive consumers). Pre-resolving is impossible without
compile; sweeping 38 sites is the token-discovery this RFC abolishes. **Revision:**
name the class **compiler-resolved completeness** (add-a-variant,
change-a-signature). The coder edits the concept + the consumers it can resolve;
the **verifier tier** (`reviewer-mechanical`, which compiles) reports the
*bounded* set of exhaustiveness/signature misses; the coder closes them in
rework. Bounded (the compiler names the misses), not a sweep — but the RFC must
stop claiming cross-cuts "scale better than pinning N lines" for this class.

### R3 — Relational edges become a graph-specs-enforced spec element *(the gating precursor; the true critical path)*
The model assumes specs carry machine-traversable edges. Reality: edges are
**prose, sparse, and dangling**. `discriminant-of` appears in **2 of 49**
concept docs and is **absent from `brief_contract.md`** — the flagship
`AnchorKind` example's own home. Three promoted specs
(`brief_classification.md`, `registry.md`, `intake_validation.md`) already
reference `brief_contract.md ## AnchorKind`, a heading that **does not exist**,
and graph-specs doesn't catch it (prose cross-refs aren't walked). Some specs
**leak file names** (`permits.md`: "constructed by `mint_permit` in
`permit.rs`") *because* the structured edge is missing. **Revision:** define a
structured, graph-specs-validated edge syntax (`discriminant-of:`, `owned-by:`,
`beside:`, `port-for:`, `distinct-from:`) — an edge naming `## X` fails the gate
until `## X` exists (no dangling), making the edge the machine-traversable
substrate the coder resolves. Backfill the 49 specs. **The model does not work
until this lands.**

### R4 — Caller-graph completeness, not index-trust *(rewrites §6)*
Two corrections. **(a) Good news that defuses §6's stated critical path:** the
coder's `ra-query` already runs **live against the mounted `/workspace` branch**
(`seed/roles/coder-claude-agentry-v1.json`), so the coder's *local* index is
fresh per-brief — the daemon-cache staleness (#620) §6 feared does NOT bite the
coder's resolution. **(b) Bad news:** completeness is not guaranteed — default
`cfdb extract` emits **zero `CALLS` edges** without `--hir`; `ra-query callers`
**misses macro-capture references** (yg/ra-query#34, proven on `NS`);
`find-canonical`/`list-bypasses` are **stubs**; the coder MCP set has **no
name→position resolver** (`callers` needs a position input). **Revision:** mandate
`--hir` extraction at resolution time, mandate a **grep cross-check** for caller
enumeration (the macro-capture blind class), and **forbid index-only
completeness claims** for DELETE/cross-cut. The substrate is fresh but
incomplete; treat it as a lead, not an oracle.

### R5 — Ceiling-forced splits are concept-MOVEs, not mechanical *(amends §9)*
§9 routes file-splits to `/fix-mechanical`, but a hard LOC ceiling
(`precommit_gate.rs` @ 2100, `spawner.rs` @ 2219) tripped *by adding a new
concept* forces the split into the **same PR** as the new pub-type+heading
(graph-specs same-PR coupling) — two pipelines, impossible. **Revision:** a
ceiling tripped by a new concept is a **cohesion signal** — the module now holds
more than one cohesion unit. The split is a **concept-MOVE** (extract the cluster
the new concept doesn't belong to into its own module), relationally
expressible, riding the same brief/PR as the CREATE. `/fix-mechanical` is
retained only for concept-NEUTRAL splits.

### R6 — Author-intent slots beyond edges; "positionless" = no CODE line *(amends §3, §4)*
Real briefs carry legitimate intent that is neither `:45` nor a structural edge:
**anti-scope** ("do NOT make `PassPlan` pub"), **precedent-pointers** ("mirror
the `shipper-agentry` handling"), **scalar design-constraints** ("`finalize` has
+2 complexity headroom — factor out, don't branch in" — the entire reason #1587
reached v3), and **expected-oracle values** (test assertions). These *dominate*
#723/#1587/#1601-sA. **Revision:** give the brief first-class slots for
*forbidden-edge*, *precedent-of*, and *metric-constraint*; oracle values stay the
coder's (computed by reading the resolved neighbour). And clarify the principle:
*positionless* bans CODE `file:line`; the Captain placing a CONCEPT in the spec
graph (`promote_into brief_contract.md`, after `## AssertionAnchor`) is
legitimate concept-layer work — `file:SECTION` in the spec is the Captain's;
`file:line` in the code is not.

### R7 — Sibling-ordering is a hard intake gate *(resolves §10)*
In a stacked EPIC, a slice may name a neighbour a not-yet-merged sibling will
create (S2 names `AnchorKind` before S1 lands; the consuming specs already
dangle today). Coder live-resolve → empty → hard stop. **Revision:**
dependency-order dispatch becomes a **hard intake gate** — a brief whose named
neighbour concepts don't resolve on its base branch does not dispatch until they
do. Checked at intake (resolve the brief's edges before spawn), so it never
reaches the coder as a mid-brief surprise.

### Readiness
**Not ratify-ready.** Gating precursors: **R3** (graph-specs edge-enforcement +
49-spec backfill) and **R4** (caller-graph completeness). Without a
machine-traversable, non-dangling edge substrate, "resolve the neighbours from
the spec's edges" rests on prose that is 2/49 complete. R2 and R5 are carve-outs
to *specify*, not build. The model's **direction** is validated (B-1606); its
**substrate** is largely unbuilt — and the unbuilt 40% is exactly the cases that
generate the re-dispatch failures this RFC cites as motivation.

## §12 — Consolidated design (post-stress, incorporating R1–R7)

This is the design the council deliberates. §§1–10 are the initial proposal;
§11 the stress findings; this section is the proposal *as revised*. The
load-bearing addition is **structured, gate-enforced relational edges** (R3) —
without them, "resolve the neighbours from the spec's edges" has no substrate.

### §12.1 — Edge syntax in `specs/concepts/` (R3)

Each concept H2 may carry an **edge block** — machine-parseable lines graph-specs
walks alongside the existing heading⟷pub-type check. Edges reference *other
concept headings*, never positions.

> **Corrected by §15 P1:** the deployed `graph-specs-rust` ALREADY parses and
> two-way-diffs edges against code — it is not the parse-only tool a stale
> `dialect.md` describes. B2 reworks that existing machinery into the
> heading-only check below (a semantic fork), not "add a parser."

Example:

```
## AnchorKind
- edge: discriminant-of `AssertionAnchor`
- edge: beside `AssertionAnchor`
- edge: owned-by `brief_contract`
- edge: distinct-from `RoleSpec.role_kind`   # homonym callout, now structured
```

**Durable spec-edge taxonomy** (the relations the coder traverses):

| Edge | Resolves | Used for |
|---|---|---|
| `beside <Concept>` | the target's **file/module** (via live index) | **WHERE** (R1) — placement is the sibling's file, never the crate |
| `owned-by <context>` | the bounded-context crate | WHERE of last resort; if it's the only placement edge → under-determined → **re-frame signal**, not a guess |
| `discriminant-of <Type>` | the target's variants | **HOW** — enum mirroring them |
| `port-for <Concept>` | the target's operations | HOW — trait shape |
| `distinct-from <Concept>` | — | homonym safety (the `RoleSpec.role_kind` collision that bit #1627) |

**graph-specs validation rules (R3):**
1. **No dangling edge** — every edge target must name an existing `##` heading
   (same doc, or qualified `other.md ## X`). This catches today's live bug:
   `brief_classification.md` / `registry.md` / `intake_validation.md` reference
   `brief_contract.md ## AnchorKind`, which **does not exist** — invisible to the
   current prose-blind walk.
2. **Placement coverage** — a concept backing a top-level pub type SHOULD carry a
   `beside` or `owned-by` edge, so WHERE always resolves. *(Strictness is
   contested — see §13 C2.)*

### §12.2 — WHERE / HOW resolution precedence (R1)

**WHERE**, in strict order, always terminating:
1. `beside <Sibling>` → resolve Sibling's position (live index) → **Sibling's
   file**. *(common)*
2. No `beside`; the concept's screaming-architecture module name exists → that
   module.
3. Only `owned-by <crate>` resolves → **under-determined → re-frame signal.** The
   coder does not guess a file inside a 56-file crate; it parks the placement as
   unspecified (the `build_coder_prompt` equilibrium).

**HOW:** `discriminant-of`/`port-for` give the shape from the resolved neighbour;
otherwise the concept-doc prose + the read neighbour. *Positionless* means no
CODE `file:line`; the Captain placing a concept in the spec graph (which doc,
`beside` which heading) is concept-layer work and is legitimate (R6).

### §12.3 — Brief-level author-intent slots (R6)

Durable edges live in the spec; **per-change intent** lives in the brief schema
as first-class slots (never free prose, never positions):

- `precedent_of: <Concept@anchor>` — "implement like this sibling" (the
  `mirror shipper-agentry` move in #1625, the dominant real-brief idiom).
- `forbidden_edges: [<edge>...]` — anti-scope ("do NOT make `PassPlan` pub";
  "do NOT touch `recon_two_pass`"). The negative boundary that dominates safe
  precursor slices (#723).
- `metric_constraints: [<metric op bound>...]` — scalar design constraints
  ("`finalize` complexity must net-decrease"; the entire reason #1587 reached
  v3). Resolved by the live index's `complexity` query, asserted as intent.
- *Expected-oracle values stay the coder's* — computed by reading the resolved
  neighbour, never frozen in the brief.

### §12.4 — Compiler-resolved cross-cuts → the verifier (R2)

A change marked `completeness: compiler-resolved` (add-a-variant,
change-a-signature) is **not** a-priori resolvable: the index answers "who
references `EventKind`" (38 sites) but not "which match lacks a `_` arm" (3).
The coder edits the concept + the consumers it resolves; **`reviewer-mechanical`
(which compiles) returns the bounded exhaustiveness/signature misses**; the coder
closes them in rework. Bounded — the compiler names exactly the misses — not a
sweep. The RFC drops the "scales better than pinning N lines" claim for this
class.

### §12.5 — Ceiling-forced splits are concept-MOVEs (R5)

A hard LOC ceiling tripped *by a new concept* is a **cohesion signal**: the
module now holds >1 cohesion unit. The brief carries a companion
`MOVE <cohesion-cluster> → <new-module>` (a concept-MOVE, relationally
expressible), landing in the **same PR** as the CREATE (satisfying graph-specs'
same-PR type+heading coupling). `/fix-mechanical` is retained only for
concept-NEUTRAL splits. *(When the split is genuinely mechanical with no
extractable sub-concept — contested, §13 C6.)*

### §12.6 — Sibling-ordering intake gate (R7)

At intake, every spec-edge the brief names is resolved against the base branch.
An edge whose target concept does not yet resolve (a sibling slice hasn't
landed) → **`rework_needed: unresolved neighbour <X>`**, never dispatched. This
makes stacked-EPIC ordering a hard gate, not a coder-time surprise — and would
have caught the dangling `## AnchorKind` references today.

### §12.7 — Substrate completeness (R4)

The coder's `ra-query` runs **live against `/workspace`** (fresh per-brief — the
daemon-cache fear is moot for coder resolution). But completeness is mandated:
`--hir` extraction (CALLS edges), a **grep cross-check** for the macro-capture
blind class (ra-query#34), and a ban on index-only completeness claims for
DELETE/cross-cut. The index is a lead, not an oracle.

> **§15 P4:** name→position uses `ra_query_pub_surface`, which is a **crate-dump
> + client-side filter**, not a symbol resolver — sound only for
> *uniquely-named top-level `pub` types*. A non-pub / field / method / variant
> neighbour has **no resolver**; such an edge cannot resolve and MUST surface as
> tension (`CoderDisagreed`), never a silent first-match.

## §13 — Contested items for council

Genuine design forks. The council resolves each (ACCEPT / amend / reject) and
records dissents.

- **C1 — Edge home.** Durable edges as `- edge:` lines in the concept doc
  (graph-specs parses them) vs a sidecar `.edges` manifest vs cfdb-derived.
  Trade: in-doc keeps spec + edges co-located and human-authored; sidecar keeps
  the prose clean; cfdb-derived risks the same staleness as positions.
- **C2 — Placement-coverage strictness.** MUST every pub-type concept carry a
  `beside`/`owned-by` edge (WHERE always resolves, but forces edges onto
  genuinely-rootless concepts) vs SHOULD (advisory; rootless concepts surface as
  re-frame signals)?
- **C3 — Backfill.** Big-bang 49-spec edge EPIC (substrate ready at once, model
  usable immediately) vs incremental zero-baseline per-PR (doctrine-aligned —
  "one rule per PR, no allowlist" — but the model is unusable until the last
  spec is done). The no-baseline rule and the all-or-nothing substrate are in
  direct tension.
- **C4 — The core philosophical line.** Is *"file:SECTION in the spec is the
  Captain's, file:line in code is not"* (R6) a sound boundary, or does
  spec-section placement (`promote_into`, `beside`) slippery-slope the Captain
  back into coding-through-the-spec? This is the seam's central question.
- **C5 — Verifier-routed cross-cuts (R2).** Acceptable bounded rework, or does it
  just relocate the sweep into the verifier and inflate the rework-budget
  (`max=2`) the coder already exhausts?
- **C6 — Mechanical/concept boundary (R5).** Is a ceiling-forced split *always* a
  genuine cohesion event with an extractable sub-concept, or are there forced
  splits with no sub-concept — where the model has no clean home and §9's
  carve-out re-collides with the same-PR coupling?

## §14 — Council deliberation and ratified ledger (authoritative)

**Council:** 4-lens agent team `rfc-positionless-council` — clean-arch,
solid-architect, ddd-specialist, rust-systems (the panel that ratified
RFC-role-classification-inversion). **Process:** independent lens deliberation →
lead merge → convergence round (confirm / final-dissent) → ratification.
**Verdict: UNANIMOUS ACCEPT-WITH-AMENDMENTS. No standing dissents.** Ratifies the
**design**; implementation gated on B1 + B2. This ledger **governs** where it
differs from §§12–13.

### Ratified contested-item ledger

- **C1 — Edge home.** In-doc `- edge: <type> <Target>` lines, extending the
  `- depends on:` precedent (`dialect.md`: "parsed but not diffed today").
  `- edge:` **replaces** `- depends on:` for structural edges — no dual syntax.
  Validation lives in **graph-specs-rust** (a tool, never `orchestrator-types` —
  SDP) and is **HEADING-ONLY** (target `##` existence; **no cfdb / position call
  at check time** — closes the ADP doctrinal cycle).
  > **§15 P1/B2 correction + re-opened decisions:** the deployed
  > `graph-specs-rust` ALREADY two-way-diffs edges (not "parse-only"), so this is
  > a **semantic fork of existing machinery** in the separate `graph-specs-rust`
  > repo (see B2), not a parser addition. Two items the dry-run **re-opened** as
  > Captain decisions, not yet settled: **D1** — extend the wire-pinned
  > `EdgeKind {Implements,DependsOn,Returns}` vs a parallel spec-only edge type;
  > **D2** — "`- edge:` replaces `- depends on:` / no dual syntax" strands ~45
  > live bullets across two CIs, so it needs a migration window (which
  > contradicts "no dual syntax"). C1 is ratified *in direction*; D1/D2 gate its
  > mechanics.

- **C2 — Placement coverage (reconciled split).** The MUST/SHOULD deadlock
  dissolves by separating granularities:
  - **`owned-by <context>` — MUST.** Every concept has exactly one owning
    bounded context; a homeless concept is a split-brain. **Target is a spec
    doc / context, never a crate** (the load-bearing C4 amendment — a crate name
    re-creates the role-classification violation).
  - **`beside <sibling>` — SHOULD.** A rootless concept does NOT fabricate a fake
    `beside` (ISP: a fake edge is worse than none).
  - **Invariant:** `beside X` implies `owned-by X's context` unless explicitly
    overridden; no cross-context `beside`.
  - Under-determined placement → **structured `CoderDisagreed`,
    halt-and-route-back to Captain** — never emit-and-continue, never a silent
    guess, never a gate block (on the existing disagreement wire).
  > **§15 P3:** that wire already exists — `CoderDisagreed` is a first-class FSM
  > event that halts the walker and parks for the Captain decision
  > (`lifecycle.rs:481`). Only the new *triggers* (under-determined placement;
  > ambiguous multi-resolution) are new emit-sites — no FSM / types change.

- **C3 — Backfill (three-stage).** (1) land graph-specs edge-validation in
  **ADVISORY** mode (warn, no CI fail); (2) **incremental** backfill across ~8–10
  PRs **ordered by consumer count** (CRP), each gate-green (edges are
  parsed-not-diffed today); (3) one final PR **flips to STRICT** — the single
  rule, zero-baseline satisfied, **no allowlist ever**. Forcing function: a brief
  naming a concept with no declared `owned-by` fails intake
  `rework_needed: concept-ownership-unspecified`.

- **C4 — The line.** ACCEPT *"spec `file:SECTION` is the Captain's
  (bounded-context placement); code `file:line` is not."* Edge / `owned-by`
  targets name a spec doc / heading, **never a crate or file**. Coder
  name→position via **`ra_query_pub_surface`** then file read — **but §15 P4**:
  that tool is a crate-dump + client filter, sound only for uniquely-named
  top-level `pub` types; non-pub / field / variant neighbours have no resolver
  and surface as tension. `precedent_of` references MUST resolve in the spec at
  intake (closes the smuggling vector).

- **C5 — Compiler-resolved cross-cuts.** ACCEPT verifier-routing
  (`reviewer-mechanical` names the bounded misses). **DROP** the "scales better
  than pinning N lines" claim (quality, not quantity). **Canonical example is
  `TaskShape`** (`kind.rs:38/65`, exhaustive → ~3 bounded errors), **NOT
  `EventKind`** — which has wildcard arms everywhere (`lifecycle_ports.rs:199`,
  `delivery.rs:26`, `projector.rs:175`), so a new variant yields **zero** compile
  errors (factual correction; the §11 "headline weakness" is correspondingly
  smaller). `completeness: compiler-resolved` briefs carry **`max_rework=3`**.

- **C6 — Mechanical / concept boundary.** §12.5 narrowed: a ceiling-split is a
  **concept-MOVE ONLY when the module holds 2+ distinct domain-dependency
  signatures** (mechanical test: do cluster A & B share their full import set?).
  A cohesive single-signature module at ceiling (e.g. `spawner.rs`) → **raise the
  ceiling** (one-rule-per-PR) **OR extract to a PRIVATE helper module** — no
  `pub`/`pub(crate)` type → no `##` heading → no same-PR coupling (the instant a
  type becomes `pub(crate)` it re-acquires heading-obligation). `beside`
  constrains context co-location; the coder picks the file, never overriding a
  ceiling.

### Pre-ratification blockers (hard pre-conditions, consensus)

- **B1 — `## AnchorKind` is homeless.** Referenced by `brief_classification.md`,
  `registry.md`, `intake_validation.md`; absent as a heading in
  `brief_contract.md`; absent in code (`AnchorKind`,
  `AgentRole.verified_anchor_kinds`, `TaskShape::required_anchor_kinds()` do not
  exist). A **precondition for safe backfill, not a backfill item.** Land the
  heading (and S1 #1624's code) before the edge-backfill EPIC dispatches.
- **B2 — graph-specs-rust edge-validation needs a concrete implementation
  plan** — not a promise, not an unscoped issue. **§15 corrects the scope:** it
  is a **semantic fork** of `graph-specs-rust`'s existing two-way edge-diff
  (a heading-only target set + a new violation variant), plus **net-new advisory
  mode** (no severity axis today) and a **`SchemaVersion` bump** (cfdb-lockstep)
  — realistically **~400–500 LOC across four crates in the separate
  `graph-specs-rust` repo** (outside this session's Captain-mode authoring), not
  the ~200–400 first estimated. Stage-1 advisory cannot land without a credible
  path to stage-3 strict. The whole model rests on validated, non-dangling edges.

### New defects folded in (beyond §11)

- `distinct-from` is H2-level → **cannot disambiguate a FIELD homonym**
  (`RoleSpec.role_kind`); field homonyms disambiguate at the enclosing-type H2 —
  documented scope limit.
- Name→position is **not idempotent across splits** → ambiguous multi-resolution
  → `CoderDisagreed`, never a silent guess.
- Edge enforcement is a new spec-layer responsibility (composition-root-in-spec),
  bounded by C4 (targets are concept coordinates, not code) + C6 (`beside` =
  context co-location, not file).

### Next step (post-ratification, NOT yet dispatched)

Per the RFC → spec → code pipeline, ratification authorizes — in order — (1)
clearing **B1** (transcribe `## AnchorKind` + land S1 #1624), (2) the **B2**
graph-specs-rust edge-validation design, then (3) the staged backfill (C3) and
the brief-schema / `build_coder_prompt` slices. None are dispatched by this RFC.

## §15 — Implementation dry-run (3-coder static dry-run)

Three read-only implementation coders statically dry-ran the workstreams against
the real tree **and the real `graph-specs-rust` source** (`~/workspaces/
graph-specs-rust`). **Verdict: implementable in the RFC's own B1 → B2 → C3 →
runtime order, but NOT as several sections specify — the dry-run invalidated two
premises and confirmed one assumed behavior already exists.**

### Premise corrections (the RFC was reasoned against stale assumptions)

- **P1 — `dialect.md` is stale; C1's "parsed but not diffed" is FALSE.** The
  deployed `graph-specs-rust` (v0.3/v0.4) ALREADY parses **and two-way-diffs**
  spec edges against code-extracted edges (`RustReader` emits
  `DependsOn`/`Implements`/`Returns`; `edge_diff` already emits
  `EdgeTargetUnknown` — a no-dangling check). agentry's `specs/dialect.md` lies
  about this load-bearing behavior. **C1's "extend the parse-only parser"
  framing is invalid.** Required precursor: **resync `dialect.md` to
  graph-specs-rust HEAD before any B2 brief.**
- **P2 — "strip positional fields from the brief schema" (§3.2 / §7 / §12.3) is
  a NO-OP.** The `Brief` type carries **zero** positional fields; `Payload =
  serde_json::Value` (opaque); positionality lives 100% in the free-prose
  `issue_body` string. "A type with no line field makes positions
  unrepresentable" is *already true by construction*. The real lever is the
  **prompt + doctrine**, not schema-field deletion — unless `issue_body` verbs
  are promoted to a typed `Vec<Verb>` (a larger, unscoped change). §§3.2/7/12.3
  must be corrected.
- **P3 — the hardest assumed behavior already exists (good news).** §14 C2's
  "CoderDisagreed = structural halt-and-route-back, not emit-and-continue" is
  ALREADY the FSM behavior (`lifecycle.rs:481`: `Walking{Coder}` + `CoderDisagreed`
  → `Walking{OperatorDecision}`, parks for the Captain decision). Only the new
  **triggers** (under-determined placement, multi-resolution) are new emit-sites;
  the wire is built.
- **P4 — `ra_query_pub_surface` exists but is a crate-DUMP, not a symbol
  resolver** (corrects §11 R4's "no name→position resolver"). Name→position works
  only by client-side filtering a whole-crate dump, with a heuristic column
  (first textual match), and ONLY for uniquely-named top-level `pub` types.
  Non-pub / field / method / variant neighbours have **no** resolver; `callers`
  needs the position `pub-surface` produces (fails for non-pub, misses
  macro-captures per ra-query#34). The resolution chain is complete only on the
  pub-type-named-neighbour happy path.

### Hard blockers

- **B2 is a semantic fork, not an addition — ~400–500 LOC, cross-repo.** Turning
  the existing **code-union two-way** edge-diff into C1's **heading-only /
  no-code** check is a diff-engine fork (a new heading-only target set + a NEW
  violation variant distinct from code-union `EdgeTargetUnknown`). **Advisory
  mode is entirely net-new** (no severity axis today; binary exit codes; a
  `SchemaVersion::V3` bump, cfdb-lockstepped). Honest size ~400–500 LOC across
  graph-specs-rust's four crates — at/above the RFC ceiling, *after* the D1/D2
  decisions. **This is a `yg/graph-specs-rust` repo change, outside this
  session's Captain-mode authoring scope.**
- **"`- edge:` REPLACES `- depends on:` / no dual syntax" breaks two live CIs.**
  15 live `- depends on:` bullets in agentry specs + ~30 self-dogfooded in
  graph-specs-rust's own `core.md`. A hard replace strands them — incompatible
  with a non-breaking three-stage rollout (which needs a migration window, itself
  contradicting "no dual syntax").
- **B1's coverage gate is three coupled pieces, not a tweak.** `IntakePort::
  fetch_role` (new trait method + adapter delegate) + a per-team-role fetch loop
  (team roles are *refs*, not full `AgentRole`s — a second resolution) + a pure
  predicate over `&[AgentRole]`. Under-framing it reproduces the role-RFC's
  raw-connection-shortcut failure.
- **B1's `AnchorKind` must derive `JsonSchema`** (`AgentRole` derives it and
  gains `Vec<AnchorKind>`) — a DIFFERENT derive set than its sibling
  `AssertionAnchor`. The coder cannot discover this by compiling; it must be
  framed. (And the serde tag-string equality with `AssertionAnchor` is
  convention-enforced, NOT type-enforced — needs a round-trip peer test.)
- **Slices (b)/(c)/(d) are vacuous before B2+C3.** An ownership/sibling intake
  gate built against an edge substrate that emits nothing passes vacuously.
  Mandatory order: B1 → B2 → C3 backfill → runtime gates.

### Captain decisions needed (C1-grain, spec-owner)

- **D1 — EdgeKind extension vs parallel type.** Do the 5 spec-only relations
  (`beside`/`owned-by`/`discriminant-of`/`port-for`/`distinct-from`) extend
  graph-specs-rust's closed, wire-pinned `EdgeKind {Implements,DependsOn,Returns}`
  (pollutes the code-diff concept — these have NO code-side extraction, so they
  always read as `EdgeMissingInCode`), or a SEPARATE spec-only edge type (cleaner,
  more LOC)?
- **D2 — `- edge:` rollout.** Accept a dual-syntax migration window (contradicts
  C1's "no dual syntax"), or migrate all ~45 legacy bullets across both repos in
  lockstep first?
- **D3 — `dialect.md` resync** (P1) is a precursor that must land before B2 can
  even be scoped correctly.

### Revised verdict + sequencing

1. **`dialect.md` resync** (P1) — agentry-self doc precursor.
2. **B1 + S1 #1624** — under **CURRENT doctrine** (NOT the positionless model; the
   spec already pre-exists per pipeline step 3 — *code catches up to an
   already-written spec*). The bootstrap paradox dissolves: the 8 prior #1624
   failures were **positional-verb** failures (`contract.rs:45`); current doctrine
   (intent verbs, coder resolves position) is sufficient and needs none of the
   positionless substrate. S1 is the precondition *for* the model, not a dispatch
   *of* it. Ships the `## AnchorKind` draft-promotion (the one same-PR
   heading↔type coupling) + the 3-piece gate + the `JsonSchema` derive + a serde
   round-trip peer test.
3. **B2** — `graph-specs-rust` repo, after D1/D2; ~400–500 LOC + a SchemaVersion
   bump; **not agentry-self**.
4. **C3 backfill + runtime gates (b/c/d)** — after B2.

**Implementable NOW, decoupled** (de-risks incrementally): the brief-schema
author-intent **slots** (additive `#[serde(default)]`), the `build_coder_prompt`
**prose tightening** (drop the "verbs are authoritative for WHAT" parrot
framing), and the new **CoderDisagreed emit-sites** (the wire already exists, P3).

## §16 — Accountability-spine council: ratification of §0 (AUTHORITATIVE over §0 and §14)

§0 was authored *after* the §14 council ratified the positionless design
(§§1–16). This section records the **accountability-spine council** that
validated **§0 itself** and is **authoritative for §0** — where §16 and §0's
original prose differ, §16 governs; where §16 and §14 differ on the
implementation critical path, §16 governs (§14 ratified the *positionless
sub-case*, §0 is the spine over it).

**Council:** 4-lens agent team `rfc-accountability-spine` — clean-arch,
solid-architect, ddd-specialist, rust-systems (the panel that ratified
RFC-role-classification-inversion and §14). **Process** (A0 §2b): independent
lens deliberation grounded against the real tree + measured binary runs → lead
merge → convergence round (confirm / final-dissent) → ratification.
**Verdict: UNANIMOUS ACCEPT-WITH-AMENDMENTS, NO STANDING DISSENTS, 2026-06-06.**
Ratifies the §0 spine **as amended by R1–R8 below**. The decisive structural
finding: **the §0 mechanism is ~80% already built** — the `(claim, query,
captured_result)` triple is `contract::Assertion` / `AssertionAnchor`
(`contract.rs:35`), and "the daemon re-runs the query and compares" is the
existing **gate-6** anchor re-resolution (`validate_intake_full` →
`anchor_resolver::resolve_cfdb_anchor`, `anchor_resolver.rs:93`, run at intake
against the materialized `(slug,sha)` snapshot). §0 is **deltas on that
subsystem, not a new subsystem**.

### Ratified amendment ledger (R1–R8)

- **R1 — EXTEND, NOT CREATE (the spine correction; supersedes §0.7.1's "new
  `GroundedFact` struct").** A fresh `GroundedFact` kernel type is a CRP/SDP
  **split-brain against `Assertion`** and a bounded-context homonym of both
  `Assertion` (Captain) and `Citation` (coder). The realization is:
  - Captain side — **EXTEND** `brief_contract`'s `Assertion` with a
    `scope: Premise | PostCondition` discriminator (Premise = tree-state *now*
    at framing, replayed at intake against **base**-SHA; PostCondition = state
    that must hold *after*, replayed at gate-6 against **head**-SHA — same
    `AssertionAnchor` union, same resolver, opposite SHA), and add a
    `captured_result` field (additive `#[serde(default)]`, so existing briefs
    deserialize — the `brief.rs` `kind`/`contract` pattern).
  - **EXTEND** `AssertionAnchor` with **position-free** query-kind variants
    (`Rg`, `RaQuery`) beside `Cfdb`/`SpecConcept`/`Behavior`.
  - Coder side — **REUSE / reshape** `recon::Citation` so it carries a
    re-runnable **query + captured_result** (today it carries only a span — a
    *position*, which decays), not a new type.
  - The shared concept ("a claim pinned to a re-executable check") is honored
    by a **homonym ledger + `Distinct from` callouts** in the specs, **NOT** a
    code abstraction (see R4). **No new top-level kernel type is created.**

- **R2 — THE DETERMINISM BOUNDARY (the gating fix; resolves the fail-open
  soundness gap, narrows §0.2).** §0.3's bare "auto-reject on non-reproduction"
  is *unbuildable* on the existing substrate, which is contractually
  **fail-open** (`VerbFreshnessOutcome::Skipped` — "any error → can't tell,
  proceed", `captain_freshness.md:151-162,216-226`): a query failing because
  *cfdb is down / a SHA drifted* is otherwise indistinguishable from one
  failing because the *fact is fabricated*. The boundary, three parts, all
  measured-confirmed:
  1. **The query is a typed, closed, position-free `QueryKind`** the **daemon
     owns the template for**; the brief supplies typed operands only — *never a
     free shell string* (mirrors `resolve_cfdb_anchor`'s typed-operand +
     injection-guard, `anchor_resolver.rs:96-102`). It may name **only an
     allowlisted deterministic tool** (`rg`/`cfdb`/`ra-query`/`graph-specs`).
  2. **Comparison is "claim still holds against the SHA-pinned snapshot",
     structural** (qname-exists / qname→file / concept-heading-exists /
     violation-set membership) — **never exact-match of captured stdout, never
     against live HEAD**. Measured: a clean `cfdb extract` over an identical
     tree is byte-identical (85031 lines, 0 diff; query md5 stable ×3);
     `::Brief` resolves to the same qname+file at HEAD and HEAD~5 (a *concept*
     fact survives 5-commit drift, a *line* fact would not); `graph-specs`
     global exit is already `1` on develop, so the exit code cannot gate —
     membership must.
  3. **Split non-reproduction into two outcomes:** `FactAbsent` (tool ran,
     fact absent over a *valid* snapshot) → **REJECT**
     (`rework_needed: stale-or-fabricated-fact`); `ToolUnavailable` (spawn
     fail / snapshot un-materialized / SHA unresolvable) → **bounded retry →
     fail-open `Skipped`**. `anchor_resolver`'s single `NotFound` must split
     into these. Only `FactAbsent` over a pinned snapshot means "false."

- **R3 — LAYER PLACEMENT (re-points §0.3).** The load-bearing re-execution
  home is **daemon gate-6** (`validate_intake_full` / `anchor_resolver`)
  against the local SHA-pinned materialized snapshot — **NOT** the captain-side
  `run_verb_freshness_gate` (`captain_freshness`), which probes the *issue
  body* via forge-HTTP before submit and is advisory / fail-open. §0.3's
  "widen `run_verb_freshness_gate`" is re-pointed to "extend gate-6 anchor
  resolution"; the captain-side gate remains an **optional pre-submit
  early-warning mirror**, never the accountability barrier. The
  *type* stays pure in `orchestrator-types`; the *re-execution logic* is a
  **free-function dispatch arm** in `orchestrator-runtime::anchor_resolver`,
  composed beside (not folded into) the existing gates — disjoint import
  signature / fail-mode (SRP/CCP).

- **R4 — KERNEL TRAIT REJECTED (3-1, ddd conceding).** The `(claim, query,
  result)` shape recurs 3× (premise-`Assertion`, postcondition-`Assertion`,
  `Citation`) but a published `GroundedFact` trait with `fn replay()` in
  `shared_kernel` is over-engineering: it is **intra-crate** (all three live in
  `orchestrator-types`) so not a shared-kernel boundary; `replay()` would drag
  effectful I/O (it needs a `ResolverContext`) into the **pure data kernel**,
  violating the codebase's pure/IO split; and `Citation` must be reshaped
  anyway, so a trait now freezes the wrong shape. **Keep concrete; dispatch via
  the existing `anchor_resolver` runtime free-function.** If a 4th *cross-crate*
  context ever needs the shape, extract a trait to the **runtime**, not the
  kernel.

- **R5 — SCOPE-CUT CONFIRMED (supersedes §14's "gated on B1+B2").** §0's four
  actionables import **none** of the `graph-specs-rust` edge machinery
  (crate-graph verified). **B2** (the ~400–500 LOC cross-repo graph-specs-rust
  edge-validation fork) and **C3** (the 49-spec relational-edge backfill) are
  **OFF the §0 critical path** — load-bearing only for the positionless §§1–16
  sub-case, which §0 supersedes. §14's "implementation gated on B1 + **B2**"
  → **gated on B1 + the agentry-self §0.7 items only** (R1's EXTEND set). The
  caveat (clean-arch A1/A2): this holds because §0 **abandons**
  concept-resolution-from-spec-edges in favour of carry-the-fact-as-a-query;
  coder reconciliation rows are **bare existence/shape checks**, not
  neighbour-resolution. **§0.6's causality is corrected:** position-free
  queries are a **precondition** of §0's deterministic compare-step (R2.2),
  **not a free consequence** of it.

- **R6 — FALSIFIABILITY CARVE-OUT (narrows §0.2's "every fact").** Two fact
  classes are **not** daemon-falsifiable by query and route to the **verifier
  tier**, never to intake re-execution: **compiler-resolved completeness**
  (add-a-variant / change-a-signature — canonical example `TaskShape`,
  genuinely exhaustive at `kind.rs:39,66`; *not* `EventKind`, whose wildcard
  arms mean a new variant yields zero compile errors) and **non-pub /
  non-unique-name neighbours** (`ra-query pub_surface` is a crate-dump, proven
  to return two rows for `::Brief`). "Every grounded fact is falsifiable by
  re-execution" holds only for the deterministic-query class.

- **R7 — BRAND-AGNOSTIC (the operator-flagged portability rule).** agentry is
  agent-brand-agnostic; Claude-Code *skills* are host-side Captain tooling that
  do not cross the agent-container boundary, so nothing that becomes part of
  agentry may name a skill as a portable mechanism — substitute the *content*.
  (a) Purge from agentry-resident text: `/discover` (this RFC §0.1, plus
  `split_brain_caller_check.md`, `dogfood-protocol.md`, 2 roadmaps) →
  "the grounding pass / `captain ground`"; `/fix-mechanical` (§9, §11-R5,
  §12.5) → "a Mechanical-shape brief (no concept change), per
  `brief_classification.md`". (b) The **query is brand-portable** (a shell
  command line the *daemon* runs, independent of which agent authored it) —
  this is *why* daemon-side re-execution is brand-agnostic; but the
  **agent-facing prompt** that asks the agent to *produce* the trail is
  Claude-coupled (`prompt.rs:296` "the `Read` tool", `:351` "the ra-query MCP
  tools") and must be de-Claude'd to capability terms. (c) The coder's recon
  trail must be **daemon-executable typed data**, not shell queries that assume
  Claude+MCP (the coder container's `binaries` are `git`/`curl`/`ca-certificates`
  only — no `rg`/`cfdb`/`ra-query`/`graph-specs`).

- **R8 — SPEC-CORRECTION OBLIGATION (amends §0.4).** When a factual
  `CoderDisagreed` self-adjudicates "code-side wins" (the two-way rule), the
  daemon must **emit a structured spec-correction obligation**, not silently
  auto-reconcile — else the spec rots un-noticed at fleet scale. The
  factual-vs-semantic split is defined mechanically at `lifecycle.rs:481`:
  factual → re-run both queries, code wins, no park, **emit correction**;
  semantic (both reproduce, intents contradict) → the existing
  `OperatorDecision` park (one of the three standing critical-problem classes).

### The most concrete teeth (live-code finding)

`verify_recon_citations` (`recon_verify.rs:64-98`) **today** checks only that a
citation's file exists and its span is in range — it does **not** check that
the cited content *substantiates the claim*. So a fabricated citation and a
real one are indistinguishable: **the §0.1 disease, live in the code.** The
load-bearing coder-side change is to upgrade this check from span-range to
**re-run-and-compare** (R1's reshaped `Citation` + R2's structural comparison).
This is an *in-place capability upgrade* of a check `recon_gate` already owns —
no bounded-context ownership transfer (clean-arch CD-1, dissolved).

### Teeth map (gates the transcript — §-by-§ derivation in the PR that follows)

- **Specs (EXTEND only, zero CREATE):** `brief_contract.md` (`Assertion`
  `+scope` `+captured_result`; `AssertionAnchor` `+Rg/+RaQuery`; homonym ledger
  + `Distinct from` callouts), `anchor_resolver.md` (replay the new variants;
  `FactAbsent`/`ToolUnavailable` split), `intake_validation.md` (gate-6 premise
  re-execution), `recon_gate.md` (`Citation` gains query+result; verify =
  re-run-and-compare), `captain_freshness.md` (note: optional pre-submit mirror
  only).
- **Fences (one rule per PR, zero existing violations):** (1) a grounded-fact
  query is the typed `QueryKind` naming an allowlisted deterministic tool —
  never a free `query: String`; (2) no positional `:N` literal inside a query
  string; (3) no `Command::new`/subprocess construction in `orchestrator-types`
  (keeps the kernel out of the Zone of Pain); (4) no host-skill-name literal in
  agentry-resident specs/prompts (the brand-agnostic teeth).
- **Schema:** additive `captured_result` + `scope` on `Assertion`; new
  `AssertionAnchor` variants; `AnchorKind` must derive `JsonSchema` if
  `AgentRole` gains `Vec<AnchorKind>` (a different derive set than its sibling
  `AssertionAnchor` — framed, not compiler-discovered). No new top-level type.
- **Prompts:** `build_coder_prompt` drops "Treat it as authoritative for WHAT
  to change" (`prompt.rs:246`, the oracle license); the recon prompt emits
  re-runnable query+result rows (the reconciliation table); both de-Claude
  their tool references to capability terms.

### Pre-conditions and sequencing (post-ratification, NOT dispatched here)

- **B1 unchanged** — `## AnchorKind` is homeless (referenced by
  `brief_classification.md`, `registry.md`, `intake_validation.md`; absent from
  `brief_contract.md` and code). Land the heading + S1 #1624 **first**, under
  current doctrine.
- Then the **agentry-self §0.7 items as EXTEND deltas** (R1): the `Assertion`
  `scope`/`captured_result` + `AssertionAnchor` query variants; the gate-6
  `FactAbsent`/`ToolUnavailable` re-execution; the reshaped `Citation` +
  `verify_recon_citations` re-run-and-compare; the factual `CoderDisagreed`
  branch + spec-correction emit. **B2 and C3 are not on this path** (R5).
