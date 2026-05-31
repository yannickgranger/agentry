# Business-domain (agentry runtime doctrine) — round 1

**Lens:** Commandant / officer / runner protocol; v2 north star ("methodology is data, not runtime"); captain-doctrine operational realities; dogfood-paradox + OSS-hygiene invariants.

**Mode (per operator reframe):** **migration archaeology**, not green-field design council. The split-brain target.md describes is not an open design question — it is the **unfinished tail of the L.1 → 396a → 396b-1 → 396b-2 → 396b-3 → E/1 migration sequence**. The destination is already documented in three separate "Pattern 3 (#397)" forward-references in `specs/concepts/brief_lifecycle.md` and one in `crates/orchestrator-runtime/src/lifecycle_driver.rs:429`. The doctrine lens's job is to inventory the doctrine debt left behind, audit how the prior migration steps staged themselves, and apply that pattern to closing the tail.

**Lens isolation respected:** I have not read `clean-arch-r1.md` (the only sibling that exists at the time of writing).

---

## Archaeology

### A1 — The phase enum IS the violation `docs/PROPOSAL.md` already condemns

`PROPOSAL.md` line 18-20 names the disease in the bluntest possible terms:

> v1 tried to teach Rust the meaning of "discover", "prescribe", "gate", "ship". 30,556 lines of enforcement code. 24% of the codebase. Commit cadence went 924/month → 96/month. **The orchestrator ate itself.**

And line 348 lists the anti-pattern verbatim:

> **No methodology in Rust. TeamTopology YAML or nothing.**

The current `BriefState` enum (`crates/orchestrator-types/src/lifecycle.rs:97-110`, transcribed in `target.md`) carries the variants `Authoring`, `Verifying`, `Reviewing`, `Reworking`, `Shipping`, `Watching`, `Extension`, `AwaitingCaptainDecision`. Every one of those names is a **methodology word** — they are not generic primitives; they are the specific phase shape of `agentry-self-host-v0.json`. Read the topology side by side with the enum (target.md line 112-119) and the duplication is structural. **This is `30,556 lines of enforcement code` in miniature, caught early.** The growth direction is identical: every new methodology shape (F6b's `AwaitingCaptainDecision`, ad-hoc reattach state for #487/#493) accretes into Rust types instead of into JSON.

### A2 — "Pattern 3 (#397)" appears FOUR times in the codebase as forward-deferred work

This is the smoking gun for the migration-archaeology framing. Concrete inventory:

| Location | Comment |
|---|---|
| `specs/concepts/brief_lifecycle.md:254` | "Pattern 3 (#397) collapses the phase enum entirely; this auto-skip is the **tactical bridge**." |
| `specs/concepts/brief_lifecycle.md:374` | "Pattern 3 (#397) **will lift this** to per-edge config in topology JSON." |
| `specs/concepts/brief_lifecycle.md:385-386` | "Pattern 3 (#397) **lifts the hardcoded `AllMustPass` policy** to per-edge config in the topology JSON." |
| `crates/orchestrator-runtime/src/lifecycle_driver.rs:428-429` | "Policy is hardcoded `AllMustPass` for both phases — Pattern 3 (#397) **lifts policy to per-edge config** in topology JSON." |

**Every one of these is doctrine debt with a known destination.** The prior council (lifecycle-state-machine, 2026-05-02) explicitly scoped to MVP scaffolding and parked Pattern 3 as the final step. The phrase "tactical bridge" appears in the spec itself — the spec **acknowledges its own provisional shape**.

The doctrinal weight of this is significant: in agentry, when a spec says "tactical bridge", that is a self-reported audit of doctrine drift. It is the prior council's honest admission that the shape they shipped was not the runner-doctrine destination, only the cheapest way to close #246/#396 without blocking on the topology-driven walker. **#397 is the explicit completion of work the prior council started, not a new architectural direction.**

### A3 — The migration sequence so far, with doctrine lens annotations

Reconstructed from `brief_lifecycle.md` and `target.md`:

| Step | What landed | Doctrine direction |
|---|---|---|
| **L.1 (#246)** | Pure FSM types + `handle()` + `BriefState` enum + `BriefStateRecord`. Phase enum 1:1 with v0 topology. | **Provisional** — explicitly MVP per prior council synthesis line 250 "workflows-as-data is orthogonal — sits ABOVE the FSM". |
| **L.2** | Daemon wiring, projection, persisted state stream. | **Provisional** — projector consumes phase-enum FSM. |
| **396a** | Additive precursor: `GatePolicy`, `GateConfig`, `PhaseGates`, `Decide` types + pure `decide` fn. No behavior change. | **Forward to data** — gate policy as a typed value, ready to be lifted out of code. |
| **396b-1** | `BriefEvent::AcVerifierDone/ReviewerDone` gain `role_name` field, multiset-key prerequisite. | **Forward to data** — events become topology-keyable. |
| **396b-2** | `BriefState::Verifying/Reviewing` carry `received` / `expected` / `policy` fields. `build_phase_gates(team)` daemon-side projection. **Policy still hardcoded `AllMustPass`.** | **Half-step** — gate config is now data IN the state, but the data source is still Rust code, not the topology JSON. `lifecycle_driver.rs:428-429` explicitly flags this as Pattern-3 work. |
| **396b-3** | `handle()` accumulates evidence + calls `decide()`. Closes the silent-drop bug (#396). | **Behavior-correct under provisional shape** — the FSM is now parallel-aware, but the phase enum still drives transitions. |
| **E/1** | Empty-phase auto-skip (the `lifecycle.md:254` "tactical bridge"). When a topology has no role of a phase's class, FSM short-circuits through that phase. | **Pure tactical bridge** — added solely so leaner topologies don't fail with `DaemonError`. The spec text itself names the structural cause: "the FSM phase enum is denser than the topology DAG" — i.e. the methodology in Rust is denser than the methodology in data. The bridge papers over the density mismatch. **#397 deletes the bridge by deleting the cause.** |
| **#397 (this council)** | Collapse phase enum; FSM becomes generic walker over topology DAG. | **Doctrine destination** — completes the L.1 → E/1 sequence. |

**Two things this archaeology surfaces:**

1. **The migration has been entirely additive so far.** Every step added types or fields without removing the phase-enum spine. The deferred work is the *subtractive* step. From `feedback_no_tech_debt_for_speed`: subtractive steps are exactly what most needs the fence (otherwise the deletion gets reverted by a future "convenience" addition). The cfdb ban rules in synthesis must land WITH the deletion, not after.

2. **Each prior step carried a forward reference to its successor.** 396a's spec explicitly named 396b. 396b-2 explicitly named 396b-3. 396b-3 and E/1 explicitly name #397. This is good archaeology hygiene — the prior council documented the migration tail. The council's job here is to *honor* those forward references, not invent a different destination.

### A4 — The runner spec already named the rule that's being violated

`specs/concepts/runner.md` line 11-22 enumerates the runner's three catalogs: **Roles, Workflows (TeamTopology), Vocabulary**. **Phases are not in that list.** The spec is already correct; the code drifted from the spec. This is enforcement of a doctrine that already exists in the canonical concept document — `runner.md` was authored under EPIC #182 with the runner-as-engine framing as its founding claim.

The spec line 7-10: *"the engine executes message graphs; the Commandant authors them."* The phase enum is the engine **opining** about message-graph shape. That opinion is what `agentry is a runner, not a composer` (memory, originSession `e2d224dd`, 2026-04-29) names as the v1 failure mode:

> When Commandant intent diverges from agentry's hardcoded shape, every divergence becomes a Rust release.

Empirical evidence accumulated since that memory was written:
- F6b (`AwaitingCaptainDecision`) was a Rust release — the captain-decide concept didn't exist in the topology vocabulary, so it had to land as a phase-enum variant.
- 471a/471b/487a were Rust releases — reattach for each phase needed per-phase Rust code because the role chain isn't projection-derivable today.
- E/1 (empty-phase auto-skip) was a Rust release — it shouldn't exist at all under the runner doctrine. Topologies with no verifier role should simply not have that node, not require Rust to "skip past" it.

Each of these is exactly the failure mode the memory predicted.

### A5 — The split-brain has THREE loci, not two

`target.md` enumerates loci as (a) `lifecycle.rs::BriefState` enum + (b) `lifecycle_driver.rs::build_phase_gates` bridge. From the runtime-doctrine lens there is a third:

(c) **`daemon::handle_brief` (line 501) IS the topology-driven DAG walker** today. It already reads the team JSON, fans out roles per `message_graph`, routes messages. It is a working runner. The phase enum sits *next to* it as a parallel statefulness layer — the daemon walks the topology AND independently maintains a phase-enum projection of where it is. That projection is gratuitous because the topology + trace already pin position.

This matters for migration shape: #397 is not "build a new walker" — the walker exists. It is **"delete the parallel statefulness layer; let the existing walker be the only model."** That reframing constrains slice decomposition: the sequence cannot start with "build the new walker" (it's already built). It must start with "make the existing walker's position observable" (i.e. persist `node_id` somewhere readable), then "stop maintaining the phase-enum projection" (replace `BriefState::Verifying` etc. with `BriefState::Walking { node_id, evidence }` references), then "delete the dead code".

### A6 — The captain-doctrine workflow gap

`docs/captain-doctrine.md` line 12-20 enumerates `RedeployTarget::{Daemon, OrchestratorCli, CaptainCli}`. None of those is "topology" or "team". The current operator workflow assumes that **team JSON changes do NOT require redeploy** — they require an `orchestrator seed` re-run (line 332-334 of `dogfood-protocol.md`).

This is doctrinally consistent with "methodology is data" — data updates don't recompile the runtime. But the current code violates the doctrine because changes to the phase enum (which IS the methodology) DO require a redeploy_required Daemon. So today, an operator-facing change like "add an `awaiting-arch-review` step to agentry-self-host-v0" is a Rust release + `RedeployTarget::Daemon` + swap. **After #397, the same change is a JSON edit + `orchestrator team register` + new brief dispatch.** No redeploy.

The captain-doctrine document needs an update in the same window: a new section "**Topology-only changes**" stating that adding/removing a node, changing fan-in policy, or adding an operator-gate is a JSON edit, NOT a `RedeployTarget`. Synthesis must list this as a required follow-on doc edit landing alongside slice (e) (legacy variant deletion).

This is an operator-facing improvement that is the MOST visible payoff of #397. It must be documented in the same window so the operator workflow gets the benefit immediately rather than via folklore.

### A7 — The dogfood-paradox migration question

`CLAUDE.md` line 7-15 (the cutoff): every change to agentry is a brief dispatched into agentry-self-host-v0. This refactor will ship as one or more briefs run by the same daemon whose phase-enum statefulness is being deleted.

**Critical: how did 396a→396b-3→E/1 stage themselves through the dogfood pipeline?** This is the operator's "what does the prior 396a→396b-3 sequence teach" question. Reading the migration step labels:

- **396a was additive only.** New types, no behavior change. Daemon swap was safe — old briefs in flight saw no behavior difference, new briefs got the same behavior.
- **396b-1 was additive only.** New field on `BriefEvent::AcVerifierDone`/`ReviewerDone`, default-OK on deserialize for old events on the trace stream. Daemon swap safe.
- **396b-2 added fields to `BriefState::Verifying/Reviewing`** but kept the serial-first-event semantics. Daemon swap was risky if there were in-flight Verifying/Reviewing briefs at swap time — old `BriefStateRecord` JSON in Redis would be missing the new fields, requiring serde defaults or a migration.
- **396b-3 changed `handle()` behavior.** Mid-flight briefs at swap time would have the old behavior up to the swap moment, then new behavior afterward. The trace stream would replay through the new `handle()`, so the final state would be correct — but the projector's incremental writes pre-swap and post-swap could differ.
- **E/1 added a new transition arm.** Topologies that previously failed with `DaemonError` now auto-skip; behavior change for in-flight briefs at swap time was bounded.

**Pattern: every step was either purely additive (safe swap) or had a serde-default fallback that papered over the in-flight gap.** No step required a dispatch freeze. No step required an in-flight drain.

**For #397, the equivalent staging pattern would be:**

1. **Slice a (additive):** Promote gate policy to topology JSON. Add `GatePolicy` field to `MessageEdge` in `TeamTopology`. `build_phase_gates` reads from there if present, falls back to `AllMustPass` if absent. Old topologies (no field) keep working; new topologies can declare per-edge policy. Safe swap.
2. **Slice b (already shipped per #397 issue body):** "Daemon constructs gate map from team config at brief dispatch (#396 already shipped this; folded in)." — no work.
3. **Slice c (additive shape):** `BriefState::Verifying` and `Reviewing` gain a `node_id: NodeId` reference field. `build_phase_gates` populates it. The new field is descriptive, not load-bearing. Safe swap with serde defaults for legacy state records.
4. **Slice d (subtractive shape) — THE CUTOVER:** Replace the phase-enum variants with `BriefState::Walking { node_id, evidence, retry, run_data }`. This is the breaking step. Two sub-options:
   - **d-i (recommended):** Land Walking *alongside* the legacy variants. Daemon swap; new briefs use Walking, in-flight briefs in legacy variants finish under legacy code. Wait until inventory of legacy-variant `BriefStateRecord`s in Redis hits zero (probably <30 min for the current throughput). Then land slice e.
   - **d-ii (rejected):** Hard cutover, drain dispatch, swap. Imposes operator-facing freeze; doesn't actually need to.
5. **Slice e (deletion):** Remove legacy variants. The lifecycle module gets ~300 LOC smaller. Safe swap (no in-flight briefs in legacy variants by precondition).
6. **Slice f (spec rewrite):** Author new `brief_lifecycle.md`. graph-specs check happens to track the deletion. Status: draft → ratified per `architectural-control-loop.md` line 215-220.

**This is graceful self-modification, not stop-the-world.** The dogfood paradox is satisfied because every individual brief swap is safe. The key insight from the prior migration sequence is that **#397 should follow the same additive-then-subtractive pattern that 396a→396b-3 used**. It is NOT a rip-and-replace. It is "land the new shape additively, wait for in-flight legacy state to drain naturally, then delete the old shape."

This is a meaningful revision of my Q3 lean from the green-field framing. **The migration archaeology answer is "additive coexistence with natural drain", not "hard cutover with operator-mediated freeze".** Hard cutover is what you do when the migration was never staged. The 396a→396b-3 sequence proves that's not the situation here.

### A8 — Q4 (`AwaitingCaptainDecision`) — was 449a doctrine drift?

The operator's question is direct: was adding `AwaitingCaptainDecision` to the very enum #397 is collapsing a doctrine drift, or a legitimate intermediate state worth carrying through?

**Doctrine answer: it was a doctrine drift, BUT a forgivable one given the timeline, AND the F6b epic content (the captain-decide primitive) is genuinely valuable and survives the migration.**

Breaking this down:

- **The drift:** F6b shipped 2026-05-10 (today). #397 is also being deliberated 2026-05-10. At authoring time, F6b's spec author knew (or should have known) that `BriefState` was scheduled for collapse — three "Pattern 3 (#397)" forward-references already existed in the same spec file F6b was extending. Adding a new variant to a doomed enum is doctrine drift: it moves the system AWAY from the destination instead of TOWARD it.
- **The forgiveness:** F6b had a specific operator need (capture coder-disagreement so the captain can decide whether to accept the disagreed-form output). The need predates #397's being scheduled for THIS week. Holding F6b until #397 lands would have either (a) blocked the operator workflow on a multi-day refactor, or (b) required F6b to author the captain-decide primitive in a half-migrated world. Neither is obviously better than "ship F6b on the existing shape, eat the additional collapse work for #397". The F6b epic body explicitly notes that 449a "lands the FSM types only" — i.e. the author was aware they were extending the soon-to-be-collapsed surface.
- **The legitimacy that survives:** The captain-decide *concept* is genuine and IS worth carrying through. The `DisagreementSummary` struct is genuine. The `captain decide accept|reject` CLI is genuine. The operator workflow F6b enables is genuine. **The variant name `AwaitingCaptainDecision` is what doesn't survive.** What survives, restated in the post-#397 shape:
  - Topology declares an `operator-decision` node with a marker like `gating: "operator_input"`.
  - `BriefState::Walking { node_id }` parks at that node when reached.
  - `RunData::OperatorDecision { disagreements: Vec<DisagreementSummary> }` carries the data.
  - `BriefEvent::CoderDisagreed` survives unchanged (it's an event, not a state).
  - `captain decide accept|reject` CLI survives unchanged (it writes a `captain_decision` event addressed to a `node_id`).
- **Net assessment:** F6b was an **expected and acceptable transient cost** of running the migration in parallel with operator-facing feature delivery. The forward-references in `lifecycle.md:254/374/385` were the documented warning that any addition to the enum was tactical-bridge-territory; F6b respected that by being self-aware about it.

**For the synthesis:** F6b should NOT be reverted. Slice (e) (legacy variant deletion) absorbs `AwaitingCaptainDecision` along with `Verifying/Reviewing/Shipping/Watching`. The captain-decide *concept* is re-expressed as a topology node + a `RunData` data-class + an unchanged CLI. **Net surface change: small. Net doctrine improvement: large.**

A side benefit worth flagging in synthesis: the post-#397 shape makes it possible for `agentry-bugfix-v0` (the leaner topology in `dogfood-protocol.md:156`) to **also** declare an `operator-decision` node if/when needed — today that would require adding the variant, the `agentry-bugfix-v0` topology not using it would still pay the maintenance cost, and a third topology with a different governance model would force yet another variant. Post-#397, each topology declares only the nodes it needs.

### A9 — The OSS-hygiene reader test

`feedback_internal_hygiene_equals_oss.md` (originSession `2c564da3`, 2026-05-04): no two-track thinking. Read like an OSS user, would the resulting `brief_lifecycle.md` make sense?

A new OSS reader sees:
- `Brief`: I submit work.
- `TeamTopology`: a JSON file describing roles and message-graph.
- `BriefState::Walking { node_id }`: my brief is at this node in the topology.
- The runtime is a generic DAG-walker.

That story is **comprehensible without prior agentry context**. Compare to the current spec where `BriefState` has 11 variants with names like `Verifying`, `Reviewing`, `AwaitingCaptainDecision`. A new reader has to ask: "why these specific names? what's a captain decision? do I always need a `Verifying` step?" The answer requires knowing that agentry-self-host-v0 happens to have those phases — i.e. it requires knowing v2's history. **Today's enum FAILS the OSS-hygiene test. The collapsed shape PASSES it.**

This matters specifically because the four "Pattern 3 (#397)" comments in the current spec are **publicly visible self-audit**. An OSS reader sees the spec saying "Pattern 3 will lift this... Pattern 3 collapses... Pattern 3 lifts..." — they will fairly conclude the project knows it has unfinished work and ask "is this safe to depend on?" Closing #397 closes those questions structurally rather than rhetorically.

### A10 — `feedback_no_tech_debt_for_speed` makes ban rules mandatory output

The memory (originSession `7930dabd`, 2026-04-30): every PR that fixes a debt class adds a fence against that class. #397 fixes the largest debt class agentry currently carries ("methodology in Rust as state-shape"). Fences must land in the same epic, not in a follow-up.

Three cfdb ban rules are mandatory deliverables:
1. **`arch-ban-phase-name-strings.cypher`** — no string literal in `crates/orchestrator-runtime` or `crates/orchestrator-types` matching the legacy phase names (`verifying`, `reviewing`, `shipping`, `watching`, `reworking`, `awaiting_captain_decision`) outside the topology JSON parser.
2. **`arch-ban-briefstate-variants.cypher`** — `BriefState` enum has exactly the variants `Walking`, `Shipped`, `Failed`. Any other variant fails.
3. **`arch-ban-rundata-phase-names.cypher`** — `RunData` enum variants must NOT match the phase-name list (so a future "convenience" addition like `RunData::Verifying { ... }` is structurally blocked even though it would type-check).

The fences ARE the only thing preventing the same shape from re-accreting. F6b's drift would have been blocked at PR time by rule 2 — that is exactly the value `feedback_no_tech_debt_for_speed` predicts.

---

## Doctrine debt inventory (concise)

Each item tagged with the doctrine principle it violates and the slice it gets discharged in.

| # | Debt item | Doctrine violated | Closed in |
|---|---|---|---|
| D1 | `BriefState` carries methodology-named variants (`Verifying`, `Reviewing`, `Shipping`, `Watching`, `AwaitingCaptainDecision`) | "No methodology in Rust" (PROPOSAL.md:348) | Slice d, e |
| D2 | `lifecycle_driver::build_phase_gates` is a bridge layer translating topology → phase enum | "agentry holds primitives only; topologies are data" (`feedback_agentry_is_runner_not_composer`) | Slice a (lifts policy to data); slice e (deletes the bridge) |
| D3 | `GatePolicy` hardcoded `AllMustPass` in code instead of declared per-edge in topology JSON (`lifecycle_driver.rs:428-429`) | "engine vocabulary is the product surface" (`feedback_agentry_is_runner_not_composer`) | Slice a |
| D4 | Empty-phase auto-skip ("tactical bridge", `lifecycle.md:254`) | Pattern-papering — methodology in Rust denser than methodology in data | Slice d, e (auto-skip becomes structurally impossible because phases-as-Rust no longer exist) |
| D5 | Reattach-by-state-variant (471a Authoring; 487a `AwaitingCaptainDecision`; 471b `AwaitingCaptainDecision`; #487/#493 outstanding for `Verifying`/`Reviewing`/`Shipping`/`Watching`) | Pure-projection invariant absent — role chain progression is in-process Rust state | Slice d (Walking projection makes reattach mechanical); #487/#493 closes structurally |
| D6 | Per-phase Rust types for new operator-gated states (F6b's `AwaitingCaptainDecision`) | "every divergence becomes a Rust release" (`feedback_agentry_is_runner_not_composer`) | Slice e (operator-decision becomes a topology node class) |
| D7 | Spec status "ratified" on `brief_lifecycle.md` despite four self-flagged "Pattern 3 (#397)" forward-references | OSS-hygiene reader test — spec advertises its own incompleteness | Slice f |
| D8 | `RedeployTarget::Daemon` required for any new lifecycle state | "methodology is data, not runtime" — methodology changes should not require recompilation | Captain-doctrine doc update bundled with slice e |
| D9 | `agentry-bugfix-v0` and any future leaner topology cannot omit phases without runtime hacks | Topology should be the only methodology surface | Slice d, e (no phases means nothing to omit) |
| D10 | The 396a→E/1 migration shipped without ban rules to fence the old shape from re-accreting | `feedback_no_tech_debt_for_speed` — every fix must add a fence | This council's slice (g if added) — three cfdb ban rules per A10 above |

**Of the 10 debt items, 7 close structurally (the code shape makes the violation impossible), 1 closes via documentation, 2 close via cfdb ban rules.** That ratio is doctrinally healthy — code-level fences dominate process-level ones, per `feedback_no_tech_debt_for_speed`.

---

## Proposed spec contribution

### S1 — Doctrinal anchor heading for `specs/concepts/brief_lifecycle.md`

The rewritten spec (slice f) MUST open with a section titled **"Lifecycle is topology"** stating the doctrinal invariant in one paragraph:

> A brief's lifecycle is the walk of its team's topology DAG from the entry node to the terminal node. The runtime carries no opinion about which nodes exist, what they mean, or what their fan-in policy is — those are properties of the `TeamTopology` JSON. The only lifecycle states in code are `Walking { node_id, evidence, retry, run_data }`, `Shipped`, and `Failed { reason }`. Adding a new node type, a new fan-in policy, a new operator-gated checkpoint, or a new branching shape is a JSON edit, not a Rust change. **Methodology is data. The runtime is a walker.**

The wording "only lifecycle states in code are X, Y, Z" is **the testable invariant**. graph-specs already enforces 1:1 between `##` headings and `pub` types; a `## Walking`, `## Shipped`, `## Failed` and nothing else under "States" makes the invariant graph-specs-checkable.

### S2 — Operational invariant the spec must declare

> **Methodology-is-data invariant:** No `pub` item in `crates/orchestrator-runtime` or `crates/orchestrator-types` may name a specific node-class (e.g. `Verifying`, `Reviewing`, `Shipping`). The runtime knows only `node_id` references resolved against the registered `TeamTopology`.

> **Pure-projection invariant:** A brief's progression at any moment is fully derivable from `(state, topology, trace)`. The runtime carries no per-brief in-process state required for correctness. An operator restart at any moment leaves every non-terminal brief recoverable.

Both are cfdb-encodable:
- The first as a Cypher rule against `Item.name` patterns.
- The second as a Cypher rule that flags any per-brief HashMap/Mutex/atomic in `daemon::handle_brief` whose key is `BriefId` (these are presumptively load-bearing in-process state).

### S3 — Operator-workflow note (cross-references captain-doctrine)

The spec should carry a `### Operator workflow` subsection or a clearly-marked cross-ref pointing at `docs/captain-doctrine.md` for:

> **Adding a new lifecycle stage to a team:** edit the team's `TeamTopology` JSON, run `orchestrator team register <file>`, dispatch a new brief. **No `redeploy_required` is set** — methodology changes are data changes, not binary changes.

The captain-doctrine document gets a new section "Topology-only changes (no redeploy)" landing in the same window as slice (e). This is required because without it, the operator workflow gets the doctrinal benefit of #397 only via folklore.

### S4 — Resolution of Q4 (`AwaitingCaptainDecision`) — captain-decide is BOTH a primitive AND a node

**Captain-decide as a topology node (Q4a), with a small caveat — and additionally as a runtime primitive.**

Reasoning from doctrine:

- Runner doctrine (`runner.md`): the engine executes whatever shape the Commandant authored. If captain-decide is a Rust special case (Q4c), the engine is opining ("every team's captain-decide is shaped THIS way").
- A team that never produces coder-disagreement (e.g. `agentry-bugfix-v0` for mechanical edits where coder cannot meaningfully disagree) should not need a captain-decide node. Q4a achieves this naturally: omit the node, the team has no captain-decide step.
- A team with richer governance (7-lens council fan-out → captain-decide → reroute) can declare multiple captain-decide nodes at different points. Q4b and Q4c cannot express this.

**The dual reading worth flagging in synthesis:**
- The **primitive** is `write_decision_event(brief_id, node_id, verdict)` exposed by the daemon. The CLI calls it. v3's chat surface will call it. Any future officer-council captain can call it.
- The **node** is the topology vertex declaring "wait at this point until a decision event arrives". Different teams place this vertex differently or omit it.

This dual reading is **load-bearing for v3 plug-in cleanliness**: when the chat surface arrives, it does not need to know about lifecycle phases — it just calls the primitive and the daemon handles the routing.

**The caveat:** captain-decide nodes have an unusual property — they wait *indefinitely* for an out-of-band human (or AI captain) input, not for an upstream role's event. The new spec must define this primitive cleanly:
- Topology declares the captain-decide node with `gating: "operator_input"` instead of `gating: "fan_in"`.
- The runtime's gate evaluator for that node checks "has a `captain_decision` event with matching `node_id` been written to the trace?" If no: stay parked. If yes: route per outbound edges.
- The `captain decide` CLI subcommand writes that event to the trace.

This preserves "captain decide is a primitive" AND "captain decide is a node". It is NOT a special-cased state in the FSM.

### S5 — Resolution of Q1 (typed `RunData` enum vs `serde_json::Value`)

**Lean: typed `RunData` enum (Q1a), with the hard rule that variants must be node-CLASS-typed, not node-INSTANCE-typed.**

Reasoning from doctrine:

- The "no methodology in Rust" rule says **no node-NAME enum variants**. It does not say no enum at all.
- Runtime-relevant data carried per node falls into a small fixed set of CLASSES: empty (verifier/reviewer nodes), `{ pr_number, head_sha }` (ship/watch nodes), `{ disagreements }` (operator-gate nodes), etc. These are *kinds of data carriers*, not phase names.
- A typed enum keyed by data-class is a vocabulary primitive (in the runner doctrine sense) — it is part of the engine's expressive surface, parallel to `node`, `edge`, `gate`. Every team can use any subset of these data-class variants by declaring the matching node types in its topology.

Hard rule: no `RunData` variant may be named after a methodology phase. `RunData::Empty`, `RunData::Pr { number, sha }`, `RunData::OperatorDecision { disagreements }` are OK. `RunData::Verifying`, `RunData::Shipping`, `RunData::AwaitingDecision` are NOT OK — those would re-introduce the violation. Enforced by cfdb rule per A10.

`serde_json::Value` (Q1b) is rejected because it makes Rust unable to assert anything about per-node data integrity. A wrong shape would only fail at runtime in the role that consumes it.

### S6 — Resolution of Q3 (migration strategy) — REVISED for archaeology framing

**Lean: additive coexistence with natural drain (NOT hard cutover) — follows the proven 396a→396b-3 staging pattern.**

Per A7 above. The prior migration sequence is the template:

1. **Slice a:** Promote `GatePolicy` to topology JSON (`MessageEdge::policy: Option<GatePolicy>`). `build_phase_gates` reads from there if present, falls back to current hardcoded `AllMustPass` if absent. Old topologies keep working. Daemon swap safe.
2. **Slice b:** Already shipped per #397 issue body — no work.
3. **Slice c:** Add `node_id: Option<NodeId>` to `BriefState::Verifying/Reviewing/Shipping/Watching/AwaitingCaptainDecision`. Descriptive only. Safe swap.
4. **Slice d (THE CUTOVER):** Land `BriefState::Walking` ALONGSIDE legacy variants. Daemon dispatches new briefs to Walking; in-flight briefs in legacy variants finish under legacy code. **Wait for natural drain** — inventory of legacy-variant `BriefStateRecord`s in Redis hits zero, observable via `redis-cli SCAN agentry:brief:*:state | jq` against a "is this a legacy variant" predicate.
5. **Slice e:** Delete legacy variants. Safe by precondition (no in-flight briefs in legacy variants).
6. **Slice f:** Spec rewrite. Status: draft → ratified per `architectural-control-loop.md` line 215-220.

**Why this is the right answer here despite my green-field framing leaning hard cutover:** Hard cutover is what you do when the migration was never staged. The archaeology shows it WAS staged — the prior council just didn't finish staging. Continuing the staging pattern is doctrinally consistent with what's already been done; the only new ingredient is the "wait for natural drain before deletion" gate, which is a low-cost observation at agentry's current throughput.

The dogfood paradox is satisfied because every individual brief swap is safe — no in-flight brief crosses an incompatibility boundary. **There is no operator-mediated freeze required.** This is also the answer to the operator's "self-modification graceful?" question: yes, graceful, by following the same pattern that 396a→396b-3 used.

### S7 — Resolution of Q2 (in-process state) — pure projection

The spec MUST commit to:

> **Pure-projection invariant:** A brief's progression at any moment is fully derivable from `(state, topology, trace)`. The runtime carries no per-brief in-process state required for correctness.

This is the dogfood-paradox-friendly answer. It makes #487/#493 mechanically subsumed: reattach for any state is `derive_next_actions(state, topology, trace)` → `for each spawnable role: spawn`.

(Caveat: ephemeral in-process caches for performance — a per-brief LRU of trace events, etc. — are acceptable as long as they are *caches*, recomputable from durable sources, and their absence does not change correctness. The cfdb fence should ban *load-bearing* in-process state, not all in-process state.)

### S8 — Spec-status discipline

Per `architectural-control-loop.md` line 215-220 — the rewritten `brief_lifecycle.md` should be authored with `status: draft`, `code_landing_pr: #<the slice-d PR number>`. This lets the council pre-author the spec and then have slice-by-slice PRs flip it to `status: ratified` once code matches. **Mandatory** — graph-specs would otherwise fail the spec-vs-code check during the migration window.

The fact that this discipline is *not currently in use* on agentry's existing specs (per `architectural-control-loop.md` line 238 — "✗ none of agentry's current specs use the front-matter") is a separate, smaller doctrine debt. #397 is the right time to introduce it because it's the first refactor that genuinely needs the multi-PR draft state.

---

## Non-negotiables

### N1 — No node-class names in Rust types (CONTESTED)

No `pub` item in `orchestrator-runtime` or `orchestrator-types` may carry a name that maps 1:1 to a methodology phase (`Verifying`, `Reviewing`, `Shipping`, `Watching`, `AwaitingCaptainDecision`, etc.). Names like `Walking`, `Node`, `Gate`, `Evidence`, `Retry` are vocabulary primitives and OK.

**Why CONTESTED:** I expect rust-systems lens to push back with "but `pub enum RunData { Pr { ... }, OperatorDecision { ... } }` is just renaming the same shape and we lose the discoverability of the phase-enum's exhaustive match." From doctrine, exhaustiveness over methodology phases is precisely what we MUST lose — exhaustive Rust matches over phase names mean the runtime opines on which phases exist. The doctrinal answer is "exhaustiveness lives in the topology JSON parser/validator, not in lifecycle code."

### N2 — Pure projection from `(state, topology, trace)` (CONTESTED)

No in-process state is required for correctness. Operator restart at any time leaves every non-terminal brief recoverable. Caches OK; load-bearing in-process state NOT OK.

**Why CONTESTED:** rust-systems lens may argue for performance-justified in-process state. My doctrinal answer: caches are fine *as long as the absence of the cache changes only performance, not correctness*. The cfdb fence should ban *load-bearing* in-process state, not all in-process state. The dogfood-paradox is *a precondition* — agentry MUST survive operator restarts mid-brief because every agentry change ships through agentry. Any in-process state that would be lost across a daemon swap is a dogfood liability.

### N3 — Captain-decide is a topology node + runtime primitive, not a runtime special case (CONTESTED)

The `AwaitingCaptainDecision` payload class becomes a `RunData::OperatorDecision { disagreements }` carried by a topology node with `gating: "operator_input"`. The `captain decide` CLI writes a `captain_decision` event addressed to a `node_id`. Node selection determines where in the DAG the gate sits.

**Why CONTESTED:** F6b shipped today. SOLID and ddd-specialist may push back with "you're rewriting freshly-shipped code, that's churn." My doctrinal answer per A8 above: the captain-decide *concept* is genuine and survives unchanged (DisagreementSummary, the CLI, the trace event, the operator workflow). What does NOT survive is the variant name and its place in the FSM. Better to absorb the small surface change now (fresh code, fresh tests) than to ratify a special case that future teams cannot replicate.

### N4 — Methodology changes do NOT set redeploy_required (NOT CONTESTED — I expect)

Adding/removing a topology node, changing a fan-in policy, or adding an operator-gate is JSON edit + `orchestrator team register` + new brief dispatch. None set `RedeployTarget::Daemon`. **The captain-doctrine document MUST be updated in the same PR or in an immediately-following PR that lands before slice (e) merges.**

### N5 — Additive coexistence with natural drain (REVISED non-negotiable; CONTESTED)

Migration strategy follows the 396a→396b-3 pattern: every individual slice is either purely additive or has serde-default fallback for legacy state. Slice (d) lands `Walking` alongside legacy variants. Slice (e) deletes legacy variants only after Redis SCAN confirms zero in-flight briefs in legacy state. **No operator-mediated dispatch freeze. No shadow-run dual-FSM. No per-brief opt-in.**

**Why CONTESTED:** I expect rust-systems and clean-arch to push for hard cutover under the argument "coexistence pollutes the type surface during the migration window". My doctrinal answer: that pollution is what 396a→396b-3 already accepted, and the project survived because the pollution was time-bounded. The same will apply here. Operator-mediated freeze is what you do when the migration was never staged; this one was, by the prior council's deferral.

### N6 — Cfdb ban rules ship in the same epic (NOT CONTESTED — I expect)

Per A10 above. Three rules are mandatory deliverables, NOT follow-up issues:
- `arch-ban-phase-name-strings.cypher`
- `arch-ban-briefstate-variants.cypher`
- `arch-ban-rundata-phase-names.cypher`

Per `feedback_no_tech_debt_for_speed`: the fix and the fence land together. Splitting fences into a follow-up brief would be a violation of the user's leitmotiv AND would have failed to catch F6b's drift in advance.

### N7 — `brief_lifecycle.md` rewrite is graph-specs-checkable (NOT CONTESTED — I expect)

The rewritten spec uses CamelCase `##` headings only for `pub` Rust types. Prose-style headings (e.g. `## How a brief progresses`) are forbidden — they cause graph-specs check failure (per `captain-doctrine.md` line 76-78).

### N8 — F6b's `DisagreementSummary` + captain-decide CLI survive unchanged (NOT CONTESTED — I expect)

The variant name `AwaitingCaptainDecision` does not survive. Everything else from F6b does:
- `DisagreementSummary` struct: keep.
- `BriefEvent::CoderDisagreed`: keep (it's an event, not a state).
- `captain decide accept|reject|list` CLI: keep, possibly with a new `--node-id` arg if multiple captain-decide nodes can exist in one topology.
- The dashboard surfacing of parked briefs: keep, with the badge text deriving from the node's metadata instead of hardcoding "AWAITING CAPTAIN DECISION".

### N9 — Spec-status discipline is introduced for `brief_lifecycle.md` (NOT CONTESTED — I expect)

`status: draft` + `code_landing_pr: #<slice-d PR>` per `architectural-control-loop.md` line 215-220. Mandatory for the multi-PR draft state.

---

## Bundling thesis: confirmed (with reframe)

**Original captain bundling:** #397 + #487/#493.
**Doctrinal verdict:** Confirmed and STRENGTHENED by archaeology.

#487/#493 isn't a bug — it's MORE doctrine debt of the same class. The non-Authoring reattach gap exists because the role chain (which IS the topology) is currently in-process Rust state instead of data. Finishing #397 reduces #487/#493 to **zero scope**: the topology walker is mechanically reattachable from data because `derive_next_actions(state, topology, trace)` is pure.

Bundling is doctrinally honest, not captain-bias. **Reject any sequencing that would land #487/#493 first as a "small fix"** — that fix would itself be deleted by #397 and represents the exact "two refactors of the same code path" anti-pattern target.md flags. It would also be the third or fourth state-by-state reattach extension (after 471a, 487a) — each extension is the same doctrine drift in miniature, and a structural fix is overdue.

The decomposition into vertical slices (a-f per #397) keeps brief sizing within `feedback_brief_sizing` limits — each slice is one focused refactor on one focused surface. Bundle the *thinking*; split the *execution*.

---

**One-line summary for parent agent:** Doctrinal lens confirms #397 is the documented, deferred completion of the L.1→396a→396b-3→E/1 migration the prior council started — four "Pattern 3 (#397)" forward-references in current spec/code prove it. Recommended migration shape is additive coexistence with natural drain (NOT hard cutover) following the proven 396a→396b-3 staging pattern; F6b's captain-decide is genuine doctrine drift that's forgivable AND fully survives the migration as a topology node + runtime primitive; the bundle with #487/#493 is causally honest because both are the same in-process-state doctrine debt; three cfdb ban rules + one captain-doctrine doc update + spec status:draft discipline must ship in the same epic as the fences against re-accretion.
