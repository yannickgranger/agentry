# DDD-specialist — round 1 (archaeology-first, post-reframe)

**Reframe acknowledged.** This council is not deciding whether to collapse the phase enum — the destination is already documented in three places in the spec and one doc comment. The job is to inventory what "phase" still infects and prescribe the migration verb sequence from a bounded-context / ubiquitous-language lens.

---

## Archaeology

### Migration history and current position

The in-flight migration documented in `specs/concepts/brief_lifecycle.md`:

| Slice | What it did | Status |
|---|---|---|
| L.1 (#246) | Introduced `BriefState` enum with phase variants | Shipped |
| 396a | Added `GatePolicy`, `GateConfig`, `PhaseGates`, `decide()` as types | Shipped |
| 396b-1 | Added `role_name` field to `AcVerifierDone`/`ReviewerDone` | Shipped |
| 396b-2 | Added `received`/`expected`/`policy` to `Verifying`/`Reviewing`; `build_phase_gates`; 3-arg `handle()` | Shipped |
| 396b-3 | Swapped serial-first-event arms for evidence-based `decide()` | Shipped (closes #396) |
| E/1 | Auto-skip for empty phases (tactical bridge for #397) | Shipped |
| **#397** | Collapse phase enum into topology-driven `Walking { node_id }` | **NEVER STARTED** |

The spec itself marks the gap at three sites:
- `brief_lifecycle.md:254`: "Pattern 3 (#397) collapses the phase enum entirely; this auto-skip is the tactical bridge."
- `brief_lifecycle.md:374`: "Pattern 3 (#397) will lift this to per-edge config in topology JSON."
- `lifecycle_driver.rs:428–429` (doc comment): "Policy is hardcoded — Pattern 3 (#397) lifts policy to per-edge config in topology JSON."

The migration stopped at 396b-3. Every line of code and spec text added since (F6b/`AwaitingCaptainDecision`, 471a/471b reattach, 487a) is accruing inside the phase-enum model that #397 was supposed to delete.

---

### Vocabulary inventory: every occurrence of "phase" that must die

#### In production Rust code (non-test)

| File | Line(s) | Form | Migration verb |
|---|---|---|---|
| `crates/orchestrator-types/src/lifecycle.rs` | 720–723 | `pub struct PhaseGates { verifying: GateConfig, reviewing: GateConfig }` | DELETE — replace with per-node gate config in `TeamTopology` |
| `crates/orchestrator-types/src/lifecycle.rs` | 319 | `handle(state, event, gates: &PhaseGates)` — 3rd parameter | REPLACE with `topology: &TeamTopology` or per-node gate lookup |
| `crates/orchestrator-types/src/lifecycle.rs` | 645 | `fn post_coder_shipped(retry, gates: &PhaseGates)` | REPLACE — helper consults topology for fan-in gates at the post-coder node |
| `crates/orchestrator-runtime/src/lifecycle_driver.rs` | 431–455 | `pub fn build_phase_gates(team: &TeamTopology) -> PhaseGates` | DELETE — the bridge function itself is the split-brain |
| `crates/orchestrator-runtime/src/lifecycle_driver.rs` | 55 | `phase_gates: Arc<PhaseGates>` field in `projector_task` signature | REPLACE — pass topology reference or pre-built node→GateConfig map |
| `crates/orchestrator-runtime/src/lifecycle_driver.rs` | 77 | `handle(&state, &event, &phase_gates)` call site | UPDATE — new signature |
| `crates/orchestrator-runtime/src/daemon.rs` | 388–394 | `build_phase_gates(&team)` call at brief dispatch | DELETE call; pass topology to projector_task instead |
| `crates/orchestrator-runtime/src/daemon_resume.rs` | 233 | `build_phase_gates(&team)` call at reattach | DELETE call; same topology threading |

#### Phase-name string literals in display code (dashboard, CLI)

These produce the operator-visible badge strings. After #397 they become dead code because the `Verifying`/`Reviewing`/`Shipping`/`Watching` variants are deleted:

| File | Lines | Content |
|---|---|---|
| `crates/orchestrator-dashboard/src/routes/views.rs` | 162–166 | `"verifying"`, `"reviewing"`, `"shipping"`, `"watching"` arms of a `match` on `BriefState` |
| `crates/orchestrator-runtime/src/cli_abort.rs` | 163–167 | Same four string literals in a `brief_state_label` function |
| `crates/orchestrator-runtime/src/cli_decide.rs` | 174–178 | Same four string literals |

Migration verb for all three: DELETE the phase-name arms; ADD a `BriefState::Walking { node_id, .. } => node_id.0.as_str()` arm that derives the display string from the topology node name. The operator then sees the topology's own role name (`"coder-claude-agentry"`, `"ac-verifier-claude-agentry"`, etc.) as the position label — which is the topology's ubiquitous language, not a hardcoded phase label.

#### In the daemon_resume non-Authoring fallback

`daemon_resume.rs:120–121` comments list: "All other non-terminal states (Verifying, Reviewing, Reworking, Shipping, Watching, Extension) currently fall through to `Failed{DaemonRestartedDuringExecution}`." This is the concrete manifestation of #487/#493. After #397, the fallback becomes: "read `node_id` from `Walking` state, read topology, re-spawn DAG walker from that node." The comment itself is the migration target.

#### In specs (to be rewritten by #397 slice f)

`specs/concepts/brief_lifecycle.md` is the primary target of slice f. Phase-infected headings that become dead spec nodes after migration:

| Heading | Line | Migration verb |
|---|---|---|
| `## BriefState` prose: "seven non-terminal working states (`Authoring`, `Verifying`, `Reviewing`, `Reworking`, `Shipping`, `Watching`, `Extension`)" | ~40 | REWRITE — "two non-terminal working states: `Walking` and `Reworking` (or collapse Reworking into Walking)" |
| `## PhaseGates` | 151 | DELETE heading + body — type is gone |
| `## GateConfig` / `## GatePolicy` | present | MOVE/KEEP but reframe as per-node topology config, not per-phase FSM config |
| All prose references to "phase entry", "phase fan-in", "phase's expected_roles" | scattered | REPLACE with "node fan-in", "node's gate config" |
| Auto-skip operational invariant | 244–255 | DELETE — auto-skip exists only because phases can have no roles; topology-driven model has no empty phases (a node with no inbound roles is simply never waited on) |

Other specs with "phase" as incidental prose (NOT migration targets — these use "phase" colloquially, not as a type-system reference):

- `specs/concepts/agent_contract.md:129,181` — "exitpoint-phase steps" refers to a different domain (tool assembly phases, not brief lifecycle phases). Leave untouched.
- `specs/concepts/briefing.md:58` — "phase X" is an operator's cohort label name, not a type. Leave untouched.
- `specs/concepts/precommit_callers_gate.md:12,49` — tool-pipeline phases, different domain. Leave untouched.

---

### Context map: what boundary moves

**Today (bridge/ACL pattern):**

```
BC-1 Briefing & Registry                BC-2 Lifecycle & Capability
┌────────────────────┐                  ┌───────────────────────────┐
│ TeamTopology       │──build_phase_gates│ PhaseGates                │
│   roles[]          │  (ACL translator) │ BriefState::Verifying     │
│   message_graph[]  │   lifecycle_driver│ BriefState::Reviewing     │
└────────────────────┘                  │ BriefState::Shipping       │
                                        │ BriefState::Watching       │
                                        └───────────────────────────┘
```

`build_phase_gates` at `lifecycle_driver.rs:431` is the ACL translator: it reads BC-1 types and produces BC-2 types. Its existence proves the two contexts are misaligned — BC-2 cannot consume BC-1 directly.

**After #397 (Conformist pattern — BC-2 adopts BC-1 types directly):**

```
BC-1 Briefing & Registry                BC-2 Lifecycle & Capability
┌────────────────────────────┐          ┌──────────────────────────────┐
│ TeamTopology               │          │ BriefState::Walking { node_id}│
│   roles[]                  │◄─────────│ handle(state, event, topology)│
│   message_graph[]          │  Published│ DAG walker: outgoing(node_id)│
│   gate_config per node (NEW)│  Language│ → check fan-in → spawn next  │
└────────────────────────────┘          └──────────────────────────────┘
```

BC-2 (Lifecycle) becomes Conformist on BC-1 (Briefing & Registry). The `handle()` function takes `&TeamTopology` directly (or a node→GateConfig lookup derived from it at dispatch time). The topology is the Published Language; BC-2 consumes it without translation.

**What this means for `TeamTopology` (`crates/orchestrator-types/src/team.rs`):**

`TeamTopology` gains per-node gate configuration. Two design options (DDD is neutral between them, but they have different boundary implications):

- Option A: gate config as a field on `MessageEdge.to` (`edge.gate_policy: Option<GatePolicy>`). Topology JSON declares the gate policy on each inbound edge. The daemon collects all edges into a given node and derives the gate config at runtime. This is closest to the topology-as-methodology vision.
- Option B: separate `gate_configs: HashMap<NodeId, GateConfig>` on `TeamTopology`. Explicit per-node policy, simpler to index. Closer to what `PhaseGates` was.

DDD position: Option A aligns better with the ubiquitous language ("this edge requires all predecessors to pass before I spawn"). Option B is a pragmatic approximation. Both are valid in the Conformist relationship.

---

### Aggregate boundary: `BriefStateRecord` + topology version pinning

After #397, `BriefState::Walking { node_id, ... }` carries a `node_id` that is a foreign reference into `TeamTopology`. The integrity rule:

**The brief's topology version is pinned at dispatch time and never changes.**

Evidence: `Brief.topology` names `(team_name, version)`. `Brief` is immutable (`briefing.md:67`: "Briefs never mutate"). The daemon fetches `agentry:team:{name}:v{version}` using the brief's pinned version (confirmed in `daemon.rs:388` where `fetch_team` is called with the brief's topology reference). Therefore `node_id` always resolves against the dispatch-time topology; no orphaned reference can arise from topology evolution.

The integrity rule to add to the rewritten spec: "A `Walking` brief's `node_id` resolves exclusively against the `(team_name, version)` named in the original `Brief` record. The daemon MUST read `agentry:team:{name}:v{version}` with the pinned version when evaluating fan-in at any event. Topology upgrades do not affect in-flight briefs."

This is expressible as a cfdb ban rule: no call to `fetch_team` with a non-brief-pinned version string in the per-brief execution paths.

---

### Q4: `AwaitingCaptainDecision` — where does it go?

**The archaeology first:** `AwaitingCaptainDecision` was added as a `BriefState` variant in 449a, after the in-flight migration was at E/1 (post-396b-3, pre-#397). It was added *into the enum that #397 is supposed to delete*. That is the context for the Q4 design question.

**DDD analysis of the three options (Q4a/Q4b/Q4c):**

The linguistic question: "What is waiting?" The brief aggregate is waiting for an operator decision. The captain's decision is not a methodology step — it is an operator-mediated escape hatch triggered by a coder disagreement signal.

**Q4a (topology node):** Would require every topology that can produce a `CoderDisagreed` event to declare an explicit `awaiting-captain-decision` node with outbound edges to the post-coder chain (on accept) and to terminal (on reject). Problems:
- Every topology bears the overhead of a node that is rarely reached.
- It conflates methodology with escape-hatch. The topology's job is to describe *normal* execution flow; captain-decision is abnormal (triggered by coder override behavior, not by methodology design).
- The topology's `message_graph` edges are typed by role. A `captain-decision` node has no role — its "agent" is the human operator. This breaks the `AgentRole` abstraction.

**Q4b (edge metadata — "this edge requires a captain-decide event"):** Closer, but still conflates methodology with escape-hatch. The coder→verifier edge exists regardless of whether the coder ever disagrees. Adding captain-decide metadata to that edge would mean "every brief that passes through this edge might require a captain decision" — which is not what the data models. The disagreement is conditional.

**Q4c (`BriefState` special-cased):** The only option that correctly models the semantics. The brief aggregate pauses AT its current topology node, holding the disagreement payload, until an external signal (CaptainAccepted/CaptainRejected) arrives. The DDD pattern is "process wait state" — a state the aggregate enters while waiting for an external domain event, not a state described by the topology.

**DDD verdict on Q4:** Q4c, with one addition. The `AwaitingCaptainDecision` variant must carry `node_id` to record *at which topology node the brief was paused*. On `CaptainAccepted`, the DAG walker resumes from that `node_id` treating the captain's acceptance as equivalent to the coder's normal completion signal from that node. Without the `node_id`, the resume path cannot determine where to continue.

This maps cleanly onto the topology-driven model: `AwaitingCaptainDecision { node_id, disagreements, retry }` becomes the one exception to "all non-terminal working states are `Walking`." It is the operator-override pause state, not a topology step.

**Published Language impact:** `CaptainAccepted` and `CaptainRejected` `BriefEvent` variants survive unchanged. The FSM reads `node_id` from the current state to know where to resume; the event variants carry no position data. The trace stream's Published Language is unaffected.

---

### Q2: `daemon_resume.rs` non-Authoring fallback — is it fully subsumed?

Today `daemon_resume.rs:120–127` has:
```
BriefState::Authoring { agent_id, .. } => container_alive(agent_id).await,
BriefState::AwaitingCaptainDecision { .. } => true,
// All other non-terminal states → Failed{DaemonRestartedDuringExecution}
```

After #397, the non-Authoring fallback collapses entirely because the role chain is data. The resume logic becomes:

```
BriefState::Walking { node_id, evidence, .. } =>
    // read topology, find outgoing edges from node_id,
    // check which target nodes haven't satisfied fan-in,
    // spawn them.
BriefState::AwaitingCaptainDecision { .. } => true  // unchanged
BriefState::Authoring { agent_id, .. } => container_alive(agent_id).await  // unchanged
```

The "failed-dead" bucket for Verifying/Reviewing/Shipping/Watching disappears. That IS #487/#493 being subsumed. The migration is the fix; no separate reattach logic is needed.

---

### Bundling thesis verdict (archaeology-confirmed)

The bundling is correct. Evidence from the code: `daemon_resume.rs:120–127` has a comment explicitly naming "Verifying, Reviewing, Reworking, Shipping, Watching, Extension" as the non-resumable states. The comment is a tombstone for the gap that #397 fills. #487/#493 is not a separate bounded-context concern — it is the symptom that makes the migration urgent. Closing #397 mechanically closes #487/#493.

The ONLY code that survives as a special case is `AwaitingCaptainDecision` (Q4c above), and that is already handled in the current resume path.

---

## Proposed spec contribution

### Vocabulary decisions (what the rewritten `brief_lifecycle.md` must establish)

1. **"Phase" is retired.** No `##` heading in any spec may use "phase" to mean a lifecycle position. The only permitted uses after migration: historical prose (legacy references in prior-council synthesis) and incidental colloquial use unrelated to `BriefState`.

2. **"Node" is the canonical term.** A brief's position in the lifecycle is its current topology node, referenced by `node_id`. The operator-visible label for a brief's position is the topology's role name for that node.

3. **`Walking { node_id, evidence, retry, run_data }` is the one non-terminal working state.** `node_id` names the topology node the brief is currently at. `evidence` is the fan-in accumulator (`BTreeMap<String, EventVerdict>`). `run_data: serde_json::Value` carries node-specific context (pr_number for shipping nodes, head_sha for watching nodes — stored opaquely, not typed).

4. **`AwaitingCaptainDecision { node_id, disagreements, retry }` is the one special-cased pause state.** It is not a topology node. It is an operator-override pause at the node identified by `node_id`.

5. **`BriefEvent` variants are Published Language and do not change shape.** The display of which node a brief is at (operator-visible in dashboard and CLI) derives from `BriefState::Walking.node_id`, not from event variant names.

### Context map (post-migration)

BC-2 (Lifecycle) is **Conformist** on BC-1 (Briefing & Registry). `handle()` takes `&TeamTopology` directly. `PhaseGates` and `build_phase_gates` are deleted. `GateConfig` / `GatePolicy` / `decide()` survive as pure computation types consumed when evaluating fan-in at a node.

### Aggregate integrity rule (for rewritten spec)

`Walking.node_id` resolves against the brief's pinned topology version. The daemon always reads `agentry:team:{name}:v{version}` with the brief's pinned version in per-brief execution paths. Ban rule: `fetch_team` in `lifecycle_driver.rs` and `daemon_resume.rs` must use the brief's `topology.version`, not a hardcoded version or "latest."

---

## Non-negotiables

**N1 — `PhaseGates` struct and `build_phase_gates` function are deleted in the same PR that introduces `Walking { node_id }`.** They are the split-brain's structural form. No deprecation period, no parallel coexistence. The migration is hard-cutover at the type level; that is why it requires draining in-flight briefs first.

**N2 — Display strings for brief position derive from `node_id.0`, not from hardcoded phase-name strings.** The three `match` blocks in `views.rs:162–166`, `cli_abort.rs:163–167`, `cli_decide.rs:174–178` are deleted. The `Walking { node_id, .. }` arm provides the display string. This closes the phase-name string-literal split-brain in display code.

**N3 — `AwaitingCaptainDecision` carries `node_id` and is not a topology node.** The variant is `AwaitingCaptainDecision { node_id: NodeId, disagreements: Vec<DisagreementSummary>, retry: RetryBudget }`. On `CaptainAccepted`, the FSM resumes from `node_id` using the topology-driven post-node routing. CONTESTED: clean-arch may prefer topology node for uniformity.

**N4 — `handle()` signature changes from `(state, event, &PhaseGates)` to `(state, event, &TeamTopology)` (or a pre-built `HashMap<NodeId, GateConfig>` derived from topology at dispatch time).** The third argument must carry the full topology so the DAG walker can resolve fan-in for any node, not just the two hardcoded phase-named nodes. CONTESTED: rust-systems may prefer the pre-built map form for performance.

**N5 — The run_data field in `Walking` is `serde_json::Value`, not a typed enum.** The runtime does not interpret `run_data`; it stores and restores it. The `ShipperDone { pr_number, head_sha }` and `CiResult { head_sha }` event payloads already carry the typed values; the FSM does not need to re-type them in the state. CONTESTED: rust-systems may prefer typed RunData for compile-time correctness at the Shipping/Watching arms.

**N6 — `BriefEvent` variants are stable Published Language.** `CoderDone`, `AcVerifierDone`, `ReviewerDone`, `ShipperDone`, `CiResult` are not generalized to a single `NodeDone { node_id, verdict }`. The trace stream is consumed by the dashboard and operator tooling; renaming would break the Published Language contract. The DAG walker routes each role-specific event by looking up which node in the topology the event's `role_name` corresponds to.
