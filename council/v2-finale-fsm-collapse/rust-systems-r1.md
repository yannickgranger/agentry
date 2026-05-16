# Rust-systems — round 1 (revised: migration archaeology mode)

Council: `v2-finale-fsm-collapse`
Lens: rust-systems
Date: 2026-05-10

Reframe note: this is not a greenfield type-design exercise. It is an
in-flight migration with a documented destination. The archaeology below
maps the exact state of the runway and the minimum verb sequence to land.

---

## Archaeology

### Migration timeline (commits + LOC)

The 396-series migration landed in four commits, all now on `develop`:

| Slice | Commit | Date | LOC | What landed |
|---|---|---|---|---|
| 396a | `1300dfd` | 2026-05-06 | +498 | `GatePolicy`, `GateConfig`, `PhaseGates`, `Decide`, `decide()` — additive, nothing wired |
| 396b-1 | `64dc85c` | 2026-05-06 | +67 | `role_name` field on `AcVerifierDone` + `ReviewerDone` — prerequisite for multiset keying |
| 396b-2 | `26e0b45` | 2026-05-07 | +306 | `received/expected/policy` on `Verifying`+`Reviewing`; `handle()` gains `&PhaseGates` third arg; `build_phase_gates` wired at dispatch and reattach |
| 396b-3 | `8a8d671` | 2026-05-07 | +497 | `handle()` Verifying+Reviewing arms call `decide()`; `lifecycle_driver` fails brief on `InvalidTransition` |
| E/1 | `92c751a` | 2026-05-07 | +274 | Empty-phase auto-skip (`decide()` vacuously passes when `expected_roles` is empty) — explicitly labeled "tactical bridge" for Pattern 3 (#397) |

`#397` was never started. The spec explicitly labels the auto-skip bridge:
`specs/concepts/brief_lifecycle.md:254` — "Pattern 3 (#397) collapses the phase enum entirely; this auto-skip is the tactical bridge."

### The runway state: what 396b-2 already established

The most important archaeology finding for #397's migration path:

**396b-2 (`26e0b45`) already introduced `received: BTreeMap<String, EventVerdict>` on `Verifying` and `Reviewing`.** The keys in this map are the full role names from `AcVerifierDone.role_name` and `ReviewerDone.role_name` — e.g. `"ac-verifier-claude-agentry"`, `"reviewer-mechanical-agentry"`.

The `expected_roles: Vec<String>` fields on `Verifying` and `Reviewing` carry the same full role names, populated from `build_phase_gates` which pushes `role_name.clone()` (the full name, not the short kind):

```
// lifecycle_driver.rs:440-441
match orchestrator_types::lifecycle::role_kind(role_name) {
    Some("ac-verifier") | Some("verifier") => verifying_roles.push(role_name.clone()),
```

So `expected_roles` holds `["ac-verifier-claude-agentry", "ac-verifier-gemini-agentry", "ac-verifier-grok-agentry"]` — full role names, matching topology role entries exactly.

**The `Walking { evidence: BTreeMap<NodeId, EventVerdict> }` shape proposed in #397's issue body is structurally identical to the existing `received: BTreeMap<String, EventVerdict>` on `Verifying`/`Reviewing`. The key type is already the topology node's role name string.** `NodeId` is a rename + newtype over the existing `String` key. The evidence accumulator is already in production. #397's job is to generalize it from two hardcoded phases to any node.

### The `PhaseGates` dep graph and deletion path

`PhaseGates` is produced at one site and consumed at three:

| Site | File | Line | Role |
|---|---|---|---|
| Producer | `lifecycle_driver.rs` | 431–455 | `build_phase_gates(&team)` constructs it |
| Consumer 1 | `daemon.rs` | 388–412 | Constructs `Arc<PhaseGates>`, passes to `projector_task` spawn |
| Consumer 2 | `daemon_resume.rs` | 233 | Same — reattach path |
| Consumer 3 | `lifecycle.rs` | 319 | `handle(state, event, gates: &PhaseGates)` signature |

`PhaseGates` also appears in `orchestrator-types/tests/lifecycle.rs` at 5 helper functions (`no_gates`, `single_role_gates`, `three_ac_verifier_gates`, `two_reviewer_gates`, `custom_gates` — lines 7, 21, 1035, 1056, 1333).

Deletion path: replace `PhaseGates` with a `WalkConfig` (per-node gate map) in the same PR that changes `handle()`'s signature. The three production call sites are tightly coupled — all must update atomically. The test helpers are mechanical rewrites. Total file changes: 5 production files + 1 test file.

**`role_kind()` (`lifecycle.rs:279`) is the other artifact that must die.** It currently serves two roles:
1. `build_phase_gates`: classifies roles into verifying/reviewing buckets
2. `translate_trace_entry` (`lifecycle_ports.rs:101, 133`): maps agent's full role name to short kind to dispatch `BriefEvent` variant

Under #397, role (1) disappears (topology nodes declare their own kind). Role (2) is subtler — the translator still needs to know "is this agent a coder, shipper, ci-watcher, or generic role?" to produce the right `BriefEvent`. More on this in the event-shape section.

### `translate_trace_entry` — the production translator boundary

`lifecycle_ports.rs:92–200`. This is the boundary between the Redis trace stream and the FSM. Its current shape:

1. On `EventKind::Event { payload }` with `agent_event == "spawned"`: memos `agent_id → role_name` (full name), emits `CoderStarted` for coder-kind
2. On `EventKind::Done`: looks up `role_by_agent[agent_id]` → full role name → calls `role_kind()` → dispatches to `CoderDone`/`AcVerifierDone`/`ReviewerDone`/`ShipperDone`/`CiResult`
3. Daemon-side events: detects serialised `BriefEvent` payload and passes through directly

The memo `role_by_agent: HashMap<String, String>` maps `agent_id → full_role_name`. This memo is reconstructed per `RedisEventSource` instance from the trace stream replay (every `spawned` event fires the insert at `lifecycle_ports.rs:102`). It is in-process state, reconstructed deterministically from trace replay — no Redis backing needed.

### Q1 — RunData: what the spec already implies

`specs/concepts/brief_lifecycle.md:374, 385` both say Pattern 3 "will lift [gate policy] to per-edge config in topology JSON." The spec describes per-edge metadata, not per-phase payload on `BriefState`. This is a key signal: the spec's intent is that the topology JSON declares what each node carries, not that `BriefState` carries a typed payload mirror.

However, look at what `Shipping` and `Watching` carry today: `pr_number: u32, head_sha: String`. These are NOT derivable from the topology or the trace replay — they are produced by the shipper agent's output and must be persisted in state for the `Watching → Shipped` transition (CI watcher needs the `head_sha` to match against). They are state that the FSM must carry forward.

The archaeology resolves Q1 by asking: **what state is load-bearing for downstream transitions and cannot be recomputed from the trace?**

- `Authoring.agent_id` — needed for container-alive check at reattach. Load-bearing.
- `Watching.pr_number` + `Watching.head_sha` — needed for the CI watcher. Load-bearing.
- `AwaitingCaptainDecision.disagreements` — needed for `captain decide list` display. Load-bearing but display-only.
- `Verifying.received` / `Reviewing.received` — the evidence accumulator. Replayable from trace (each `AcVerifierDone`/`ReviewerDone` replayed through `handle()` rebuilds it). But the accumulator IS already persisted in state (396b-2 ships it on `BriefState`). Keeping it in `Walking.evidence` is the natural continuation.

**My Q1 position (archaeology-confirmed): typed `RunData` enum, not `serde_json::Value`.** The spec's "lift to per-edge topology JSON" language refers to gate *policy* configuration — `AllMustPass` vs `FailFast` vs `Majority` — not to the FSM's persisted payload. Those are separate concerns. The persisted payload (`pr_number`, `head_sha`, `agent_id`, `disagreements`) is a small, bounded set of values that the FSM's transition function needs to build the next state. `serde_json::Value` as the primary shape would introduce `serde_json::Error` paths inside `handle()`, which is a pure function. Typed `RunData` with an `Extension` escape hatch is correct.

### Topology lookup performance: existing `TeamTopology` methods suffice

`team.rs:87–116` already has `outgoing(role)`, `incoming(role)`, `inbound_roles(role)`. All are O(N) linear scans over `message_graph`. For the agentry-self-host-v0 topology: 14 edges, 8 roles. Negligible cost.

The question is: does the FSM transition function need to look up outgoing edges per transition? Under the #397 design, `handle()` computes the NEXT state from `Walking { node_id }`. The "give me the next nodes after X" lookup is needed to build the proposed `Walking { node_id: next }`. But wait — in the collapsed model, when a node's gate `decide()` returns `Pass`, what is `node_id` set to?

The answer depends on the topology shape: `node_id` advances to the NEXT node in the DAG (following outgoing edges). For a single-output edge this is trivial. For a fan-out (coder → {verifier-claude, verifier-gemini, verifier-grok}), the state becomes `Walking { node_id: <fan-in node>, evidence: {} }` (the next gate node, not the current fan-out source). This is the job of `WalkConfig.adjacency`.

**Pre-computing `WalkConfig` at dispatch (once) is the right call.** It is the exact pattern that 396b-2 established with `PhaseGates` — computed once from `TeamTopology` at dispatch, cached as `Arc<...>`, threaded into `projector_task`. The `WalkConfig` is the generalized `PhaseGates`.

**The `TeamTopology` struct does NOT need modification** to support the #397 DAG walk — it already has `outgoing()` and `inbound_roles()`. The `WalkConfig` is derived from it at dispatch; the topology itself is unchanged.

---

### The a-f slicing: migration-archaeology verdict

The 396-series pattern was: types first (396a, additive, nothing wired) → wire prerequisite (396b-1) → shape change (396b-2) → behavior change (396b-3) → edge-case tactical bridge (E/1). Each slice was verifiable in isolation; no big-bang.

For #397 the equivalent slicing, derived from the existing runway state:

**alpha (≡ 396a pattern): lift gate policy to topology JSON schema.**
- Add `policy: GatePolicy` and `expected_inbound: Vec<String>` fields to `MessageEdge` in `team.rs`
- Update topology JSON parser/validator
- `build_phase_gates` reads policy from team instead of hardcoding `AllMustPass`
- `PhaseGates` still exists, `handle()` unchanged, `BriefState` unchanged
- `specs/concepts/brief_lifecycle.md:374, 385` comments become resolved ("Pattern 3 will lift..." → lifted)
- Verifiable: existing integration tests pass; topology validation tests gain policy assertions
- LOC estimate: +~100 in `orchestrator-types/src/team.rs` + validator + topology JSON update

**beta-1 (≡ 396b-2 pattern): introduce `Walking` alongside old variants.**
- Add `Walking { node_id: NodeId, evidence: BTreeMap<NodeId, EventVerdict>, run_data: RunData, retry: RetryBudget }` to `BriefState`
- Add `NodeId(String)` newtype to `orchestrator-types/src/team.rs`
- Add `RunData` typed enum to `lifecycle.rs`
- Add `WalkConfig { adjacency, node_configs }` struct — replaces `PhaseGates`
- Update `handle()` signature: `gates: &PhaseGates` → `config: &WalkConfig`
- Add `Walking` match arms to `handle()` (the full DAG-walk transition logic)
- **Do NOT yet delete** `Verifying`, `Reviewing`, `Reworking`, `Shipping`, `Watching`, `Extension`, `AwaitingCaptainDecision` — they remain as dead variants in the enum. This makes beta-1 non-deployable standalone but keeps each commit's diff reviewable.
- This is an intra-PR commit; beta-1 and beta-2 are commits within one PR, not separate briefs.

**beta-2 (≡ 396b-3 pattern + enum collapse): delete old variants + update all match sites.**
- Delete `Verifying`, `Reviewing`, `Reworking`, `Shipping`, `Watching`, `Extension`, `AwaitingCaptainDecision` from `BriefState`
- Delete `PhaseGates`, `build_phase_gates`, `role_kind()` from `lifecycle.rs` and `lifecycle_driver.rs`
- Update all match sites: `cli_abort.rs`, `cli_decide.rs`, `daemon_resume.rs`, `reaper_ports.rs`, `lifecycle_driver.rs`
- Update `translate_trace_entry` in `lifecycle_ports.rs` (see below)
- The compile-error flood from deleting old variants IS the safety net — exhaustive match enforcement
- **This is the irreducible atomic core.** It cannot be split further without a dual-FSM bridge.
- LOC estimate: −~300 (old variants + arms), +~150 (new Walking arms + WalkConfig), net −150

**gamma: spec rewrite (slice f).** `specs/concepts/brief_lifecycle.md` rewrite removing all Phase-enum language. Standalone doc PR after beta lands.

**migration brief: drain-and-restart.** Operator brief; not a code PR.

Note: the captain's preliminary slicing (a-f) maps as: a → alpha, b → folded into alpha, c → skipped (stepping stone that adds complexity without operational benefit given drain-and-restart), d → beta-1+beta-2, e → subsumed by beta-2, f → gamma.

### `translate_trace_entry` impact — the role_kind() successor

`role_kind()` in `lifecycle_ports.rs:101, 133` serves the translator. Under #397 this function's call sites need replacement:

- `lifecycle_ports.rs:101`: on `spawned` event, `role_kind(role)` decides whether to emit `CoderStarted`. Under #397, the topology node metadata declares the role kind — the spawned event carries the role name, which IS the `NodeId`. The check "is this agent a coder?" becomes "does this role's node-kind == `coder`?", which requires looking up the `WalkConfig.node_configs[NodeId].kind`. The `RedisEventSource` needs access to `WalkConfig` for this check. **This is the key translator change.**
- `lifecycle_ports.rs:133`: on `Done`, dispatches to role-kind-specific `BriefEvent` variants. Under #397 with the generalized `RoleDone { node_id }` event, this collapses to: look up `role_by_agent[agent_id]` → `node_id`; check `node_configs[node_id].kind` for special handling (coder disagreement, shipper pr_number, ci-watcher verdict mapping); otherwise emit `RoleDone { node_id, verdict, ... }`.

The translator needs `WalkConfig` threaded into it (or into `RedisEventSource`). Since `RedisEventSource` is already constructed at dispatch with a known `brief_id`, adding `walk_config: Arc<WalkConfig>` to its constructor is the correct move. This keeps the translator stateless (pure function) with `WalkConfig` as an argument.

**`RedisEventSource` gains a `walk_config: Arc<WalkConfig>` field.** This is an additive change to its constructor. The `EventSource` trait itself is unchanged (`next()` signature is stable).

---

## Proposed spec contribution

### `BriefState` — 5 variants (down from 11)

```rust
pub enum BriefState {
    Submitted,
    Authoring { agent_id: String, started_at: Ts, retry: RetryBudget },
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

`Authoring` survives as a named variant (CONTESTED — see N3).

### `RunData` — typed, bounded enum with extension slot

```rust
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RunData {
    None,
    Coder { agent_id: String },
    PrTracking { pr_number: u32, head_sha: String },
    CaptainDecision { disagreements: Vec<DisagreementSummary> },
    Extension { data: serde_json::Value },
}
```

The `Extension` slot answers the "future flexibility" argument without contaminating the typed core with untyped `Value`.

### `BriefEvent` — generalized `RoleDone` replaces 4 role-specific Done variants

Delete: `CoderDone`, `AcVerifierDone`, `ReviewerDone`, `ShipperDone`
Add: `RoleDone { node_id: NodeId, verdict: EventVerdict, findings: Vec<ReviewFinding>, run_data: Option<RunData> }`
Keep: `CoderStarted`, `CoderDoneNoOp`, `CoderDisagreed` (behavioral discriminants, not just verdicts), all infrastructure/operator events

### `WalkConfig` — replaces `PhaseGates`

```rust
pub struct WalkConfig {
    pub adjacency: HashMap<NodeId, Vec<NodeId>>,
    pub node_configs: HashMap<NodeId, NodeConfig>,
}

pub struct NodeConfig {
    pub expected_inbound: Vec<NodeId>,
    pub policy: GatePolicy,
    pub kind: NodeKind,
}

pub enum NodeKind {
    Coder,
    AcVerifier,
    Reviewer,
    Shipper,
    CiWatcher,
    CaptainGate,
    Generic,
}
```

`NodeKind` replaces `role_kind()`. Built at dispatch from `TeamTopology` + role name prefix convention (or, after alpha lands, from explicit topology metadata).

### `handle()` new signature

```rust
pub fn handle(
    state: &BriefState,
    event: &BriefEvent,
    config: &WalkConfig,
) -> Result<BriefState, Box<InvalidTransition>>
```

### Cargo.toml impact

Zero changes. No new crate deps, no feature flags. The refactor is entirely internal to `orchestrator-types` and `orchestrator-runtime`.

### cfdb ban rules (propose after beta lands)

1. No `BriefState` variant names other than `{Submitted, Authoring, Walking, Shipped, Failed}` in `orchestrator-types/src/lifecycle.rs`
2. No string literal matching role kind prefixes (`"ac-verifier-"`, `"reviewer-"`, etc.) outside `orchestrator-types/src/team.rs`
3. No direct call to `build_phase_gates` outside `lifecycle_driver.rs` (the builder becomes `build_walk_config` and is the single construction site)

---

## Non-negotiables

**N1 (held): `BriefState`, `BriefEvent`, `RunData`, `WalkConfig`, `NodeId`, `NodeConfig`, `NodeKind` in `orchestrator-types`. I=0.0 preserved.**

All new types are pure data with a pure transition function. `WalkConfig` is computed from `TeamTopology` at dispatch (in `orchestrator-runtime`) — `lifecycle.rs` never touches Redis or tokio.

**N2: Typed `RunData` enum, not `serde_json::Value`. CONTESTED if another lens prefers pure data-driven flexibility.**

The spec's "lift to per-edge topology JSON" language refers to gate policy configuration, not to the FSM's persisted payload. The `pr_number`/`head_sha`/`agent_id` values are transition-function inputs that cannot be untyped without introducing error paths inside a pure function. The `Extension` slot provides the escape hatch.

**N3: `Authoring` survives as a named variant. CONTESTED.**

Rationale: `Authoring.agent_id` is needed for container-alive checks at reattach (`daemon_resume.rs:126`). If `Authoring` becomes `Walking { node_id: coder-node, run_data: RunData::Coder { agent_id } }`, then reattach must destructure `Walking` + `run_data` to find `agent_id`. This is doable but makes `daemon_resume` more fragile. The semantic clarity of "brief is dispatched but coder hasn't reported yet" justifies the named variant. The cost: one extra match arm at each match site.

**N4: `handle()` takes `&WalkConfig`, not `&TeamTopology`. CONTESTED if clean-arch prefers raw topology.**

`WalkConfig` is pre-computed (once per dispatch) adjacency + per-node gate config. Passing `&TeamTopology` into `handle()` would make `handle()` do O(N) edge traversals per transition call. Pre-computing is the 396-series established pattern (`Arc<PhaseGates>` → `Arc<WalkConfig>`).

**N5: beta-1 and beta-2 are commits within one PR, not separate briefs.**

The enum collapse (beta-2) makes the codebase uncompilable in isolation until all match sites are updated. The PR is atomic; its internal commits are sequential. This respects `feedback_brief_sizing.md` — the coder's self-review runs over the full PR, not an intermediate non-compiling state.

**N6: `RedisEventSource` gains `walk_config: Arc<WalkConfig>`. The `EventSource` trait is unchanged.**

The translator needs node-kind lookups to produce `CoderStarted` and handle special-case events. The `WalkConfig` is the correct home for this. The trait surface remains `next() -> Result<Option<BriefEvent>, ...>` — no trait modification.

**N7 (held): No `#[non_exhaustive]` on `BriefState` or `BriefEvent`. The compiler's exhaustiveness check IS the fence.**

The compile-error flood when old variants are deleted in beta-2 is not a problem — it is the mechanism. Every match site that needs updating will fail to compile, and the developer MUST handle each site. This is OCP enforcement by the type system.

**N8: `NodeId(String)` newtype, not raw `String`. Zero runtime cost, prevents type confusion.**

Lives in `orchestrator-types/src/team.rs` alongside `TeamName` and `RoleRef`. Serializes transparently.

---

### Bundling thesis verdict (archaeology-mode)

`#397 + #487/#493` bundle correctly. The archaeology confirms: `daemon_resume.rs:125–129`'s per-state match (the #487/#493 bug) collapses to a trivial `matches!(state, BriefState::Walking { .. } | BriefState::Submitted)` when the enum collapse lands in beta-2. The #487/#493 fix is not a separate brief — it is a forced consequence of the enum collapse. The acceptance criterion "daemon swap mid-Reviewing must reattach successfully" becomes trivially satisfied because `Walking` covers all mid-flight states uniformly.

**PR sequence:**
1. alpha: topology gate policy config (+~100 LOC, standalone, testable)
2. beta: enum collapse PR (beta-1 + beta-2 commits, −150 LOC net, closes #487/#493 as forced AC)
3. gamma: spec rewrite (doc-only)
4. migration brief: drain-and-restart (operator action)
