# RFC — The Officer Circle: a spec-composer fleet and the spec→code reconciliation loop

**Status: DRAFT v3 — twice dry-run-confronted + council-deliberated; ledger resolved, two items (C-1, C-11) open for operator ratification.**
Dogfood of the operator loop (draft → officers amend/refute → dry-run coders confront the tree → edit →
final RFC → specs ⟷ graph-specs + cfdb). v1 was the lone Captain's solo draft. v2 (merged, PR #1664)
folded a first host-native confrontation. **v3 folds a second, comprehensive dry-run pass over the merged
v2** — five sub-agents against the post-merge tree, **no `TeamCreate`** — which falsified three claims v2
itself carried. The process that supersedes the lone Captain is the process that keeps catching the lone
Captain's optimism.

**v2→v3 — what the second pass corrected (facts the tree forced; v1→v2 history in PR #1664):**
- **The reconciliation-loop gap is the TRIGGER, not the consumer or the format.** No fs/git event source
  exists anywhere in the runtime; the only wake primitive is **cron** (time-driven). The trigger
  *consumer* (`meta_captain_dispatcher`) is already wired and routes `RoutineTick` — what's missing is
  *crew registration*, not the consumer (the "#604 unwired" line is a stale doc-comment). The structured
  **ndjson emitter is in the repo-pinned graph-specs binary and already invoked in-tree**
  (`archaeologist_runner`); net-new is the watcher's *parsing* + the two-snapshot delta. v2 mis-located
  all three (§3.4).
- **Verbs are NOT retired — PR #1663 was doc-only.** `build_coder_prompt` still hands the coder verbs as
  its SPEC; the verb is the **key of the `CoderDisagreed → OperatorDecision → captain decide`
  disagreement-park**, and **six** pub types orphan on retirement. Retirement is an FSM-spine *code*
  slice that first needs a named **successor disagreement-unit** — not a doc edit. v2's "retired (done)"
  was false (§3.1, C-10, C-12).
- **The premise spine C-7 leans on is unbuilt.** `AssertionAnchor` carries only `Cfdb/SpecConcept/
  Behavior` — no rg/ra-query query form, no `captured_result` field, no `FactAbsent` symbol in code. C-7
  is **blocked behind a premise-re-execution code slice**, not a design choice to ratify; candidate-(a)
  is fenced out by `arch-ban-third-grounding-type` (§2, C-7).
- **§9 transcription order inverts the gate.** A new concept H2 with no backing top-level `pub` type is
  gate-RED; the officer/commandant/composer concepts must stage through `specs/drafts/` and promote with
  their realizing slice. v2's step-3-before-step-4 is corrected (§9).
- **The context→officer partition has no machine carrier** (same gap as the ladder), and **C-9 is four
  disjoint absences, not two** (§3.2, §5, C-9).

**Owning issues (EXTEND/link, not reinvent):** this RFC NAMES and sequences the **P2 Commandant-
promotion** track. Anchors: **#612** (EPIC Commandant promotion), **#475** (in-agentry composer role),
**#611** (officer roster v0), **#1617** (FrameReview formal), **#1618** (coder recon-lens), **#1354**
(brief-FSM reconciler — *unrelated to spec↔code*), **#476** (gateway inbound intent), the dreaming crew
(**#606–#610, #698, #702** — a *distinct* context, §3.3), the self-improvement memory loop (**#1335,
#1336, #928, #474**), the execution substrate (**#158, #723, #728, #740**), and **#604** (RoutineTick
*crew registration* — the consumer is already wired).

**Operator constraints (this session, binding):**
1. **No code in the intent layer.** Captain is spec side, coder is implementation side; both own their
   side. A brief/spec that pins a file/line/expression is the Captain coding through a typewriter —
   forbidden regardless of size. *(The RFC's design stays at intent altitude; confrontation blocks cite
   tree reality as evidence, not as authored code.)*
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

> **This RFC is itself the evidence.** Twice now, dry-run coders reading the real tree have caught the
> lone Captain (here, the commandant-scribe) shipping confident claims the code contradicts — "verbs
> retired", "watcher just needs the consumer", "premises re-run at intake". None survived the tree. The
> officer circle is the institutional form of that catch.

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

> **C-7 is blocked on unbuilt code, not a design choice (dry-run, BLOCKER).** The input fence leans on
> "the daemon re-runs the `(claim, query, captured_result)` premise at intake." That machinery does not
> exist: `AssertionAnchor` carries only `Cfdb/SpecConcept/Behavior` — there is no rg/ra-query query form,
> no `captured_result` field, no `FactAbsent` symbol in code. The entire premise spine
> (`brief_contract.md #### Grounded-fact accountability`, `intake_validation.md #### Premise
> re-execution`) is spec-prose ahead of code, gate-green only because it is sub-pub-type prose. So C-7's
> "who authors the premise" cannot be ratified as design — it is **sequenced behind a premise-
> re-execution code slice** (the first precursor, §9). Candidate-(a) "the dry-run coder emits premise
> triples as a *new* typed output" is also **fenced out** by `arch-ban-third-grounding-type` (no third
> `{claim,query,result}` type beside `Assertion`/`Citation`) and collides with the emit-only FrameReview
> output — so any premise emission must REUSE `Assertion`/`AssertionAnchor`, and only after the variants
> exist.

---

## 3 — The architecture

Five moves. Each carries the twice-confronted verdict.

### 3.1 — Captain → spec-composer; the brief is emptied, not deleted

The Captain composes specs and RFCs. The brief is **reduced to a positionless spec-slice carrier**: a
pointer to the spec section it realizes + boundary + grounded premises. "They meet ONLY through the spec"
is achieved by *emptying* the brief of everything below the spec, **not** by deleting the dispatch unit —
the `Brief` is the Redis ingress, the `agentry:brief:*` keyspace, the FSM state-record, the permit unit,
and the reconciler's iteration unit, and every forward move still needs `dispatch_brief` as its actuator.

> **Verbs are NOT yet retired (dry-run, BLOCKER — corrects v2).** PR #1663 was **doc-only** — it
> de-positioned the verb grammar (stripped `file:line`), it did not retire it. `build_coder_prompt` still
> hands the coder its verbs as the authoritative SPEC. More: the verb is the **key of the deliberate-
> disagreement lifecycle** — `DisagreementSummary.verb` carries "the verb the coder did not apply"
> through `CoderDisagreed → OperatorDecision → captain decide accept/reject`. Retiring verbs without a
> **successor disagreement-unit** (C-12) drops the entire coder-disagrees / captain-decides spine.
> Retirement also orphans **six** graph-specs-coupled pub types (`VerbKind`, `Verb`, `StaleVerb`,
> `VerbFileState`, `VerbFreshnessOutcome`, `DisagreementSummary`), each H2-coupled — so it is a same-PR
> **code-deletion slice** (C-10), not a transcription-PR prose edit, and it must wait on the successor
> unit. (`docs/` verb prose — `dogfood-protocol.md`, `CLAUDE.md` — is gate-ignored and edits freely.)

> **The slice-carrier payload is unspecified (dry-run, BLOCKER — C-11).** "The payload is already opaque"
> is a *type* fact (`serde_json::Value`); the dispatch path reads structured keys out of it (`issue_body`,
> `base_branch`, `acceptance_criteria`). A slice carrier must still *define* what it carries. And the
> behavior anchor lives on `Brief.contract` (a separate typed field), **not** the payload — so the carrier
> is **both** fields: slice text in `payload`, premises/anchors on `contract`. The contract MUTATE
> ("per brief" → "per slice") is a clean re-scope **only at 1 slice = 1 brief**; slice↔brief cardinality
> must be pinned (C-11).

> **Verdict:** the composer ROLE is a CREATE at `specs/concepts/` (no owner; `captain_cli.md` is a
> dispatcher). `brief_contract.md`/`briefing.md` ownership is a semantic **MUTATE**, not a clean EXTEND.

### 3.2 — The officer circle: one officer = one bounded context

A **circle of officers** replaces the lone Captain; each owns exactly one bounded context.
Whole-namespace integrity becomes a property of the partition (each concept owned once, each distinct-from
an inter-officer contract) rather than one Captain's vigilance. The **commandant** is the circle's
**scribe/integrator**.

> **Confrontation corrections.** (DDD) "One officer = one bounded context" must commit to
> **cluster-per-officer**, not file-per-officer: `specs/concepts/` holds ~44 docs across ~7 functional
> clusters. The **authoring cluster** (briefing, brief_contract, captain_freshness, captain_ground,
> mission) — the one §3.1 most disrupts — must get a named owning officer. (rust-systems) "Wake-policy"
> does not exist; a *standing* officer is not representable today — near-term is **stateless dispatch-
> per-spec-commit with Redis-held continuity** (§5, C-9).
>
> **The partition has no machine carrier (dry-run, BLOCKER — corrects v2's framing).** `AgentRole` has no
> `bounded_context`/`owns_concepts` field, and the dialect ignores H1 (the bounded-context level). So
> "each concept owned once / distinct-from = inter-officer contract" is a **prose-only doctrine
> guarantee**, exactly like the §3.5 ladder — it has no structural carrier today. §3.2 must carry the same
> caveat §3.5 does: the integrity is convention until a context-ownership carrier is built.

### 3.3 — The council owns design quality, not only split-brain

The council is the **standing multi-lens design-quality government** — architecture, quality, efficiency,
*and* bounded-context integrity, each officer/lens a standing competence. It owns the **design forms** of
those properties (context structure, dependency direction, abstraction granularity, whether the concept
graph structurally requires an expensive **collaboration protocol** — forced broadcast vs point-to-point
ownership). It does **not** own the **implementation forms** (return shapes, visibility, unwraps,
clone-in-a-loop) — those are fences (cfdb / graph-specs / clippy) and the coder, *to the degree a fence
exists for them*. Quality is **designed in, not reviewed in.**

> **Confrontation corrections.** (clean-arch) "expensive *pattern*" reworded to "*collaboration
> protocol*" to stay at design altitude; the fence layer only enforces what fences exist for. (DDD) the
> **dreaming diagnostic crew** (#606–#610, #698) is a *distinct* bounded context (`dreaming.md`), not the
> officer-circle council; its `LessonCouncil`/`CouncilVerdict` are live pub types, so any council concept
> doc MUST carry a "Distinct from `dreaming.md ## LessonCouncil`" callout (C-1).

### 3.4 — The spec→code reconciliation loop

A desired-state loop: the spec namespace is desired state; the code is actual state; the coder is the
actuator. An officer commits a spec edit (a divergence opens); a **spec-diff watcher** detects it; coders
are woken to drive code back to equivalence; **convergence = the equivalence check returns clean.**

> **The gap is the TRIGGER, not the consumer or the format (dry-run, BLOCKER — corrects v2 on three
> counts).**
> 1. **No event source exists.** There is no fs/git watcher anywhere in the runtime; the only wake
>    primitive is **cron**. A cron tick cannot know a spec commit happened — it can only *poll-and-diff on
>    a schedule*. v2's "the spec commit triggers the dispatch" has **no mechanism**; the genuinely net-new
>    piece is a **git/fs commit-detection primitive**.
> 2. **The consumer is already wired.** `meta_captain_dispatcher` routes `RoutineTick` and is spawned at
>    boot; what's absent is **crew registration** for that arm, not the consumer (the "#604 unwired"
>    doc-comment is stale). The reusable seam is "register a crew against a trigger variant," smaller than
>    v2 implied.
> 3. **The structured emitter already exists in-tree.** graph-specs `--format ndjson` is in the
>    repo-pinned binary and is *already invoked* by `archaeologist_runner` — emitting one record per
>    diverged concept at H2 granularity. Net-new is the watcher's **parsing** of it + a **two-snapshot
>    delta** (graph-specs has no since-SHA mode). The binary "converged? yes/no" (0 records / exit 0) is
>    readable today.
>
> **#1354 is unrelated.** `specs/drafts/reconciler.md` reconciles *brief-FSM state* (a tokio poll over
> in-flight briefs); it shares no spec↔code machinery. "REUSE the trigger shape" salvages only the generic
> poll-loop idiom `routine_tick_scheduler` already provides — §7 must not double-count it.

> **Prose-blindness caveat (confirmed).** graph-specs sees only top-level `pub` types ⟷ `##` headings
> (plus `pub trait` signatures behind a ` ```rust ` fence — trait-method *signature* drift IS visible).
> It is blind to prose, fields, and non-trait methods — the "semantic clarification" an officer edits.
> Those changes carry a **behavior anchor** as done-condition (the `behavior-anchor-verifier` role + the
> `Brief.contract.assertions` field — both exist and are wired). **But** the behavior anchor is a
> *done-condition*, not a *detector*: it checks "a test for this behavior landed in the diff" (+ CI). So
> prose changes have a done-condition but **no trigger** — the spec-text-diff detector is the same
> unowned net-new primitive as (1) above (§10 C-4).

### 3.5 — Slice transmission along the concept ladder

Specs reach coders as **vertical slices cut along the concept ladder** (bounded context → concept →
sub-concept → member), **never along the file/module tree**. "Realize the X behavior — these concepts,
invariants, boundary" is a slice; "touch these modules" is verbs sneaking back through the dispatch grain.

> **Confrontation (confirmed).** The four-rung ladder is **doctrine prose in `CLAUDE.md`, not a machine
> seam.** `specs/dialect.md` parses a **flat h2/h3 list** and **ignores H1** (bounded context) and `####+`
> (members); graph-specs emits flat per-concept records with no nesting. So "the ladder supplies the slice
> seams" has no code expression today. Making it machine-readable is a **prerequisite** living in the
> *external* `graph-specs` repo, and it is **two independent deliverables** the ledger must not conflate
> (C-3): (i) **H1/nesting parsing** (the grammar — for the ladder seam) and (ii) **structured + delta
> output** (for the watcher's per-concept slicing). H2 is *already* parsed and *already* emitted as ndjson
> — the watcher's slicing needs (ii), not (i).

---

## 4 — The design-time seam: dry-run coders confront, they do not author

The one point where code-reality enters is **step 5 — the dry-run coders**. They confront the circle's
draft against the real tree and emit **blockers / unclear / contradictions** — pinned and located,
**never decided** (the FrameReview contract, #1617, applied at *design time*). This very RFC is the proof
— twice over.

> **Confrontation clarification (clean-arch).** The dependency direction is one-way: the spec layer has
> **zero required dependency** on dry-run-coder output. Tensions are advisory, fed back to the officer
> circle (same layer) for re-framing; never a required input the spec consumes. The emit-only invariant
> (output carries only `(tension, location, annotation)`, no `corrected_frame`) enforces this. *Note:
> `FrameReview` has no type yet and `specs/concepts/frame_review.md` does not exist — #1617 is the slice
> that lands both.*

---

## 5 — Agentry-native mandate, host bootstrap, fast-track transfer

**Target (agentry-native).** Officers, commandant, and council are agentry role-instances; the
reconciliation watcher is a daemon loop; deliberation is a topology. No host `TeamCreate` in the product
path. **Feasible today:** spec-only-writer roles (read-only mount + no Edit/Write — `reviewer-claude`
proves it), and a council = N officer roles fanning into a commandant aggregator node with a `GatePolicy`
(the `agentry-self-host-v0` topology already does N-into-1 fan-in).

> **The standing officer needs four things that do not exist (dry-run, BLOCKER — expands C-9 from two).**
> A role that outlives a single brief needs all of: (a) a `wake_policy`/trigger-binding field on
> `AgentRole`; (b) a **non-terminal resting FSM state** that survives brief-terminal without being
> `Failed` (terminals are only `Shipped`/`Failed`); (c) **reaper/orphan-sweep exemption** (every
> non-terminal brief is reaped at the 40-min ceiling); (d) a **trigger→wake consumer**. v2 named (a) and
> the ceiling; (b) and (c) are equally load-bearing and were missed. Until this lands, the officer circle
> runs as **fresh per-spec-commit dispatch with Redis-held continuity** — the only substrate-honest v0.

**Bootstrap (host-native, no `TeamCreate`).** The Captain session is the commandant-scribe; host
sub-agents (read-only/code-centric) are officers and dry-run coders. This is the prototype that produced
v2 and v3.

**Fast-track transfer.** Each host role maps to an agentry role-runner; the host watcher maps to the
daemon loop. Sequenced in §9.

---

## 6 — Resolution: who composes the spec (scoped)

`role-boundary-cut.md` says **Captain** owns intent/specs; `next-next-admiral-captain-hierarchy.md` v3
says **Admiral** authors specs and the Captain executes. **This RFC resolves it for spec-authoring
purposes** (the broader vocabulary reconciliation stays open, per `role-boundary-cut.md`'s own framing):

- **The officer circle composes specs** — distributed across officers, integrated by the commandant. Not
  a separate spec-authoring Admiral. (Consistent with `mission.md`: "cross-engagement allocation is the
  Admiral's, not this context's.")
- **The human (operator) directs and ratifies; does NOT author.** "Admiral" names the human's directing
  seat, not a spec-typing role.
- **v3's "Admiral authors specs" is corrected;** "Captain owns intent" is amended to *distribute* across
  the circle.

> **Surfaced bound (clean-arch — C-8, council-tightened).** The commandant is the circle's **composition
> root**, and integration *is* authority. Bound it: the commandant may integrate among officer-ratified
> alternatives and resolve **synonym selection and prose consistency only**; it may **not** resolve
> conflicting design intents (REUSE vs CREATE, EXTEND vs MUTATE on the same surface — those re-refer to the
> officer circle or operator) and may **not** introduce a design decision no officer ratified.

---

## 7 — Anti-split-brain ownership map (v3)

| Surface | Owner today | This RFC |
|---|---|---|
| Brief as dispatch transport | `briefing.md`, `brief_sequencer` ingress | **REUSE** — kept; payload re-scoped to a slice carrier (both `payload` + `contract`) |
| Verb grammar + the disagreement-park spine | `build_coder_prompt`; `captain_freshness.md` (verb pub-types); `brief_lifecycle.md ## DisagreementSummary` | **RETIRE via a code slice** — needs a successor disagreement-unit first (C-12); six coupled pub-type deletions (C-10) |
| Brief validation contract | `brief_contract.md` | **MUTATE** — re-scope "per brief" → "per slice" (clean only at 1:1, C-11) |
| Premise re-execution machinery | `brief_contract.md`/`intake_validation.md` (**spec-prose ahead of code**) | **PRECURSOR CODE SLICE** — `AssertionAnchor` lacks the query forms + `captured_result` (C-7) |
| Brief-FSM-state reconciler | #1354 / `reconciler.md` | **UNRELATED** — only the generic poll-loop idiom is shared; do not double-count |
| Spec ⟷ code equivalence (diff function) | `graph-specs` ndjson (pinned, already invoked by `archaeologist_runner`) | **REUSE** — add watcher *parsing* + two-snapshot delta |
| Spec-commit **event source** | — *(none; only cron exists)* | **CREATE** — net-new git/fs commit detector |
| RoutineTick consumer | `meta_captain_dispatcher` (wired) | **REUSE** — register a crew for the arm (#604), not "wire the consumer" |
| Mission FRAME→DISPATCH loop | `mission.md` (RATIFIED #1523) + #475 | **EXTEND** — composer role + officer wiring |
| Design-time confrontation / FrameReview | `RFC-frame-confrontation` / #1617 (**no type yet**) | **EXTEND** — design-time harness, emit-only |
| Behavior-anchor done-condition | `behavior-anchor-verifier` role + `Brief.contract.assertions` | **REUSE** — stays on `contract`, not `payload` |
| Hierarchy (admiral/captain/officer) | `next-next-admiral-captain-hierarchy.md` + #611 | **EXTEND** + CREATE concept docs (via `specs/drafts/`) |
| Council-as-government | global §2b + `council/`; **distinct from `dreaming.md ## LessonCouncil`** | **EXTEND**; C-1 open (concept vs mode) |
| Officer / commandant / composer concept | — *(fwd ref only)* | **CREATE via `specs/drafts/`** (gate-RED as bare H2) |
| Context→officer ownership carrier | — *(no `AgentRole` field; dialect ignores H1)* | **CREATE** — partition is prose-only until built |
| Concept-ladder slice seam | `CLAUDE.md` prose; **not in `dialect.md`** | **PREREQUISITE (external)** — split H1-parse vs delta-output (C-3) |
| Standing-officer lifecycle | — *(spawn→run→terminate only)* | **CREATE** — four absences (C-9) |

### Rejected to avoid split-brain
- A `TeamCreate` council in the product path (operator #2). — A second spec-authoring Admiral (§6). — A
  `council.md` claiming `dreaming.md`'s `LessonCouncil` pub-types. — A new verb grammar. — A third
  grounding type for premises (fenced by `arch-ban-third-grounding-type`; reuse `Assertion`).

---

## 8 — Backlog link map

| Cluster | Issues |
|---|---|
| P2 anchor | #612 Commandant promotion |
| Composer role / inbound | #475 in-agentry composer, #476 gateway inbound intent |
| Reconcile / watcher | #604 RoutineTick crew registration, #1606 repo→inflight index *(#1354 is brief-FSM, unrelated)* |
| FrameReview seam | #1617 FrameReview formal (+ concept doc + type), #1618 coder recon-lens, #537 freshness v2b |
| Officer hierarchy | #611 officer roster v0 |
| Council / dreaming crew (distinct ctx) | #606–#610, #698, #702, #692, #1594 |
| Self-improvement memory | #1335, #1336, #928, #474 |
| Slice / executor substrate | #158 pipeline composition, #723 Executor port, #728 NomadExecutor, #740 (repo,sha) materialization |

New issues needed: **premise-re-execution machinery** (precursor, C-7); **successor disagreement-unit**
(precursor, C-12); officer/commandant/composer **concept docs via `specs/drafts/`**; the **spec-commit
event source**; the **standing-officer lifecycle** (C-9); the **context→officer ownership carrier**;
external graph-specs **H1/nesting parse** + **delta output** (C-3); brief-payload **slice-carrier**
re-scope (C-11).

---

## 9 — Bootstrap sequencing (host → agentry) — re-ordered

The dry-run pass showed two **code precursors** must land before the *type-promotion* steps, or the
promoted concepts reference machinery that does not exist. **Council clarification (clean-arch):** 0a/0b
gate **step 5** (promotion of pub types into `specs/concepts/`), **not step 3** (prose drafting into
`specs/drafts/`, which is gate-ignored and may proceed right after ratification):

0a. **Premise-re-execution slice** — land the `AssertionAnchor` query forms + `captured_result` +
   `FactAbsent` so C-7 has something real to resolve against (REUSE `Assertion`; the fence forbids a third
   type).
0b. **Successor disagreement-unit slice** — define what the coder disagrees *against* and the captain
   *decides on* once verbs retire, so the `CoderDisagreed → OperatorDecision` spine survives.

1. **Host-native dogfood** — run the loop on the host (sub-agents, no `TeamCreate`). *(Done — v2, v3.)*
2. **Ratify v3 + the contested ledger** (operator). §10.
3. **Transcribe via `specs/drafts/`** — officer/commandant/composer concepts pre-land in `specs/drafts/`
   (gate-ignored); only **prose extensions of existing concept docs** land in `specs/concepts/` in the
   transcript PR. A bare new H2 with no backing pub type is gate-RED — it promotes into `specs/concepts/`
   **with** its realizing slice (step 5), per the same-PR coupling.
4. **Land prerequisites** — the spec-commit event source; the external graph-specs H1/nesting parse +
   delta output (C-3); the standing-officer lifecycle (C-9) OR commit to per-commit-dispatch for v0.
5. **Land the agentry-native roles** as slices: officer + commandant role-runners, the watcher loop;
   each promotes its drafted concept doc into `specs/concepts/` with its pub type.
6. **Retire verbs** (C-10/C-12 code slice) once the successor disagreement-unit is live.
7. **Cut the host scaffold over** (SHA-fenced redeploy). The brief stays as transport throughout.

---

## 10 — Resolved ledger (council-deliberated; ‡ = open for operator ratification)

> A host-native council (DDD, clean-arch, rust-systems, SOLID — no `TeamCreate`) deliberated v3's ledger.
> Converged items are folded; the one genuine split carries the majority + recorded dissent; **‡ marks
> the calls the operator must ratify.** Per C-8, the commandant integrates officer-ratified alternatives
> only — it does not decide the ‡ items.

- **C-1 ‡ — Council = CREATE `council.md` (majority 2–1; DDD dissents for mode).** clean-arch + SOLID:
  CREATE a distinct `council.md` (staged in `specs/drafts/`, "Distinct from `dreaming.md ## LessonCouncil`"
  callout, promoted with its first backing pub type) — design-governance and lesson-promotion have
  independent change cadences and zero shared pub types (CCP/CRP), and "mode" collapses the moment any
  council artifact acquires a type (the §5 GatePolicy fan-in; the C-5 terminal). DDD: mode, to avoid a
  second owner of the word "council." **Commandant recommends CREATE; operator ratifies.**
- **C-2 — RESOLVED: distinct concept, drafted now, promoted when machine-expressible.** SOLID (orthogonal
  change axes — trigger vs slice-grain → distinct component) and DDD (no machine carrier until C-3)
  reconcile: a distinct concept that pre-lands as prose in `specs/drafts/` and earns a gate-backed heading
  only when the C-3 prerequisite lands.
- **C-3 — accepted:** two independent external `graph-specs` deliverables (H1/nesting parse vs delta
  output); the watcher needs delta output, not H1 parse.
- **C-4 — RESOLVED:** the behavior anchor stays on `Brief.contract`, not `payload`; "mandatory on a
  prose-only diff" is deferred to the (missing) spec-text-diff detector.
- **C-5 — RESOLVED: no new FSM terminal.** The commandant maps onto `Shipped` (integrated) / `Failed`
  (irreconcilable) / `ReworkNeeded → Walking` (ratified-with-open-items); an "advisory" signal is a
  payload convention on `Shipped`, not a state (rust-systems).
- **C-6 — accepted:** no tree blocker; `specs/drafts/` staging resolves it.
- **C-7 — accepted:** premise spine unbuilt; blocked behind §9.0a; reuse `Assertion` (third-type fence).
- **C-8 — RESOLVED, wording tightened (folded into §6).** The commandant may resolve synonym/prose
  consistency only; conflicting design intents (REUSE vs CREATE, EXTEND vs MUTATE on the same surface)
  re-refer to the circle or operator.
- **C-9 — RESOLVED: v0 = stateless per-spec-commit dispatch with Redis continuity** (unanimous); the
  standing-officer lifecycle (four absences) is a sequenced follow-on issue, not a v0 gate.
- **C-10 — accepted:** verb retirement is a same-PR code-deletion slice (six coupled pub types), gated on
  C-12.
- **C-11 ‡ — RESOLVED shape; cardinality-permanence for operator.** Carrier = `payload` (slice text) +
  `contract` (premises/anchors) — an ISP-clean split (coder reads `payload`, daemon reads `contract`).
  **1:1 (one brief = one slice = one contract) must be pinned as a hard invariant** (SOLID): N:1 forces
  coder + daemon + verifier to change together on any type-system change (CCP). **Operator ratifies 1:1 as
  permanent vs a v0 simplification.** *(Note: spec says `Brief.payload.contract`; code has top-level
  `Brief.contract` — the transcript resolves the discrepancy.)*
- **C-12 — RESOLVED: the successor disagreement-unit is `SpecSliceRef`** (concept-doc + heading —
  position-free). EXTEND `DisagreementSummary` with a `spec_ref` field (prose extension, lands in the
  precursor); `SpecSliceRef` is a CREATE via `specs/drafts/`, promoted with §9.0b. The `CoderDisagreed →
  OperatorDecision → captain decide` spine is unchanged — the coder disagrees against the spec-section, the
  captain decides whether it was correctly authored (rust-systems).
- **C-13 — RESOLVED (unblocked by C-12): retire the verb-freshness pub-types with the C-10 slice;**
  premise-re-execution (§9.0a) is the successor "spec-section freshness" — the freshness gate is already
  doctrinally the advisory mirror superseded by premise re-execution.
- **Partition — RESOLVED: seven clusters; `brief_contract.md` is shared-kernel.** SOLID: it straddles the
  authoring + intake clusters (and `dreaming.md` reuses `AssertionAnchor`), so it belongs to
  `shared_kernel` under commandant integration, not a single cluster-officer. The disrupted **authoring
  cluster** (briefing, brief_classification, brief_retry_budget, captain_freshness, captain_ground,
  mission) gets a named Briefing Officer (#611).

---

## 11 — What this RFC does NOT do

- It does **not** author code, name a file/line, or pin an expression. Confrontation blocks cite tree
  reality as evidence, not as authored design.
- It does **not** start direction-setting work outside the active roadmap — it names and sequences the
  existing **P2 Commandant-promotion** track.
- It does **not** retire any cheap-model verifier tier, intake fence, or reviewer-claude review.
- It does **not** resolve C-1…C-13 — those graduate through the officer circle and the operator's
  ratification.

---

## Appendix A — Confrontation provenance

**v2 (first pass, PR #1664)** — 3 officers + 2 dry-run coders: brief is a slice carrier not deleted;
#1354 unrelated; ladder is prose not a seam; no standing-officer lifecycle; removed a code-altitude slip.

**v3 (second pass, this PR)** — 5 dry-run coders against the merged tree, no `TeamCreate`:
- **brief-as-slice-carrier** — verbs NOT retired (PR #1663 doc-only); verb is the disagreement-park key;
  six coupled pub types; payload schema + cardinality unspecified (C-10/C-11/C-12).
- **reconciliation watcher** — the gap is the TRIGGER (no event source; only cron); consumer already
  wired; ndjson emitter pinned + already invoked; #1354 double-count.
- **officer/council substrate** — standing officer = four absences; spec-only-writer + council fan-in
  feasible today; partition has no machine carrier; `LessonCouncil` homonym live.
- **ladder + prose oracle** — confirmed; C-3 prerequisite is two external deliverables; behavior anchor
  stays on `Brief.contract`, not `payload`; prose convergence oracle not buildable today.
- **transcription + premises** — premise spine unbuilt (C-7 blocked on code); §9 step order inverts the
  gate (must stage via `specs/drafts/`); verb retirement is a same-PR code-deletion slice.

## Appendix B — Council deliberation (v3 → resolved ledger)

Host-native council, no `TeamCreate`: DDD, clean-arch, rust-systems, SOLID deliberating v3's contested
ledger (each lens seeing the others' recorded positions — a deliberation, not a fan-out).

- **The one split — C-1.** DDD flipped *to* mode (avoid a second "council" owner / Shared Kernel);
  clean-arch flipped *away from* mode and SOLID joined it (independent change cadences + the inevitability
  of a typed council artifact ⇒ CREATE). Majority CREATE; DDD dissent recorded; **operator ratifies.**
- **Converged.** C-2 (distinct concept, drafted, promoted at C-3); C-5 (no new terminal — `Shipped` /
  `ReworkNeeded` / `Failed`, advisory = payload convention); C-8 (tightened — synonym/prose only); C-9
  (stateless v0, standing-officer = follow-on issue — unanimous); C-12 (`SpecSliceRef` successor,
  EXTEND `DisagreementSummary`); C-13 (retire verb-freshness with C-10; premise-re-execution is the
  successor freshness); the seven-cluster partition with `brief_contract.md` as shared-kernel.
- **Operator-ratify (‡).** C-1 (mode vs CREATE) and C-11 (1:1 cardinality permanent vs v0 simplification).
- **Tree corrections carried.** `archaeologist_runner` invokes `graph-specs check --json` (not `--format
  ndjson`) — the coder reconciles the exact delta shape against the binary; the §9 precursors gate
  *type-promotion* (step 5), not prose drafting (step 3).
