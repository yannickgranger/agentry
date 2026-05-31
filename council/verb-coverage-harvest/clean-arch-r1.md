# Clean-Architecture lens — verb-coverage / behavioral-drift resorption (R1, independent)

Author: clean-arch lens. Phase 1, pre-synthesis. I did not read the draft RFC or any
`.claude/` artifact. Conclusions are my own, from source.

## TL;DR

- **Mechanism:** *Verb-coverage harvest as a vertical slice per bounded context*, not per
  module and not per layer. One increment = (a) one spec's behavioral surface enumerated as
  `### verb` headings + Operational-invariant bullets, (b) the cfdb query that measures which
  of that context's `pub fn`s lack a citation, (c) the fence rule(s) that prevent regression,
  (d) the CI wiring that runs them — all in ONE PR, for ONE context. The spawner already proved
  this shape (spawner.md §Operational-invariants → §Fence-rule-roadmap → three cypher rules).
- **Top risk:** the obvious tempting decomposition — "Phase 1: add verb headings to all specs;
  Phase 2: write all the cfdb queries; Phase 3: wire CI" — is a **textbook horizontal slice**
  and is FORBIDDEN. It also produces a multi-context split-brain (see §4). The second risk is
  putting the drift X-ray *measurement* in the wrong tool, inverting the dependency arrows (§2).
- **Dogfooding verdict:** YES — execute the harvest via agentry's own fleet, one brief per
  context-slice into `agentry-self-host-v0`. This RESPECTS the dependency rule because the brief
  is data and the harvest target is a spec+query+rule triple that the existing CI fence already
  validates. The composition root is unchanged. Caveat in §5.

---

## 1. Vertical vs horizontal — how to slice (the operator's hard constraint)

### The problem is real and the lens confirms the framing

graph-specs in agentry is dialect-narrowed to **Concept level only**: it diffs `## heading`
against top-level `pub struct/enum/trait/type` and **explicitly ignores `impl`/`fn`/`const`**
(`specs/dialect.md` "What the Rust reader ignores": `impl` blocks, `fn`, `const`...). The
consequence is measurable:

- `crates/orchestrator-runtime/src/daemon.rs`: 2,643 LOC, **0 `pub type`**, 12 `pub fn` +
  ~20 private orchestration fns (`handle_brief` at :1126 is ~670 LOC of routing alone). graph-specs
  sees *nothing* in this file. The most behaviorally dense file in the repo is 100% unfenced.
- `orchestrator-runtime` whole: **145 `pub fn` vs 49 `pub type`** (grep, src/). graph-specs
  fences the 49, ignores the 145. Behavior is the majority surface and it is unfenced.
- The gap is patched by **12 hand-written grep fences in `scripts/arch-check.sh`** (lines 50,
  69, 87, 105, 120, 130 et al. — reaper/projector dedicated-connection, RoleStarted-emit,
  dream_listener relay, synthesize_meta_brief-non-async). Each is a bespoke `grep -nE` against a
  named file. This is the "prose-only spec → ad-hoc grep" failure the control-loop doc names as
  anti-pattern #1.

### The slicing answer

A **vertical slice** here is *one bounded context's behavioral surface, fenced end-to-end in one
PR.* Concretely, per the spawner precedent (`spawner.md:185-287`):

1. **Behavioral surface enumeration** — the context's spec grows a section that names its verbs
   (the `pub fn` / transition / data-flow contracts) as `###` headings and/or
   `#### Operational invariants` bullets. (spawner.md already did this: 7 invariant bullets.)
2. **Drift measurement** — a cfdb query reports which `pub fn` in that context's crate-region
   lack a spec citation (the X-ray; §2 places it correctly).
3. **Fence rule(s)** — the cypher ban rules that hold each named invariant
   (spawner's roadmap: `arch-ban-inline-container-name`, `-inline-brief-label`,
   `-podman-outside-spawner` — the last two already landed).
4. **CI wiring** — the rules are added to `.cfdb/queries/` (already globbed by
   `arch-check.sh:23-26`) and any data-flow invariant cfdb can't express becomes a *documented*
   grep fence (the existing pattern), NOT a silent omission.

Every increment delivers an *observable behavioral fence* for one context: after the slice, a PR
that deletes that context's invariant FAILS CI. That is end-to-end behavior, not a layer.

**The forbidden horizontal slicing** (and why each fails):

| Tempting horizontal phase | Why it is a burger slice |
|---|---|
| "Add verb headings to all 36 specs first" | Touches the spec layer across all contexts; nothing is *enforced* until phases 2-3 land. 35 specs sit half-specced with no fence — exactly the "looks like a spec, fences nothing" anti-pattern (control-loop #2). |
| "Then write all the cfdb queries" | The query layer across all contexts. A query with no spec heading to cite and no CI wiring measures nothing. |
| "Then wire CI" | The enforcement layer. Only here does anything block a merge — so 2 of 3 phases proved nothing, the wiring between spec↔query↔rule is untested until the end (when fixing it is most expensive). |

This is precisely the burger the control-loop doc and `~/.claude/CLAUDE.md` §4 forbid.
**Slice by context, not by artifact-type.**

### Sequencing the contexts (dependency-ordered, not arbitrary)

Harvest **highest-behavior-density-first**, because that maximizes fence value per slice and the
densest contexts are the most drifted:

1. `brief_lifecycle` / FSM-driver (the daemon's `handle_brief`, `lifecycle_driver`, the
   late-event / topology-root / empty-sink invariants ALREADY written as prose in
   `brief_lifecycle.md:392-521` but unfenced — this is spawner-shaped and READY).
2. `spawner` is DONE (the template). Use it as the worked example in the first brief's prose.
3. Then the per-context tail (dreaming, reaper, monitoring, registry...).

`brief_lifecycle.md` is the keystone: it has **9+ Operational-invariant bullets already authored**
(FSM-rejects-no-events-silently, late-event fence, topology-root-derived, empty-downstream-sink,
role-name→kind mapping, L-1/L-2 entry-transition). These are prose today. The harvest's first real
slice is "turn `brief_lifecycle`'s already-written invariants into fences" — minimal authoring,
maximal coverage. That is the cleanest possible vertical first increment.

---

## 2. Dependency direction — where does the drift X-ray live?

This is the load-bearing clean-arch question and the one most likely to be gotten wrong.

### The dependency facts

- **cfdb** parses CODE → emits `:Item{kind:"fn"}`, `:CallSite`, `:Concept`, edges
  `CANONICAL_FOR` / `RESOLVES_TO`. It is the *code-fact* producer. (cfdb README schema.)
- **graph-specs** parses SPECS *and* code, diffs them. It is the *equivalence* checker. Its
  Concept reader already parses `## headings`; its **Signature reader already parses fenced
  ```rust blocks` — but agentry has it DORMANT** (dialect.md: "reserved for signature-level
  equivalence (future). Parsed but not diffed today").
- **arch-check.sh** is the *orchestrator / composition root* of the fence pipeline. It calls
  graph-specs, then cfdb-extract, then loops the cypher rules, then runs the grep fences.

### The dependency rule applied

The drift X-ray = "which `pub fn` in context C have no spec citation?" needs **code-facts (the set
of `pub fn`)** ∩ **spec-facts (the set of cited verbs)**. Three placements, only one is clean:

| Placement | Verdict | Why |
|---|---|---|
| **In cfdb** (new query joining `:Item{kind:fn}` to `:Concept`) | ✅ **CORRECT** | cfdb ALREADY ingests both halves: it has `:Item{kind:"fn"}` (code) and `:Concept` + `CANONICAL_FOR` (the concept dictionary). cfdb's OWN dogfood gives "every public type, trait, **and top-level function** a `## Name` heading" (cfdb README: `specs/concepts/` para). The X-ray is a *pure read over cfdb's existing graph* — no new tool, no new dependency. Dependencies point inward: query depends on schema, schema depends on nothing. |
| **In graph-specs** (turn on Signature level) | ⚠️ ENFORCEMENT yes, MEASUREMENT no | graph-specs is the *vaccine* (block new drift at PR time). Turning on its dormant fn-signature diff is the right *fence* for verbs ONCE a spec cites them. But graph-specs is zero-tolerance/no-baseline by design — you cannot point it at 145 uncited fns and get a *gradient* of "how drifted is this context"; you get a wall of failures. Measurement of *existing* debt is cfdb's job (X-ray), not graph-specs' (vaccine). Conflating them violates the paired-tool division of labor (archaeology doc 08, verbatim: "cfdb = X-ray detect existing debt; graph-specs = vaccine prevent new drift"). |
| **In arch-check.sh** (a new grep/awk that joins spec headings to `cargo public-api`) | ❌ **LAYER VIOLATION** | arch-check.sh is the *composition root*. Putting the join logic there means the orchestrator grows domain logic — the exact `bash glue is a smell` failure (`feedback_no_bash_glue`). It also duplicates cfdb's parser in bash (a parser split-brain). The 12 grep fences already there are tolerable ONLY because cfdb provably *cannot* express them (the `:CallSite` receiver-type limitation, documented at `arch-ban-podman-outside-spawner.cypher:27-35`). A spec-fn join is NOT in that can't-express set — cfdb has `:Concept` and `:Item{kind:fn}` natively. So a grep here would be an *unabstracted parallel implementation* of a query cfdb already supports. Reject. |

### Verdict on dependency direction

- **Drift MEASUREMENT (the X-ray, "how many uncited verbs remain in context C"):** a **cfdb
  cypher query** checked into `.cfdb/queries/` (or run on-demand as a coverage report). This is a
  read over the existing graph; arrows point inward. **It is NOT a layer violation in cfdb** —
  it's cfdb's stated purpose (debt triage).
- **Drift PREVENTION (the vaccine, "this PR deleted a fenced verb"):** **graph-specs Signature
  level, turned on per-context as each context completes its harvest.** This is the clean place
  for the fence because graph-specs already owns spec↔code equivalence and already parses the
  signature blocks.
- **arch-check.sh stays a thin composition root** that calls both. It only grows a *new grep
  fence* for an invariant BOTH tools provably cannot express — and every such grep must carry the
  same can't-express citation the podman rule does (`:CallSite` receiver-type limitation).

The single inversion to avoid: do NOT have a spec-side artifact import a code path, and do NOT
have arch-check.sh reimplement cfdb's parser. Spec-facts and code-facts meet INSIDE the tool that
already holds both (cfdb), or at the equivalence checker that already reads both (graph-specs) —
never in the orchestrator.

---

## 3. Screaming architecture — does the fence pipeline scream "behavioral fence"?

**Today: partially. The three locations are coherent but their NAMING and CO-LOCATION leak.**

- `specs/concepts/*.md` screams **"concept dictionary"** — good, that is its bounded context.
  But the *behavioral* contracts are buried as `#### Operational invariants (not enforced by
  graph-specs)` sub-sections (spawner.md:185, brief_lifecycle.md:392). The heading literally says
  "not enforced" — the spec is announcing its own un-fenced-ness. That is honest but it means the
  behavioral surface does NOT scream "fence"; it screams "documentation we wish were a fence."
- `.cfdb/queries/*.cypher` screams **"ban rule"** — 14 rules, each a `arch-ban-<thing>.cypher`.
  Good naming. This DOES scream behavioral fence.
- `scripts/arch-check.sh` screams **"CI orchestrator"** — but it has accreted 12 inline grep
  fences (50-145) that are really *behavioral rules in bash*. These do NOT scream their context;
  they're anonymous `grep -nE` blocks discoverable only by reading the whole script. A reader
  asking "what behavioral invariants does the FSM have?" must read three files in three languages
  (markdown prose, cypher, bash grep) to assemble the answer. **The behavioral-fence concept is
  scattered across three accidental locations by *mechanism* (md / cypher / bash), not gathered
  by *responsibility* (per-context behavior).**

### The screaming fix (cheap, no new crate)

The harvest should make each context's behavioral fence **co-locatable and discoverable from the
spec**. Concretely: the spec's `#### Operational invariants` section gains, per bullet, an explicit
**fence pointer** — `enforced by: .cfdb/queries/arch-ban-X.cypher` or `enforced by:
scripts/arch-check.sh:NN` or `prose-only: <can't-express reason>`. spawner.md ALREADY half-does
this (its roadmap names the three cypher files). Generalize it: every invariant bullet declares
its enforcement locus. Then the spec screams the full fence map for its context, and the three
mechanisms become *implementations* of one per-context responsibility instead of three accidental
piles. No new crate, no new tool — just a citation discipline that makes the existing pipeline's
composition legible.

Composition-root cleanliness: arch-check.sh stays the ONE composition root (good — it is the
single source of truth for local==CI, per its own header and arch.yml:13). The harvest must NOT
spawn a second orchestrator (e.g. a `verb-coverage.sh`). Adding a parallel entry point would
fork the composition root — the exact anti-pattern. Any new measurement is a *step inside*
arch-check.sh or an on-demand cfdb invocation, not a rival script.

---

## 4. Split-brain / concept-duplication / parallel-impl hunt

I hunted explicitly per mandate. Findings:

1. **Horizontal-slice split-brain (HIGH).** Any "all specs, then all queries, then all CI"
   decomposition splits ONE concept (a context's behavioral fence) across THREE PRs and N
   contexts simultaneously — producing 36 half-fenced specs that disagree with their (absent)
   queries. The spec says "invariant X holds"; no rule enforces it; the next coder deletes X and
   CI is green. That is a split-brain between *stated* and *enforced* behavior, manufactured by
   the slicing itself. Vertical-by-context slicing closes it.

2. **X-ray-location split-brain (MEDIUM).** If the drift measurement is implemented as a bash
   join in arch-check.sh (§2 row 3), it duplicates cfdb's spec/code parser in shell. Two parsers
   for "what verbs exist and which are cited" = one future bug. Avoid by putting the X-ray in cfdb.

3. **Dormant-Signature-level vs new-rule parallel-impl (MEDIUM).** graph-specs ALREADY has a
   fn-signature equivalence reader (dialect.md "reserved... parsed but not diffed"). If the
   harvest invents a *new* cfdb rule to check "does this fn match its spec signature," it builds a
   parallel implementation of a capability graph-specs already ships. Decision: **prevention of
   verb drift = turn ON graph-specs Signature level** (reuse the dormant capability);
   **measurement of existing debt = cfdb query** (cfdb's distinct X-ray role). These are
   doctrine-distinct (vaccine vs X-ray) so they are NOT a split-brain — but only if each is used
   for its own half. Using cfdb for prevention OR graph-specs for measurement would collapse the
   distinction.

4. **Concept-duplication across specs (LOW, watch).** `brief_lifecycle.md` Context-Mapping note
   (:523) already shows the team is disciplined about published-language vs ACL (EventVerdict vs
   VerdictKind). The harvest must NOT introduce a fourth "VerbCoverage" or "BehavioralInvariant"
   *concept doc* — that would be a CREATE where EXTEND suffices. The behavioral surface belongs
   IN each existing context's spec (spawner.md proved it: invariants live in spawner.md, not in a
   new behavioral-invariants.md). Per CLAUDE.md spec-first discipline, CREATE is the rarest
   decision; here it is unjustified. **EXTEND each existing context spec; never CREATE a
   cross-cutting behavioral-fence spec.** A cross-cutting spec would itself be a bounded-context
   violation (behavior is owned by the context that owns the behavior, not by a meta-context).

---

## 5. Dogfooding verdict — clean-arch view

**Verdict: dogfood it. One brief per context-slice into `agentry-self-host-v0`. It RESPECTS the
dependency rule and the composition boundary.**

Reasoning:

- The harvest output per slice is a **spec edit + cypher file(s) + arch-check.sh wiring** — all
  inside `agentry` itself. That is exactly the "permitted in Captain mode... doctrine/topology
  change... via brief dispatch" path (project CLAUDE.md). The brief is *data* the Captain authors;
  agentry is the *runner* (`feedback_agentry_is_runner_not_composer`). No dependency inversion:
  the fleet executes a brief; the brief does not reach into the fleet's internals.
- The acceptance criterion of each harvest brief is **`bash scripts/arch-check.sh`** — i.e. the
  harvest is validated by the very fence it extends. This is the cleanest possible dogfood: the
  mechanism that prevents drift is also the gate on the work that builds it. The composition root
  (arch-check.sh) is unchanged in *role*; only its rule-set grows.
- It respects use-case isolation: each context-slice brief is **independently dispatchable** and
  its CI gate is **independent** of the other contexts' slices (a `brief_lifecycle` harvest brief
  and a `dreaming` harvest brief share no mutable state; they touch different spec files and
  different cypher files). This is the "use case isolation → independently deployable" property.
  The ONE shared file is `scripts/arch-check.sh`; serialize merges on it (rebase stacked PRs per
  project CLAUDE.md), or — better — have each slice add its rule purely via a new
  `.cfdb/queries/*.cypher` (globbed automatically, line 23) and touch arch-check.sh ONLY for the
  can't-express grep fences. That keeps slices fully parallel.

**Caveats (where dogfooding could violate boundaries):**

- **Do NOT let a harvest brief author a NEW concept doc** (see §4.4) — that crosses the
  spec-first CREATE bar and needs a council, not a coder brief. Harvest briefs are EXTEND-only on
  existing specs.
- **Brief sizing.** `brief_lifecycle` has 9+ invariants; harvesting all in one brief risks the
  `unexpected_exit`/`>3-files-cascade` failure (`feedback_brief_sizing`,
  `feedback_brief_unexpected_exit_too_big`). Slice per-invariant-cluster, not per-whole-context,
  when a context is large. The vertical-slice unit can be "one invariant → one fence" if the
  context is dense. That is STILL vertical (spec bullet + rule + wiring, end-to-end).
- **The grep fences need a can't-express citation discipline.** Every new arch-check.sh grep the
  fleet adds MUST carry the `:CallSite` receiver-type (or equivalent) limitation citation the
  podman rule models (`arch-ban-podman-outside-spawner.cypher:27-35`). Without it, the fleet will
  reach for bash glue first (the cheap path) instead of a cypher rule — re-introducing
  `feedback_no_bash_glue` debt under the banner of fixing drift.

---

## Synthesis hooks (for the council merge)

- I expect agreement with **rust-systems** that no new crate is needed (the X-ray is a cfdb query;
  the vaccine is graph-specs' dormant Signature level). If anyone proposes a new `verb-coverage`
  crate or binary, I dissent: it forks the composition root and duplicates capabilities both
  paired tools already ship.
- I expect agreement with **ddd-specialist** that behavioral invariants are owned by each existing
  bounded-context spec (EXTEND), never by a new cross-cutting spec (CREATE). If a "BehavioralFence"
  meta-concept doc is proposed, I dissent on bounded-context grounds.
- Likely contested: whether measurement (X-ray) belongs in cfdb or whether a thin report wrapper
  is acceptable. My non-negotiable: measurement reads cfdb's graph; it never reparses specs or
  code in bash. The orchestrator stays thin.
