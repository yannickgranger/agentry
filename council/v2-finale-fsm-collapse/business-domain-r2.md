# Business-domain (agentry runtime doctrine) — round 2

**Lens:** Commandant / officer / runner protocol; v2 north star ("methodology is data, not runtime"); captain-doctrine; dogfood-paradox.
**Round:** 2 (cross-lens). Sibling R1s read: `clean-arch-r1`, `ddd-specialist-r1`, `rust-systems-r1`, `solid-architect-r1`.

---

## TL;DR for synthesis

| Item | Verdict |
|---|---|
| C1 RunData typed (5 variants, ISP accessor) | **CONFIRM** — adopt as-is |
| C2 AwaitingCaptainDecision shape | **CONFIRM dual-reading (primitive + node) as synthesis framing** |
| C3 Authoring collapse | **CONFIRM** — `agentry-bugfix-v0` test settles it |
| C4 BriefEvent → RoleDone generalization | **CONFIRM** with CoderStarted/CoderDoneNoOp/CoderDisagreed survivors |
| C5 `handle()` signature (gate + next_nodes) | **CONFIRM** — within doctrine boundary; NodeClass(String) if NodeKind enum would carry methodology words |
| C6 Outbox → trace stream by spawner | **CONFIRM** — spawner.rs:467 trace-persistence is dogfood-safe |
| Captain-doctrine update | **IN SCOPE** of slice (e), same PR as cfdb ban rules and spec rewrite |
| Migration brief staging | **Hard-cutover OR additive coexistence both survive dogfood-paradox; doctrine concedes to majority hard-cutover** |

---

## 1. C2 dual-reading — CONFIRMED, NOT REVISED

The dual reading **holds as synthesis framing**:
- **Primitive:** `daemon::write_decision_event(brief_id, node_id, verdict)` — runtime operation. CLI calls it; v3 chat surface will call it; future officer-council captains will call it.
- **Node:** topology vertex with `gating: "operator_input"` declaring "park here until a `captain_decision` event addressed to this `node_id` arrives."

Why no concession to ddd's Q4c on second thought:
- **v3 plug-in cleanliness is load-bearing.** If `BriefState::AwaitingCaptainDecision` survives, v3's chat surface must know about it as a typed Rust state to accept decisions. If captain-decide is a topology node + write-event primitive, v3 just writes a trace event and the daemon routes — **zero coupling** between v3 and lifecycle internals.
- **`agentry-bugfix-v0` test:** that team should not require the captain-decide concept. Q4a achieves this naturally (omit the node). Q4c forces every team to either include the variant or branch on its inapplicability.
- **Future governance shapes:** a 7-lens council fan-out → captain-decide → reroute is a real future shape (`feedback_agentry_is_runner_not_composer` lists "council fan-out" as vocabulary addition). Q4c can express only one captain-decide point per topology; Q4a can express N.
- **Published Language survives unchanged:** `CoderDisagreed`, `CaptainAccepted`, `CaptainRejected`, `DisagreementSummary`, the CLI subcommands, the dashboard surface — all preserved. ddd's Published Language concern is satisfied because **the operator-visible vocabulary doesn't change**; only one internal Rust variant disappears.

---

## 2. Captain-doctrine update scope — IN SCOPE, CONFIRMED

**Yes — same PR as slice (e)** (legacy variant deletion + cfdb ban rules + spec rewrite).

Rationale:
- `feedback_no_tech_debt_for_speed`: every PR that fixes a debt class adds a fence against that class. The `RedeployTarget::Daemon`-required-for-methodology-changes debt is fixed by the migration; the captain-doctrine update IS the documentation fence.
- `feedback_internal_hygiene_equals_oss`: the moment slice (e) merges, the operator workflow shifts. The doc must be correct on day-one of the new behavior, not next sprint.
- Splitting into a separate doc-fix brief leaves a window where merged code contradicts shipped doctrine. **No window is acceptable.**

Concrete addition to `captain-doctrine.md` (new section after "Redeploy protocol"):

> ### Topology-only changes (no redeploy)
>
> Pure topology JSON edits — adding/removing a node, changing fan-in policy, adding an operator-gate — do NOT require `redeploy_required`. Workflow:
> 1. Edit `seed/topologies/<team>.json`.
> 2. Validate: `orchestrator team validate <file>`.
> 3. Dispatch as a brief; verbs include UPDATE for the topology JSON.
> 4. After merge: `orchestrator seed` (NOT `captain redeploy`).
> 5. New briefs use the new topology shape.
>
> **Border case:** if the topology change requires a new `RunData` variant or `BriefEvent` variant, that IS a binary change and MUST set `redeploy_required: ["daemon"]`. The cfdb ban rule on `RunData` variant naming gates this at PR time.

---

## 3. Dogfood-paradox check on C6 (outbox → trace)

**Satisfies the dogfood-paradox invariant. One spec invariant addition required, no new code beyond what spawner.rs:467 already does.**

Walkthrough:
- Spawner already trace-persists outbox messages at spawner.rs:467 (per solid-architect's R2 finding behind their N-SOLID-6 withdrawal).
- Therefore `(state, topology, trace)` IS a complete projection — every routed message the daemon needs to reconstruct role-chain progression is on the trace.
- Reattach for any non-terminal `Walking { node_id }` brief is mechanical: read `node_id` → read trace from cursor 0 → fold trace events through `handle()` to rebuild `evidence` → consult topology to find next-ready nodes → spawn.
- Operator restart at any moment leaves every non-terminal brief recoverable. **Dogfood-paradox satisfied.**

**Spec language to add** in rewritten `brief_lifecycle.md` under "Operational invariants":

> **Pure-projection invariant.** A brief's progression at any moment is fully derivable from `(state, topology, trace)`. The runtime carries no per-brief in-process state required for correctness; in-process structures (e.g. `handle_brief`'s message accumulator) are caches over the trace stream and are regenerable from it. An operator restart at any moment leaves every non-terminal brief recoverable from Redis alone. The spawner is the single writer of routed messages onto the trace; no separate outbox Redis key exists.

cfdb fence (additional to the three already in scope): no per-brief HashMap/Mutex/atomic in `daemon::handle_brief` or descendants whose key is `BriefId` and whose value is not also written to `agentry:brief:{id}:trace` in the same code path.

---

## 4. Doctrine residuals (synthesis cites these)

Where doctrine is silent on resolved items:

- **`WalkConfig` caching strategy.** Doctrine permits `Arc<WalkConfig>` per dispatch OR process-wide LRU. **Rust-systems call.**
- **Trace replay performance ceiling.** If too slow at high entry counts, a regenerable cache is doctrinally permitted (cache, not state store). **Rust-systems call.**
- **Slice ordering** (alpha / beta-1 / beta-2 / gamma) within the epic. Doctrine has no preference as long as each individual daemon swap leaves no non-terminal brief unrecoverable. **Rust-systems + clean-arch own ordering.**
- **`NodeKind` typed enum vs `NodeClass(String)` newtype.** Doctrine requires: if it's an enum, every variant must be a runtime primitive (`FanInGate`, `OperatorGate`), NOT a methodology word (`Coder`, `Reviewer`, `AcVerifier` would be drift). **Rust-systems drafts the variant set; doctrine vets.**
- **`BriefEvent::RoleDone` legacy serde-bridge.** Doctrine permits both "in-scope of #397 epic" and "follow-up brief with doctrinal justification recorded." **Rust-systems + ddd jointly own sequencing.**

---

## 5. Migration brief staging — dogfood-paradox constraints

**One rule, expressed two ways:**

> **No daemon swap may leave any non-terminal brief unrecoverable.**

Equivalently: at every PR boundary in the epic, the post-PR daemon must successfully reattach every brief the pre-PR daemon left in Redis. This is the dogfood-paradox in operational form.

**Doctrinal boundaries:**
- **Hard cutover (drain in-flight, then swap)** — satisfies trivially. No in-flight briefs at swap time. Operator-mediated freeze ~30 min at current throughput. **Acceptable. Doctrine concedes to majority on this.**
- **Additive coexistence with natural drain** (my R1 lean) — satisfies via serde-default fallback. More code, no operator freeze. Also acceptable. Not the majority pick.
- **Per-brief opt-in / dispatch-time switch** — does NOT satisfy doctrine; makes dispatch path methodology-aware. **REJECT.**
- **Shadow-run dual-FSM** — does NOT satisfy doctrine; doubles FSM type surface. **REJECT.**

**Critical dogfood-paradox check on the slice (e) brief itself:**

The PR that lands slice (e) is dispatched as a brief into agentry-self-host-v0, executed by the OLD daemon (still on the phase enum). Constraint: the OLD daemon must execute the brief that DELETES the phase enum it depends on. Satisfied because:
- The OLD daemon executes the brief by spawning roles per the topology, routing messages, polling for outcomes — it never introspects its OWN type definitions during brief execution.
- The brief's verbs are CREATE/UPDATE/DELETE/MOVE on source files. The OLD daemon doesn't care what the source files describe; it cares the coder produces a diff, reviewers approve, shipper merges.
- The cutover happens AFTER the merge, when the operator runs `captain redeploy --target daemon` + the swap protocol from `captain-doctrine.md`.

**Therefore:** the dogfood-paradox is satisfied by the existing `captain redeploy` + swap protocol. No additional staging machinery needed; `redeploy_required: ["daemon"]` on the slice (e) brief is the standard operator handoff.

**One specific brief-authoring rule for the slice (e) brief:** it must include the captain-doctrine.md update as a verb, the three cfdb ban rules as verbs, AND the `brief_lifecycle.md` rewrite as a verb (if not already shipped via slice f). **All three fences land with the deletion** — doctrine's hard line on `feedback_no_tech_debt_for_speed`.

---

## Where I hold firm (no concession)

- C2 dual-reading (primitive + node), reject Q4c.
- Captain-doctrine update IN scope of slice (e) — same PR.
- Three cfdb ban rules ship in this epic, not as follow-up.
- No new Redis key for outbox (trace IS the source).
- `brief_lifecycle.md` rewrite uses `status: draft` discipline.
- `NodeClass(String)` if any `NodeKind` enum variant would be a methodology word.

## Where I concede (with doctrine principle)

- **Hard cutover** over additive-coexistence — `feedback_brief_sizing` (less coexistence code), majority + L.4 precedent.
- **Pre-built `WalkConfig`** over `&TeamTopology` direct — `runner.md` ("vocabulary engine-defined, evolves additively") permits engine-internal projections that re-index without adding methodology.
- **`BriefEvent::RoleDone` sequencing** (in-scope vs follow-up) — `feedback_brief_sizing`, doctrine permits both.
- **`RunData::Coder { agent_id }`** variant name — borderline; defensible under runner-doctrine reading (roles are catalog primitives), accept rust-systems naming.

---

## Convergence map (final)

| Item | Convergence |
|---|---|
| Bundle thesis | **GREEN — unanimous** |
| `BriefState` 4-variant collapse | **GREEN — unanimous after rust-systems R2 concession** |
| `Walking { node_id, evidence, run_data, retry }` shape | **GREEN — unanimous** |
| `RunData` typed enum + ISP accessor | **GREEN — 4 lenses + doctrine** |
| Q4 captain-decide as topology node + primitive (dual reading) | **GREEN — 4 lenses; ddd Q4c dissent, doctrine breaks tie** |
| `BriefEvent` generalization to `RoleDone` | **GREEN — survivors: CoderStarted, CoderDoneNoOp, CoderDisagreed** |
| `handle()` signature (gate + next_nodes) | **GREEN — within doctrine boundary** |
| Outbox → trace by spawner (no new Redis key) | **GREEN — solid withdrew N-SOLID-6** |
| Hard cutover migration | **GREEN — doctrine concedes** |
| 3 cfdb ban rules + captain-doctrine update + spec rewrite ALL ship in slice (e) PR | **GREEN — doctrine asserts; no lens contradicts** |
| Dogfood-paradox satisfied by existing redeploy+swap protocol | **GREEN — doctrine asserts** |

---

**One-line summary for parent agent:** R2 confirms convergence on all 6 contested items. Doctrine's three asserted-and-uncontested calls: (a) captain-doctrine.md update is IN SCOPE of slice (e) PR, bundled with cfdb ban rules and spec rewrite per `feedback_no_tech_debt_for_speed`; (b) dogfood-paradox is satisfied by existing spawner-emits-outbox-to-trace + `captain redeploy` + swap protocol — no new staging machinery needed; (c) Q4 dual-reading (primitive `write_decision_event` + topology node) is the synthesis framing for v3 plug-in cleanliness. Doctrine concedes to majority on hard-cutover, pre-built `WalkConfig` (with `NodeClass(String)` constraint if `NodeKind` enum variants would be methodology words), and `BriefEvent` sequencing.
