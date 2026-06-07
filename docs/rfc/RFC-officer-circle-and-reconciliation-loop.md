# RFC — The Officer Circle: a spec-composer fleet and the spec→code reconciliation loop

**Status: DRAFT v2 — host-native confronted, contested items open for operator ratification.**
Dogfood of the operator loop (draft → officers amend/refute → dry-run coders confront the tree → edit →
final RFC → specs ⟷ graph-specs + cfdb). v1 was the lone Captain's solo draft; v2 folds the host-native
confrontation of five sub-agents (3 officers: DDD, clean-arch, rust-systems; 2 dry-run coders against the
real tree — **no `TeamCreate`**, per operator constraint #2). The confrontation is the RFC's first act:
the process that supersedes the lone Captain is the process that hardened this document.

**v1→v2 — what the confrontation changed (facts the tree forced):**
- **The brief node is NOT deleted.** The `Brief` dispatch unit is load-bearing (the `agentry:briefs`
  stream ingress, the `agentry:brief:*` keyspace, the FSM, permits, the reconciler — `Brief` in 79
  files). What was retired is the **verb grammar inside the brief** (PR #1663). v2 reframes: the brief is
  **emptied to a positionless spec-slice carrier**; the dispatch unit persists as transport (§3.1).
- **#1354 is an unrelated reconciler.** `specs/drafts/reconciler.md` is a brief-FSM-safety engine
  (wall-clock / stale-trace / FSM-advancement over *brief* state), not spec↔code. v2 REUSEs its trigger
  *shape*, does not claim to EXTEND it; the spec-diff watcher is **net-new** (§3.4).
- **The "concept ladder" is doctrine prose, not a machine seam.** `specs/dialect.md` parses a flat h2/h3
  list and **ignores H1**; the four-rung ladder lives only in `CLAUDE.md`. Slicing along it is a
  prerequisite, not an available mechanism (§3.5).
- **No standing-officer lifecycle exists.** No `wake_policy` field; the reaper hard-kills at 40 min; FSM
  terminals are Shipped/Failed only. Roles *can* be spec-only writers today (read-only mount + no
  Edit/Write — `reviewer-claude` proves it), but a *standing* officer is target-state needing a new
  lifecycle (§5).
- **The RFC itself dropped to code altitude** (a Rust expression in §1) — removed; the document must obey
  the altitude rule it argues for.

**Owning issues (EXTEND/link, not reinvent):** this RFC NAMES and sequences the **P2 Commandant-
promotion** track. Anchors: **#612** (EPIC Commandant promotion), **#475** (in-agentry composer role),
**#611** (officer roster v0), **#1617** (FrameReview formal), **#1618** (coder recon-lens), **#1354**
(brief reconciler — REUSE-shape), **#476** (gateway inbound intent), the dreaming crew (**#606–#610,
#698, #702** — a *distinct* context, see §3.3), the self-improvement memory loop (**#1335, #1336, #928,
#474**), the execution substrate (**#158, #723, #728, #740**), and **#604** (routine-tick consumer
wiring — the closest existing wake primitive).

**Operator constraints (this session, binding):**
1. **No code in the intent layer.** Captain is spec side, coder is implementation side; both own their
   side. A brief/spec that pins a file/line/expression is the Captain coding through a typewriter —
   forbidden regardless of size. *(This RFC obeys it; v1's violation is fixed.)*
2. **All agentry-native.** Officers, commandant, council = agentry role-instances + an agentry daemon
   loop + an agentry topology — never host `TeamCreate` in the product path.
3. **Bootstrap host-native, transfer fast-track.** The process runs first on the host (Captain session as
   commandant-scribe; sub-agents as officers + dry-run coders — not `TeamCreate`), then is ported into
   agentry as native roles + loop.

---

## 1 — The disease: solitary authoring authority

The lone Captain drifts to code from **structure**, not a knowledge gap a prompt could close: a single
agent holding solitary authoring authority, alone with a pen and a design decision, always finds the code
slot. The model's fluent gradient is to emit code; framing intent and *stopping* is the harder,
less-rewarded act. So the Captain authors from a stale mental model rather than the live tree, and the
positions it pins are recollections the fleet ships verbatim — the Captain's error reproduced faithfully
(#1606), its certainty become the defect.

Every existing gate checks *existence/structure* (intake Gates 1–6, `captain_freshness`, anchor
resolution); none checks whether intent is authored at the right *altitude*. The doctrine names the cure —
"spec-centric and structurally distant from the code" — then the pre-dispatch checklist **orders the
Captain to "read the affected source files" and "cfdb the call sites."** We prescribe the proximity we
forbid. That contradiction is the leak.

---

## 2 — The cure is structural, not exhortative

Altitude is held by **the I/O surface and the unit of ownership**, never by an instruction that fights
the gradient:

- **Output fence.** The role's only writable artifact is a spec — bounded-context H1, concept H2,
  invariants, distinct-from callouts. No verb field, no code-write. It cannot spell code because there is
  no slot to spell it in. *(Substrate-feasible today: a role with a read-only workspace mount and no
  Edit/Write in its allowlist — `reviewer-claude-agentry` already demonstrates the restriction.)*
- **Input fence.** The role is never handed the code. Code-reading belongs to the coder and the recon
  view; premise-checking belongs to the daemon at intake.
- **Ownership fence.** The unit of authoring is the **bounded context**, one per officer.

> **Surfaced gap (C-7).** If the officer never reads the tree, **who authors the re-runnable premise
> triples** `(claim, query, captured_result)` that `brief_contract.md #### Grounded-fact accountability`
> says the daemon re-executes at intake? The old Captain authored them *by reading the source* — the very
> step §1 forbids. v2 does not decide this; it is the clean-arch officer's load-bearing open item (§10
> C-7): candidates are (a) the dry-run coder emits premise triples as a *typed* output distinct from
> tensions, (b) the officer authors spec-concept-anchored premises only, (c) premises retire in favour of
> spec-equivalence. Unresolved by construction until ratified.

---

## 3 — The architecture

Five moves. Each carries the confrontation's corrected verdict.

### 3.1 — Captain → spec-composer; the brief is emptied, not deleted

The Captain composes specs and RFCs. The brief's **verb grammar and code-altitude content are retired**
(done — PR #1663 de-positioned verbs; the payload is already opaque). The brief is **reduced to a
positionless spec-slice carrier**: a pointer to the spec section it realizes + boundary + grounded
premises. "They meet ONLY through the spec" is achieved by *emptying* the brief of everything below the
spec, **not** by deleting the dispatch unit.

> **Confrontation correction (dry-run coders, BLOCKER).** The `Brief` is the Redis ingress
> (`read_next_brief` on `agentry:briefs`), the `agentry:brief:*` keyspace, the FSM state-record, the
> permit unit, and the reconciler's iteration unit — 79 files. "Delete the brief node" would be a
> from-scratch rewrite, and every forward move (§3.4/§3.5) still needs `dispatch_brief` as its actuator.
> v2 therefore **keeps the Brief as transport** and retires only its authoring altitude. The slice *is*
> the brief's new, verb-free payload.

Verbs stay retired because `CREATE|UPDATE|MOVE|DELETE` pre-decide REUSE-vs-EXTEND-vs-CREATE — a judgement
only readable from the live tree the composer is not standing in. Completeness moves to spec-equivalence +
acceptance criteria + behavior anchors.

> **Verdict:** the composer ROLE is a CREATE at `specs/concepts/` (no owner; `captain_cli.md` is a
> dispatcher). `brief_contract.md`/`briefing.md` ownership is a semantic **MUTATE**, not a clean EXTEND —
> their H1 prose ("a captain authors per non-trivial brief") is verb/brief-era and must be re-scoped to
> the slice carrier (DDD officer, AMEND). `captain_freshness.md`'s verb types and `brief_lifecycle.md
> ## DisagreementSummary.verb` must be explicitly retired or re-scoped, or they orphan under graph-specs
> (DDD officer, AMEND).

### 3.2 — The officer circle: one officer = one bounded context

A standing **circle of officers** replaces the lone Captain; each owns exactly one bounded context.
Whole-namespace integrity becomes a **structural property of the partition** (each concept owned once,
each distinct-from an inter-officer contract) rather than one Captain's vigilance. The **commandant** is
the circle's **scribe/integrator**.

> **Confrontation correction (DDD officer, AMEND).** "One officer = one bounded context" must commit to
> **cluster-per-officer**, not file-per-officer: `specs/concepts/` holds ~44 docs across ~7 functional
> clusters (authoring/intent; execution substrate; agent-wire + verification; self-improvement; infra).
> File-per-officer = 44 officers, unworkable. The partition is the officer roster's first deliverable
> (#611), and the **authoring cluster** (briefing, brief_contract, captain_freshness, captain_ground,
> mission) — the one §3.1 most disrupts — must get a named owning officer.

> **Confrontation correction (rust-systems officer, AMEND).** "Wake-policy" does not exist in the
> substrate; a *standing* officer (persists across spec commits, wakes on triggers, deliberates
> concurrently) is **not representable today** (no `wake_policy`, reaper 40-min ceiling, FSM terminals
> Shipped/Failed only). The near-term form is **stateless dispatch-per-spec-commit with Redis-held
> continuity** (= §9 bootstrap); the standing officer is target-state needing a new lifecycle (§10 C-9).

### 3.3 — The council owns design quality, not only split-brain

The council is the **standing multi-lens design-quality government** — architecture, quality, efficiency,
*and* bounded-context integrity, each officer/lens a standing competence. It owns the **design forms** of
those properties (context structure, dependency direction, abstraction granularity, whether the concept
graph structurally requires an expensive **collaboration protocol** — forced broadcast vs point-to-point
ownership). It does **not** own the **implementation forms** (return shapes, visibility, unwraps,
clone-in-a-loop) — those are fences (cfdb / graph-specs / clippy) and the coder. Quality is **designed
in, not reviewed in.**

> **Confrontation corrections.** (clean-arch, REFUTE) v1's "forces an expensive *pattern*" invited
> runtime-altitude reasoning; reworded to "expensive *collaboration protocol*" to keep it at design
> altitude. (clean-arch, AMEND) the fence layer only enforces what fences exist for — an
> implementation-quality concern with no fence is unowned; v2 states this scope condition rather than
> implying total coverage. (DDD, REFUTE) the **dreaming diagnostic crew (#606–#610, #698)** is a
> *distinct* bounded context (`dreaming.md` — "the self-improvement loop"), **not** the officer-circle
> council; v1 conflated them. They are separate lifecycles.

### 3.4 — The spec→code reconciliation loop

A desired-state loop: the spec namespace is desired state; the code is actual state; the coder is the
actuator. An officer commits a spec edit (a divergence opens); a **spec-diff watcher** detects it;
coders are woken to drive code back to equivalence; **convergence = the equivalence check returns clean.**
The spec commit *triggers* the dispatch (of a spec-slice brief, §3.1).

> **Confrontation corrections (rust-systems + dry-run coders).** This is **net-new wiring**, not an
> EXTEND of #1354 (which reconciles *brief FSM state*, unrelated to spec↔code). No fs/git watcher exists
> in the runtime; the closest wake primitive is `routine_tick_scheduler` (cron → `agentry:dreaming:
> triggers`), whose **consumer is unwired (#604)**. The watcher is a new daemon task in that shape,
> triggered by spec commits.
>
> **graph-specs as the diff function — scoped.** graph-specs is a stateless whole-namespace *equivalence
> snapshot* (CLI, invoked by `scripts/arch-check.sh`). In-tree it is consumed by **exit code only**; a
> structured per-concept divergence feed (it supports an ndjson form externally; the tree neither pins
> nor consumes it) and a **two-snapshot delta** (it has no since-SHA mode) are **net-new consumption**
> the watcher must add. A binary "converged? yes/no" is available today; "*which concepts* diverged, sized
> into slices" is not (§10 C-3).

> **Prose-blindness caveat (load-bearing, confirmed).** graph-specs sees only top-level `pub` types ⟷
> `##` headings (plus `pub trait` signatures behind a ` ```rust ` fence — so trait-method *signature*
> drift IS visible; v1 over-claimed total method-blindness). It is blind to prose, fields, and non-trait
> methods — exactly the "semantic clarification" an officer edits. Those changes carry a **behavior
> anchor** as done-condition (the `behavior-anchor-verifier` role + `brief_contract.md #### Behavior
> anchor verification` already exist and are wired). **But** the behavior anchor is a *done-condition*,
> not a *diff function* — it checks "a test for this behavior landed in the diff" (+ downstream CI), and
> it currently **rides the brief contract** the slice carrier must still carry. So prose changes have a
> done-condition but **no trigger/detector** — the "watcher triggers on the spec *text* diff" half is
> unowned (§10 C-4).

### 3.5 — Slice transmission along the concept ladder

Specs reach coders as **vertical slices cut along the concept ladder** (bounded context → concept →
sub-concept → member), **never along the file/module tree**. "Realize the X behavior — these concepts,
invariants, boundary" is a slice; "touch these modules" is verbs sneaking back through the dispatch grain.

> **Confrontation correction (dry-run coder, BLOCKER; DDD, AMEND).** The four-rung ladder is **doctrine
> prose in `CLAUDE.md`, not a machine seam.** `specs/dialect.md` parses a **flat h2/h3 list** ("each
> heading becomes a concept node") and **ignores H1** (the bounded-context level) and `####+` (members).
> graph-specs emits flat per-concept records with no sub-concept/member nesting. So "the spec's own
> ladder supplies the slice seams" has **no code expression today**. v2 marks ladder-machine-readability a
> **prerequisite**: either extend the dialect to parse H1-as-context + nesting, or rest slicing on the
> per-file-H1 convention (which the gate ignores). v1's "EXTEND `dialect.md`" / "EXTEND
> `architectural-control-loop.md`" verdicts are dropped — the former expands the *checker grammar* (a
> meta-spec change, not a concept EXTEND); the latter is a `docs/` file graph-specs cannot enforce.

---

## 4 — The design-time seam: dry-run coders confront, they do not author

The one point where code-reality enters is **step 5 — the dry-run coders**. They confront the circle's
draft against the real tree and emit **blockers / unclear / contradictions** — pinned and located,
**never decided** (the FrameReview contract, #1617, applied at *design time*). This very RFC is the
proof: the dry-run coders' findings above are what hardened it.

> **Confrontation clarification (clean-arch).** The dependency direction is one-way: the spec layer has
> **zero required dependency** on dry-run-coder output. Tensions are advisory, fed back to the officer
> circle (same layer) for re-framing; they are never a required input the spec *consumes*. The
> emit-only invariant (output carries only `(tension, location, annotation)`, no `corrected_frame`)
> enforces this structurally, REUSED verbatim from #1617.

---

## 5 — Agentry-native mandate, host bootstrap, fast-track transfer

**Target (agentry-native).** Officers, commandant, and council are agentry role-instances; the
reconciliation watcher is a daemon loop; deliberation is a topology. No host `TeamCreate` in the product
path.

> **Substrate reality (rust-systems officer).** Achievable today: spec-only-writer roles (read-only
> mount + no Edit/Write). **Not** achievable today: a *standing* role that hibernates and wakes across
> spec commits — every role is spawn→run→terminate under a 40-min reaper ceiling, FSM terminals
> Shipped/Failed only, no `wake_policy`. **The single biggest substrate gap.** Until a standing-engagement
> lifecycle lands (§10 C-9), the officer circle runs as **fresh per-spec-commit dispatch with Redis-held
> bounded-context memory** — stateless confrontation roles, deliberative coherence carried in Redis, not
> in a living container.

**Bootstrap (host-native, no `TeamCreate`).** The Captain session is the commandant-scribe; host
sub-agents (read-only/code-centric) are officers and dry-run coders. This is a *native* process — direct
sub-agents embodying the loop — and it is the prototype that produced this v2.

**Fast-track transfer.** Each host role maps to an agentry role-runner; the host watcher (a sub-agent
re-reading the spec diff) maps to the daemon loop. Sequenced in §9; dispatched as slices through this
loop once the first roles land.

---

## 6 — Resolution: who composes the spec (scoped)

The grounding found a conflict: `role-boundary-cut.md` (2026-06-07) says **Captain** owns intent/specs
with the Admiral as the human session; `next-next-admiral-captain-hierarchy.md` v3 says **Admiral**
authors specs and the Captain executes.

**This RFC resolves it *for spec-authoring purposes*** (the clean-arch officer notes `role-boundary-cut.md`
itself frames the broader tension as "surfaced, not resolved" — v2 does not claim a full vocabulary
reconciliation):

- **The officer circle composes specs** — distributed across officers (one per context), integrated by
  the commandant. Not a separate spec-authoring Admiral. (Consistent with `mission.md`: "cross-engagement
  allocation is the Admiral's, not this context's.")
- **The human (operator) directs and ratifies; does NOT author.** "Admiral" names the human's directing
  seat, not a spec-typing role.
- **v3's "Admiral authors specs" is corrected;** `role-boundary-cut.md`'s "Captain owns intent" is the
  closer ancestor, amended to *distribute* intent-ownership across the circle.

> **Surfaced bound (clean-arch, AMEND — C-8).** The commandant is the circle's **composition root**: the
> single point that integrates per-context specs into one artifact, and integration *is* a form of
> authority (which tension wins, which wording is chosen). "No independent design authority" must be
> bounded explicitly: **the commandant may integrate among officer-ratified alternatives and resolve
> mechanical wording conflicts; it may not introduce a design decision no officer ratified.**

---

## 7 — Anti-split-brain ownership map (v2)

| Surface | Owner today | This RFC |
|---|---|---|
| Brief as dispatch transport | `briefing.md`, `brief_sequencer` ingress | **REUSE** — kept; payload emptied to a spec-slice (§3.1) |
| Verb grammar inside the brief | `dogfood-protocol.md` (de-positioned, PR #1663), `captain_freshness.md` (verb types) | **RETIRE** authoring; explicitly re-scope/retire the verb pub-types or they orphan |
| Brief validation contract | `brief_contract.md` | **MUTATE** (not clean EXTEND) — re-scope H1 from "per brief" to the slice carrier |
| Reconciliation accountability (premise re-run, recon citation) | `brief_contract.md`, `recon_gate.md` | **REUSE** — but premise *authorship* in the slice world is open (C-7) |
| Brief-FSM-state reconciler | #1354 / `reconciler.md` (draft) | **REUSE the trigger shape only** — unrelated to spec↔code |
| Spec ⟷ code equivalence (the diff function) | `graph-specs` / `specs/dialect.md` | **REUSE** as a snapshot; add structured/delta consumption (net-new) |
| Spec-commit watcher | — *(none; closest: `routine_tick_scheduler`, consumer unwired #604)* | **CREATE** — net-new daemon task |
| Mission FRAME→DISPATCH loop | `mission.md` (RATIFIED, #1523) + #475 | **EXTEND** — composer role + officer wiring |
| Design-time frame confrontation | `RFC-frame-confrontation` / #1617 | **EXTEND** — design-time harness, emit-only REUSED |
| Behavior-anchor prose done-condition | `behavior-anchor-verifier` role + `brief_contract.md` | **REUSE** — but it rides the brief contract; re-attach in the slice carrier |
| Hierarchy (admiral/captain/officer) | `next-next-admiral-captain-hierarchy.md` + #611 | **EXTEND** + CREATE concept docs |
| Council-as-government | global §2b + `council/`; **distinct from `dreaming.md ## LessonCouncil`** | **EXTEND**; C-1 open (concept vs mode) |
| Officer / commandant / composer concept | — *(fwd ref `agent_contract.md`)* | **CREATE** |
| Concept-ladder slice seam | `CLAUDE.md` prose only; **not in `dialect.md`** | **PREREQUISITE** — dialect must parse H1/nesting first |
| Standing-officer lifecycle | — *(spawn→run→terminate only)* | **CREATE** — new lifecycle (C-9) |

### Rejected to avoid split-brain
- A `TeamCreate` council in the product path (operator #2). — A second spec-authoring Admiral (§6). — A
  new `council.md` that claims `dreaming.md`'s `LessonCouncil`/`CouncilVerdict` pub-types (DDD, BLOCKER —
  any council concept doc MUST carry a "Distinct from `dreaming.md ## LessonCouncil`" callout). — A new
  verb grammar (retired, not re-specified).

---

## 8 — Backlog link map

| Cluster | Issues |
|---|---|
| P2 anchor | #612 Commandant promotion |
| Composer role / inbound | #475 in-agentry composer, #476 gateway inbound intent |
| Reconcile / watcher | #1354 brief reconciler (shape-REUSE), #604 routine-tick consumer wiring, #1606 repo→inflight index |
| FrameReview seam | #1617 FrameReview formal, #1618 coder recon-lens, #537 freshness v2b |
| Officer hierarchy | #611 officer roster v0 |
| Council / dreaming crew (distinct ctx) | #606–#610, #698, #702, #692, #1594 |
| Self-improvement memory | #1335, #1336, #928, #474 |
| Slice / executor substrate | #158 pipeline composition, #723 Executor port, #728 NomadExecutor, #740 (repo,sha) materialization |

New issues needed: officer/commandant/composer **concept docs** (CREATE); the **spec-commit watcher**
(CREATE); the **standing-officer lifecycle** (CREATE); **dialect H1/nesting parse** (prerequisite for
§3.5); brief-payload **slice-carrier** re-scope.

---

## 9 — Bootstrap sequencing (host → agentry)

1. **Host-native dogfood** — run the loop on the host (sub-agents, no `TeamCreate`). *(Done for this RFC;
   v2 is its output.)*
2. **Ratify v2 + the contested ledger** (operator). §10 C-1…C-10.
3. **Transcribe to `specs/concepts/`** — composer/officer/commandant concept docs (CREATE), council
   (per C-1), slice-transmission (per C-2), the brief-as-slice-carrier re-scope. Captain authors the
   transcript PR; graph-specs two-way checked.
4. **Land prerequisites** — dialect H1/nesting parse (§3.5); spec-commit watcher daemon task; the
   standing-officer lifecycle (C-9) OR commit to per-commit-dispatch for v0.
5. **Land the agentry-native roles** as slices to the fleet: officer + commandant role-runners, the
   watcher loop. Coders implement against the pre-existing specs.
6. **Cut the host scaffold over** (SHA-fenced redeploy). The brief stays as transport throughout; only
   its payload and authoring altitude change.

---

## 10 — Contested-items ledger (open — for operator ratification)

> Emit-only items the commandant does not self-adjudicate. Officer positions recorded; **operator
> ratifies.**

- **C-1 — Council: distinct concept vs officer-circle-in-deliberation-mode.** *DDD officer:* CREATE
  `council.md` **with** a "Distinct from `dreaming.md ## LessonCouncil`" callout (a council concept
  already exists under `dreaming.md` with backing pub-types). *clean-arch officer:* favour **mode, no new
  doc** (a separate concept duplicates "these officers, deliberating" without new responsibility).
  *Commandant observation:* the mode reading **moots** the homonym (no new doc → no collision); operator
  to ratify mode-vs-concept.
- **C-2 — Slice transmission: own concept vs property of the loop.** *DDD officer:* CREATE
  `slice_transmission.md` (customer-supplier with the loop; owns dispatch-grain invariants
  independently). Operator to ratify.
- **C-3 — Watcher trigger granularity.** No diff-slicer exists; graph-specs emits flat per-concept records
  consumed by exit-code only; the ladder is not machine-readable (§3.5). *clean-arch:* must chunk at **H2
  concept granularity**, not spec-file granularity (use-case isolation), which requires the dialect
  prerequisite first.
- **C-4 — Prose-blindness done-condition.** Behavior anchors give a done-condition but no *detector*;
  they ride the brief contract. Is a behavior anchor **mandatory** on any prose-only spec diff, and where
  does it attach in the slice carrier?
- **C-5 — Host→agentry transfer fidelity.** Minimal native role/loop set preserving emit-only: a
  read-only confrontation role + `Message`-carried findings to a commandant aggregator + a `message_graph`
  edge (no new Rust types; a finding-payload schema is the only gap — #1617).
- **C-6 — Bootstrap chicken-and-egg.** Acceptable that the first RFC is host-cut while the spec it
  produces mandates native? (Operator + commandant.)
- **C-7 — Premise authorship in the slice world (§2).** Who authors the re-runnable `(claim, query,
  captured_result)` triples once the officer cannot read the tree? (clean-arch — load-bearing.)
- **C-8 — Commandant authority bound (§6).** Ratify the explicit limit: integrate ratified alternatives;
  never introduce un-ratified design.
- **C-9 — Standing-officer lifecycle (§5).** Build a new hibernate/wake lifecycle, or accept stateless
  per-spec-commit dispatch with Redis continuity for v0? (rust-systems — biggest substrate gap.)
- **C-10 — Verb-type retirement (§3.1).** Confirm explicit retirement/re-scope of `captain_freshness`
  verb pub-types and `brief_lifecycle ## DisagreementSummary.verb`, or they orphan under graph-specs.

---

## 11 — What this RFC does NOT do

- It does **not** author code, name a file/line, or pin an expression (v1's `.unwrap()` slip is removed).
- It does **not** start direction-setting work outside the active roadmap — it names and sequences the
  existing **P2 Commandant-promotion** track.
- It does **not** retire any cheap-model verifier tier, intake fence, or reviewer-claude review.
- It does **not** resolve C-1…C-10 — those graduate through the officer circle and the operator's
  ratification.

---

## Appendix A — Confrontation provenance (v2)

Host-native, no `TeamCreate`. Five sub-agents against worktree HEAD (graph-specs clean at confront time):
- **DDD officer** — partition must be cluster-per-officer; `LessonCouncil` homonym (BLOCKER for a new
  `council.md`); brief_contract is a MUTATE not EXTEND; C-1/C-2 → CREATE.
- **clean-arch officer** — §1 code-altitude self-violation (fixed); premise-authorship gap (C-7);
  "expensive pattern" reworded; commandant composition-root bound (C-8); §6 resolution scoped.
- **rust-systems officer** — no standing-officer lifecycle / no `wake_policy` / 40-min reaper ceiling
  (C-9, biggest gap); spec-only-writer roles ARE feasible today; watcher = net-new in the
  `routine_tick_scheduler` shape.
- **dry-run coder (dispatch/watcher)** — "delete the brief node" is a full substrate rewrite (BLOCKER);
  #1354 is an unrelated brief-FSM reconciler; the watcher and slicer are net-new; biggest reality-gap:
  the RFC removed the noun without naming its successor (v2 fix: brief = slice carrier).
- **dry-run coder (graph-specs/anchors)** — prose-blindness confirmed (with the trait-fence exception);
  behavior-anchor exists and is wired but is a done-condition not a detector and rides the brief contract
  (§3.1↔§3.4 coupling); the four-rung ladder is **not** in `dialect.md`; graph-specs consumed by
  exit-code only.
