# Rust-systems — round 2

Council: `v2-finale-fsm-collapse`
Lens: rust-systems
Date: 2026-05-10

---

## Updated positions on contested items

### C1 — `RunData` shape: typed enum + solid's ISP guard + business-domain's naming constraint

**Held, with both additions accepted.**

The typed enum survives because `serde_json::Value` introduces deserialization error paths inside `handle()`, violating the pure-function invariant (clean-arch N1, confirmed by clean-arch R1's Q1 analysis). That reasoning is unchanged and cross-lens-confirmed.

**Solid's ISP guard (N-SOLID-4) accepted.** Callers access `run_data` fields through method accessors (`run_data.pr_number() -> Option<u32>`, `run_data.agent_id() -> Option<&str>`), not through exhaustive match outside `RunData`'s own implementation. The variant set is an internal detail; the method surface is the ISP boundary. This is a strict improvement — it means the variant set can grow (the `Extension` escape hatch) without breaking callers. I adopt this guard.

**Business-domain's naming constraint (N1) accepted.** No `RunData` variant name may map to a methodology phase. The constraint is:

Accepted names: `RunData::None`, `RunData::Coder { agent_id }`, `RunData::PrTracking { pr_number, head_sha }`, `RunData::OperatorDecision { disagreements }`, `RunData::Extension { data: serde_json::Value }`.

Rejected names: `RunData::Verifying`, `RunData::Shipping`, `RunData::AwaitingDecision`. These would re-introduce methodology in Rust at one level of indirection.

**Updated `RunData` definition:**

```rust
pub enum RunData {
    None,
    Coder { agent_id: String },
    PrTracking { pr_number: u32, head_sha: String },
    OperatorDecision { disagreements: Vec<DisagreementSummary> },
    Extension { data: serde_json::Value },
}

impl RunData {
    pub fn agent_id(&self) -> Option<&str> { ... }
    pub fn pr_number(&self) -> Option<u32> { ... }
    pub fn head_sha(&self) -> Option<&str> { ... }
    pub fn disagreements(&self) -> Option<&[DisagreementSummary]> { ... }
}
```

Callers in `daemon_resume.rs` and `lifecycle_driver.rs` use the accessor methods. No exhaustive match on `RunData` outside `lifecycle.rs`. The cfdb ban rule (business-domain N6): `RunData` variants must not appear on the phase-name deny-list.

### C3 — `Authoring` variant survival: concede to full collapse

**Concede. Full collapse to {Submitted, Walking, Shipped, Failed}.**

DDD's N3 and solid's B-9 / N-SOLID-7 make the decisive case: there is no principled reason `Authoring` is a special-cased state rather than `Walking { node_id: NodeId("coder-claude-agentry"), run_data: RunData::Coder { agent_id }, ... }`.

The concrete counter to my N3 ("agent_id needed for container-alive check at reattach") is resolved by `RunData::Coder { agent_id }` accessed via `run_data.agent_id()` in `daemon_resume.rs`. The reattach logic becomes:

```rust
let agent_id = record.state.run_data().and_then(|r| r.agent_id());
let should_reattach = match (agent_id, node_class) {
    (Some(id), NodeClass::ContainerBound) => container_alive(id).await,
    (None, NodeClass::OperatorGated) => true,
    _ => false,
};
```

This is cleaner than a named `Authoring` variant because it works for any `ContainerBound` node (future teams may have non-coder agent-bound nodes). The named `Authoring` variant was only doing two things: (a) pinning `agent_id` for reattach and (b) signaling "coder phase." Both are now expressed via `RunData::Coder` + `node_class: NodeClass::ContainerBound` in the `WalkConfig`.

**Updated `BriefState` — 4 variants (down from 11, down from my R1's 5):**

```rust
pub enum BriefState {
    Submitted,
    Walking {
        node_id: NodeId,
        evidence: BTreeMap<NodeId, EventVerdict>,
        run_data: RunData,
        retry: RetryBudget,
    },
    Shipped,
    Failed { reason: Reason },
}
```

`Submitted` survives: it is the entry state before the first role fires. There is no `node_id` yet to put in `Walking`. This is the only pre-Walking state required.

**LOC delta from conceding C3:** The `Authoring` match arm deletions in `cli_abort.rs:162`, `cli_decide.rs:173`, `daemon_resume.rs:126`, `reaper_ports.rs` remove ~10 lines of pattern-match branches. The reattach logic in `daemon_resume.rs:125-129` simplifies from a named-variant dispatch to a `node_class` lookup. Net: −15 LOC across 4 files.

### C4 — `BriefEvent` generalization: hold `RoleDone` but concede to DDD's Published Language concern on trace-stream stability

**Partial hold, partial concede.**

DDD's N6 (Published Language stability) raises a real concern: the trace stream `agentry:brief:{id}:trace` is consumed by the dashboard and operator tooling. The current `AcVerifierDone`, `ReviewerDone` event kind tags appear in the stored trace entries. Renaming them to `RoleDone` would break consumers that read the trace directly (e.g. the dashboard's `RedisEventSource` + `translate_trace_entry` pipeline, any external tool that tails the trace stream).

**The resolution distinguishes two layers:**

1. **The wire format on the trace stream (`EventKind` layer)** — this is the Published Language. `EventKind::Done { verdict, reason }` with `agent_id` is unchanged. The translator at `lifecycle_ports.rs:127-193` is the boundary. Nothing on the trace stream changes — no Published Language break.

2. **The FSM input type (`BriefEvent` layer)** — this is internal to the FSM. The translator constructs `BriefEvent` variants from trace stream entries. This is the layer where I proposed `RoleDone`. DDD's objection applies to the wire format, not to the internal FSM type.

**Conclusion:** `RoleDone { node_id, verdict, findings, run_data }` in `BriefEvent` is safe. The trace stream never carries `RoleDone` — it carries `EventKind::Done`. The translator maps `EventKind::Done + role_by_agent[agent_id]` to `BriefEvent::RoleDone`. No Published Language break.

DDD's concern is valid as a warning about trace-stream stability but does not block the `BriefEvent` generalization. The fence is: the `EventSource` port and the translator are the only sites that construct `BriefEvent` variants from raw events; they are the Published Language boundary, not `BriefEvent` itself.

**Keep: `CoderStarted`** (triggers `Submitted → Walking`, pins `agent_id` in `run_data`). **Keep: `CoderDoneNoOp`** (behavioral discriminant — triggers `Walking → Shipped` short-circuit). **Keep: `CoderDisagreed`** (behavioral discriminant — triggers `Walking → Walking { node_id: operator-decision-node }`). These cannot be generalized into `RoleDone` without adding logic inside `RoleDone`'s match arm that re-examines `node_kind` to detect special cases — worse than named events.

**Net `BriefEvent` delta:** Delete `CoderDone`, `AcVerifierDone`, `ReviewerDone`, `ShipperDone` (−4 variants). Add `RoleDone` (+1 variant). Translator at `lifecycle_ports.rs` is updated to emit `RoleDone` where it currently emits the four deleted variants. The trace stream is unaffected.

### C5 — `handle()` signature: accept solid's tighter GateConfig-only form with one condition

**Accept solid's form with a modification.**

Solid's N-SOLID-4 proposes passing only the current node's `GateConfig` into `handle()`. My R1 proposed `&WalkConfig` (full adjacency + per-node configs). DDD proposed `&TeamTopology` direct.

Solid's tighter form is the most ISP-correct: `handle()` only needs the current node's gate policy and expected inbound set to compute the transition. It does not need adjacency (what nodes come next) because that lookup happens in the *orchestrator* task (which spawns roles), not in the FSM transition function.

The condition: `handle()` produces a new `BriefState::Walking { node_id: ??? }`. In the `Walking` variant, what is `node_id` after a gate `Pass`? It must be the NEXT node in the topology. If `handle()` receives only the current node's `GateConfig` and not the adjacency map, it cannot compute `node_id` for the next state.

**Resolution:** `handle()` receives the current node's `GateConfig` (for fan-in evaluation) AND the list of next-node candidates (the outgoing edges from the current node). Both are pre-computed slices of `WalkConfig` at the call site. The signature:

```rust
pub fn handle(
    state: &BriefState,
    event: &BriefEvent,
    gate: &GateConfig,            // current node's fan-in config
    next_nodes: &[NodeId],        // outgoing edges from current node
) -> Result<BriefState, Box<InvalidTransition>>
```

This is ISP-tighter than passing the full `WalkConfig` and still allows `handle()` to build the correct next `Walking { node_id }` state. The `lifecycle_driver` pre-computes `next_nodes` from `walk_config.adjacency[current_node_id]` before calling `handle()`.

This also accepts solid's implicit argument about test legibility: test cases pass a narrow `(&GateConfig, &[NodeId])` instead of a full `WalkConfig`, making the test data transparent.

**LOC delta from accepting:** `handle()`'s signature changes from `(state, event, &PhaseGates)` to `(state, event, &GateConfig, &[NodeId])`. All call sites in `lifecycle_driver.rs:77` and the test helpers update — approximately 30 lines of call-site changes.

### C6 — Outbox persistence in #397 scope: solid is partially right

**Concede the diagnostic; narrow the scope.**

Solid's N-SOLID-6 raises the right question but draws the wrong boundary for `#397` scope. Let me trace `all_messages` concretely.

`all_messages: Vec<RoutedMessage>` at `daemon.rs:556` accumulates the outbox of all roles that have shipped. It is used for two purposes:

1. **Permit overrides** (`daemon.rs:682-707`): when an upstream role emits a message with a `permit_overrides_from` key, the overrides are extracted and applied to downstream roles at spawn time (`overrides_for: HashMap<String, PermitOverrides>` at `daemon.rs:558`, applied at `daemon.rs:612`).

2. **DOL composition paths** (`daemon.rs:830, 846`): `finalize_shipped_team` and `collect_chain_paths` read `all_messages` to propagate the brief's work downstream in multi-brief compositions.

Under the topology-driven model, `all_messages` is derivable IF the trace stream carries each role's outbox messages. Looking at `daemon.rs:682-709`: the messages come from `outcome.outbox` which is the role's response payload. The question is: **are those outbox messages emitted to the trace stream?**

Answer from `spawner.rs`: role outcomes are returned from `spawner::run_agent()` as `RoleOutcome { verdict, outbox: Vec<RoutedMessage> }`. The outbox is NOT currently appended to the trace stream — it is kept in-process only. This is the gap solid identified: the outbox is the one piece of role-chain state not in Redis.

**But the scope question for #397 is:** does the full outbox need to be persisted, or just the parts needed for topology-driven DAG walking?

For the DAG walker, the only question is "which upstream roles have shipped?" That is answered by `Walking.evidence` (the fan-in accumulator). The DAG walker does not need the *content* of upstream messages to decide which downstream roles to spawn — it only needs the *verdict* (shipped/failed). The content of upstream messages (findings, permit overrides) is needed when SPAWNING the downstream role (to apply permit overrides and pass findings as inbox).

**The split:**
- `Walking.evidence` (already in #397 scope) covers "which roles shipped" → sufficient for DAG walk routing.
- Permit overrides (`overrides_for`) and findings (rework `RoutedMessage`) are needed at spawn time for downstream roles. These are not derivable from `Walking.evidence` alone.

**Solid's N-SOLID-6 is correct that `all_messages` is not pure-projection-derivable from `evidence` + topology.** However, the mechanism is NOT a separate `agentry:brief:{id}:outbox` Redis key. The correct fix is: **append each role's outbox messages to the brief's trace stream when the role ships.** They then become part of the authoritative event log (trace stream), and replay reconstructs them. The projector translator already handles arbitrary `EventKind::Event` payloads — a new `EventKind::Message { from, to, payload }` entry type (or equivalently, the existing outbox-routing `EventKind::Event { payload }` that the daemon already appends for orchestration events) covers it.

**Scope conclusion:** the `all_messages` persistence is NOT new scope for #397's type-shape work — it is a consequence that the orchestrator-task refactor (part of the walker implementation) must handle. The type-shape deliverable is unaffected. But solid's finding IS load-bearing: the synthesis must note that "pure projection" requires the orchestrator task to emit each role's outbox messages to the trace stream, not just the terminal `Done` verdict. This is a 20-30 LOC addition to the spawner/orchestrator task, not a separate Redis key or new spec section.

**Updated position:** solid is right that pure projection requires outbox persistence; wrong that this needs a separate Redis key. The trace stream is the correct home. Scope: inside #397's orchestrator-task refactor, not a new issue.

---

## New concrete impact deltas from cross-lens reading

### From conceding C3 (`Authoring` collapse)

- Remove `Authoring` variant: `lifecycle.rs` loses ~15 lines (variant declaration + 3 match arms in `handle()`).
- `daemon_resume.rs:125-129` reattach match collapses to node-class lookup: −10 lines, +5 lines (accessor-based lookup). Net: −5.
- `cli_abort.rs:162`, `cli_decide.rs:173`: remove `Authoring` arms, replace with `Submitted` arm: −4 lines net.
- Total from C3 concession: ~−20 LOC net.

### From accepting C5 (ISP-tighter `handle()` signature)

- `handle()` signature: +1 parameter (`next_nodes: &[NodeId]`), remove `PhaseGates` parameter: neutral on type count.
- Test helpers: ~30 call sites in `orchestrator-types/tests/lifecycle.rs` add `&[NodeId]` argument: +30 lines of test churn (mechanical rewrites).
- `lifecycle_driver.rs:77`: pre-compute `next_nodes` before calling `handle()`: +5 lines.
- Total from C5: ~+35 LOC in tests (mechanical), net neutral on production.

### From solid's outbox-to-trace clarification (C6)

- Orchestrator task: emit `EventKind::Event { payload: outbox_message_json }` for each role outbox message: +20-30 LOC in daemon.rs spawner path.
- No new Redis key, no new spec section. Net: +25 LOC in `daemon.rs`.

### Full LOC delta estimate (R2-revised)

| Component | R1 estimate | R2 delta | R2 total |
|---|---|---|---|
| `lifecycle.rs` (types + handle) | −224 | −20 (C3 concession) | −244 |
| `lifecycle_driver.rs` | −50 | +5 (C5 next_nodes pre-compute) | −45 |
| `daemon.rs` | −80 (remove shipped_roles/reworks_used) | +25 (outbox trace emit) | −55 |
| `daemon_resume.rs` | −30 (reattach collapse) | −5 (C3) | −35 |
| `cli_abort.rs` + `cli_decide.rs` | −20 | −4 (C3) | −24 |
| Tests (`lifecycle.rs`) | +100 (new Walking arms) | +30 (C5 call-site churn) | +130 |
| Net | **−304** | **+31** | **−273** |

Net production code delta remains approximately −250 LOC. Test delta is +130 LOC (new Walking-aware test coverage replacing old phase-variant tests).

---

## Convergence map

**C2 (AwaitingCaptainDecision as topology node):** All lenses except DDD converge on Q4a. DDD holds Q4c (special-cased state with `node_id` field). DDD's position is architecturally honest — captain-decide is an operator-override pause, not a methodology step — but business-domain and solid correctly argue that modeling it as a topology node keeps the engine opinion-free. The synthesis must resolve this 4-vs-1 contest. My position: **Q4a** with business-domain's dual-layer reading (the node is topology; the primitive `write_decision_event` is the engine operation). DDD's `node_id` field requirement is absorbed by the topology node's own identity.

**`NodeId` as string newtype:** All lenses agree. `NodeId(String)`, never an enum. Solid's N-SOLID-2 is the exact argument I made in R1. Cross-lens unanimous.

**`PhaseGates` deletion in same PR as `Walking` introduction:** All lenses agree. No parallel coexistence. Hard cutover at type level.

**`build_phase_gates` deletion:** All lenses agree. It is the bridge's construction site; it must die with the bridge.

**Q3 (hard cutover):** All lenses agree on Q3a. Business-domain's drain-window reasoning is compelling and practically grounded (single-digit brief/day throughput, <30 minute brief duration).

**`decide()` pure function survives:** All lenses agree. It is a correct permanent design. It generalizes from two-phase fan-in to any-node fan-in with no signature change.

**`RetryBudget`, `Reason`, `CiState` survive unchanged:** All lenses agree. These are topology-agnostic primitives.

**Trace stream as authoritative event log:** All lenses agree. The Lua atomic write, crash-recovery from trace replay — all survive.

**`BriefEvent` separation from `EventKind` (trace wire format):** All lenses agree. The translator at `lifecycle_ports.rs` is the Published Language boundary. DDD's N6 concern is correctly scoped to the wire format, not the internal FSM type.

**`role_kind()` partial deletion:** All lenses agree. The phase-assignment use in `build_phase_gates` dies; the event-translation use in `lifecycle_ports.rs` is assessed by solid as permanent and correct. I accept solid's B-4 analysis on this distinction.

**cfdb ban rules mandatory in same epic:** All lenses agree (rust-systems, business-domain N6, solid N-SOLID-3 test). The synthesis must commit these as deliverables:
1. No `BriefState` variants outside `{Submitted, Walking, Shipped, Failed}`
2. No phase-name string literals outside the topology JSON parser
3. No `RunData` variant names matching the phase-name deny-list

**C6 scope clarification:** Solid and clean-arch disagree on mechanism (solid: separate Redis key; clean-arch N5: derive from trace; this lens: emit outbox to trace stream). The synthesis must adjudicate. My position is cleaner than either: the trace stream is already the authoritative log, and appending outbox messages to it makes them replayable without a new Redis key or a new spec section.

---

*Summary: typed `RunData` with ISP guard + naming constraint accepted from solid/business-domain; `Authoring` variant conceded (collapse to `Walking { node_id: coder-node, run_data: Coder { agent_id } }`); `RoleDone` generalization held with DDD's Published Language concern correctly scoped to wire format not FSM type; `handle()` ISP-tightened to `(state, event, gate, next_nodes)` accepting solid's narrower form; outbox-to-trace-stream is the resolution of solid's persistence concern that avoids a new Redis key. Net LOC delta: −273 production, +130 tests.*
