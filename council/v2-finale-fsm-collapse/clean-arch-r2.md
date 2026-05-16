# Clean-arch — round 2

**Council:** v2-finale-fsm-collapse
**Lens:** clean-arch
**Date:** 2026-05-10
**Reads:** ddd-specialist-r1, rust-systems-r1, solid-architect-r1, business-domain-r1

---

## Updated positions on contested items

### C1 — `RunData` shape: typed enum wins; solid's ISP accessor guard accepted

**Position: typed `RunData` enum (Q1a) + solid's method-accessor ISP guard.**

All four other lenses converge on typed enum. ddd-specialist's `serde_json::Value` position (N5) is the only dissent. The clean-arch argument against `serde_json::Value` remains unchanged: a deserialization error path inside `handle()` violates the pure-function invariant — `serde_json::from_value` can fail, which means `handle()` is no longer total over its inputs.

Solid's ISP refinement is accepted without reservation. Callers access `run_data.agent_id()` → `Option<&str>`, not `match run_data { RunData::Coder { agent_id } => ... }`. This is the correct boundary: the variant set is an implementation detail of the node-kind registry; callers depend on capability, not variant. If a new `RunData` variant is added, zero callers outside the registry update — which is the OCP guarantee solid is enforcing.

The method-accessor guard also resolves the clean-arch concern about recreating the phase enum one level down. A typed enum with exhaustive-match callers IS a phase enum under a different name. A typed enum with method-accessor callers is a capability envelope. The distinction is structural and the ISP guard is the fence.

**Rust-systems' `RunData::Extension { data: serde_json::Value }` variant is adopted** as the extension slot for future node types that haven't been designed yet. This gives `serde_json::Value` its legitimate place (as an escape hatch for unknown node types) without making it the primary representation.

### C2 — `AwaitingCaptainDecision` shape: revise R1 position, accept Q4a with NodeClass

**R1 position revised.** In R1 I floated eliminating the `AwaitingCaptainDecision` state variant entirely and treating `CaptainAccepted`/`CaptainRejected` as universal-aborts-style events. Reading the other lenses, this position was wrong on one dimension: it requires the FSM to accept `CaptainAccepted`/`CaptainRejected` from ANY non-terminal state, which means any brief in a random `Walking` state could be captain-accepted without the brief ever producing a coder disagreement. That is a security/correctness hole (the captain-accept arm would need a guard anyway to check whether the current state is actually parked pending a captain decision) — at which point the variant carries the same information as before, just hidden.

**Updated position: Q4a (topology node) with solid's `NodeClass` tagging.**

The topology declares an `awaiting-captain-decision` node with `gating: "operator_input"`. The FSM's `handle()` receives `CaptainAccepted`/`CaptainRejected` only when `Walking.node_id` points to a captain-decision node — the dispatch logic gates on node type. The reattach logic reads `node_class: "operator_gated"` from the topology and always-reattaches. This eliminates the `BriefState::AwaitingCaptainDecision` variant entirely while preserving the semantics.

ddd-specialist's Q4c counter (process wait state, carry `node_id`) is structurally appealing but commits the architecture to a two-tier state design: some non-terminal states are `Walking { node_id }` and one is an explicit pause state. That asymmetry will accumulate over time as new pause-state types are added (e.g. a `AwaitingOrchestratorApproval` for future governance models). Q4a handles all operator-gated pauses uniformly via `node_class`.

**Key requirement for Q4a:** ddd-specialist's point about topology versioning is load-bearing here. The captain-decision `node_id` must resolve against the brief's pinned topology version. If the team JSON is updated after a brief reaches the captain-decision node, the `CaptainAccepted` event must still route correctly. This is the foreign-key integrity rule for `Walking.node_id` generally.

**CONTESTED with ddd-specialist** who holds Q4c.

### C3 — `Authoring` variant survival: concede to rust-systems, accept named variant

**Position updated: `Authoring` survives as a named variant.**

In R1 I did not take an explicit position on this. Rust-systems N3 makes the decisive argument: `agent_id` captured in `Authoring` is structurally needed for `daemon_resume`'s `container_alive` check. Folding it into `Walking { node_id: "coder-node", run_data: RunData::Coder { agent_id } }` requires the reattach path to destructure `run_data` to find the `agent_id` — more coupling, not less.

The semantic clarity argument is also well-founded: `Authoring` means "the brief is dispatched to the coder role and we are waiting for its first output." Setting `RunData::Coder` before the coder has actually started is semantically wrong. The state transition is `Submitted → Authoring` on `CoderStarted`; until `CoderStarted` arrives, there is no coder agent.

The final state vocabulary is therefore: `Submitted | Authoring { agent_id, started_at, retry } | Walking { node_id, evidence, run_data, retry } | Shipped | Failed { reason }`. Five variants, not three. This is clean-arch acceptable: each variant has a distinct identity that is not a phase name.

**No contest from clean-arch.** This is rust-systems' wheelhouse.

### C4 — `BriefEvent` generalization: partial generalization, accept `RoleDone`, keep `CoderDisagreed`/`CoderDoneNoOp`

**Position: accept rust-systems' `RoleDone { node_id, verdict, findings, run_data }` for the four role-Done variants; keep `CoderDisagreed` and `CoderDoneNoOp` as named variants.**

ddd-specialist's N6 (Published Language stability) is a real concern. The trace stream is consumed by operator tooling. Renaming `AcVerifierDone` to `RoleDone` in the persisted trace breaks existing monitoring queries and dashboards. However, this concern applies to the TRACE stream, not to `BriefEvent` as an FSM input type. The projector translates trace entries into `BriefEvent` at the adapter boundary. The trace stream's raw `EventKind` vocabulary is NOT `BriefEvent` — it is the adapter's raw schema. The Published Language for operator tooling is `EventKind`, not `BriefEvent`.

Therefore: `BriefEvent` can generalize to `RoleDone { node_id, verdict, findings, run_data }` without breaking operator tooling, as long as the trace adapter continues to emit `EventKind::Done { verdict, role_name }` in the trace stream. The projector's translation layer maps `EventKind::Done` + node lookup → `BriefEvent::RoleDone { node_id: resolved, verdict, ... }`. The operator-visible trace is unchanged; the FSM input type is generalized.

`CoderDisagreed` and `CoderDoneNoOp` must stay as named variants because they are behavioral discriminants that change routing logic, not just verdict carriers. A `RoleDone` with `verdict: Disagreed` would require the FSM's Walking arm to inspect `run_data` to decide whether to park at a captain-decision node — that is the phase-specific logic leaking back into the generic arm. The named variants keep the routing explicit.

**Residual contest with ddd-specialist on `BriefEvent` vocabulary**: my position is that `BriefEvent` is NOT the Published Language (that is `EventKind` in the trace); ddd-specialist may hold that they are the same. This distinction matters for whether `RoleDone` is an acceptable rename.

### C5 — `handle()` signature: `WalkConfig` / `&GateConfig` wins over `&TeamTopology` direct

**Position: pre-built `WalkConfig` (rust-systems N4), specifically solid's ISP refinement of passing only current-node's `GateConfig`.**

ddd-specialist's N4 (Conformist, pass `&TeamTopology` directly) is architecturally attractive — it eliminates the pre-computation step and makes `handle()` directly dependent on the topology. But it has a concrete problem: `handle()` lives in `orchestrator-types`. `TeamTopology` also lives in `orchestrator-types`. This is an intra-crate reference, which is fine at the crate level. But it makes `handle()` do topology traversal internally — increasing its complexity from "pure lookup against pre-indexed structures" to "topology graph traversal on every call." The prior council's non-negotiable N1 was that `handle()` is a pure transition table, not a graph walker. Making it do topology traversal violates the spirit of that invariant even if it preserves the letter (no I/O, no async).

Solid's refinement is correct: `handle()` takes the CURRENT node's `GateConfig` only (`&GateConfig`), not the full gate map. The caller looks up the current node's config from a `HashMap<NodeId, GateConfig>` before calling `handle()`. This is the ISP improvement — `handle()` depends on exactly what it needs for the current transition, not the full topology.

**`WalkConfig` as the pre-built struct** (rust-systems' concrete proposal):

```
WalkConfig {
    adjacency: HashMap<NodeId, Vec<NodeId>>,
    node_configs: HashMap<NodeId, NodeConfig>,  // NodeConfig carries GateConfig + NodeClass
}
```

Constructed at dispatch from `TeamTopology` in `orchestrator-runtime`, cached as `Arc<WalkConfig>`, threaded through `projector_task`. Identical pattern to `Arc<PhaseGates>` today. The types (`WalkConfig`, `NodeConfig`, `NodeId`) live in `orchestrator-types`; the construction function lives in `orchestrator-runtime`. Dependency direction preserved.

**Clean-arch non-negotiable**: `WalkConfig` must NOT include Redis connection handles, topology version strings for lookup, or anything that requires I/O to evaluate. It is a pure data structure computed once from the topology at dispatch.

### C6 — Outbox persistence: solid is right; this is in scope

**Position updated from R1: outbox persistence (`agentry:brief:{id}:outbox`) is required for pure projection to be true.**

This is the most significant update from reading other lenses. My R1 did not address this at all. Solid N5 is correct: `all_messages: Vec<RoutedMessage>` in `handle_brief` (`daemon.rs:556`) is NOT derivable from `BriefState.evidence`. The evidence map carries `NodeId → EventVerdict`; it does NOT carry the content of the messages each upstream role wrote to downstream roles. When the daemon resumes after restart, it can know "the coder node has shipped" from `evidence` but it cannot know "the coder told the reviewer to focus on lines 40-60 of src/lib.rs" without the outbox.

Rust-systems' counter (outbox reconstructable from trace replay) is partially correct but incomplete. The trace stream carries `EventKind::Message` entries for each inter-role message. These can be replayed to reconstruct `all_messages`. However, trace replay adds latency proportional to the trace stream length — for a brief that has been running for an hour with many tool-call events, replaying the full trace to extract the inter-role messages is expensive. More importantly, the current cursor design does not expose a "replay from beginning to extract outbox" operation as a first-class concept; the projector_task XREAD from cursor `0-0` replays FSM events, not message events.

The pragmatic path: persist the outbox to Redis as roles ship. `agentry:brief:{id}:outbox` is a Redis hash or sorted set keyed by `(from_node, to_node, timestamp)`. Written by `handle_brief` as it accumulates `all_messages`. Read by the reattach path to seed `all_messages` before re-running the DAG walker. This is one additional Redis write per inter-role message (small) with a large correctness benefit (pure projection claim becomes true).

**Scope implication for #397**: solid is right that this is in scope, not a follow-up. Without outbox persistence, #487/#493 is NOT fully subsumed by #397 — reattach for briefs past the first role requires either trace replay or a stale ready-set. Adding a follow-up to do outbox persistence after #397 merges means a window where the "pure projection" claim in the spec is false. The spec invariant must be true when it is ratified, not aspirationally true pending a follow-up.

This adds approximately one slice to the decomposition (between slices a+b and slice d in rust-systems' PR alpha/beta plan). Or it can be bundled into slice d as an additional required change.

**CONTESTED with rust-systems** who holds that trace replay is sufficient.

---

## New non-negotiables surfaced by reading other lenses' R1

**N_NEW_1 — `NodeId` is a newtype, not a raw `String`; never an enum.**

Solid N1 and rust-systems N6 both insist on this. From clean-arch: a raw `String` for `node_id` creates confusion at match sites where `agent_id: String` and `node_id: String` are both in scope. The newtype `pub struct NodeId(pub String)` with `#[serde(transparent)]` costs zero at runtime, prevents type confusion at compile time, and makes `HashMap<NodeId, ...>` impossible to accidentally populate with `BriefId` values. Lives in `orchestrator-types/src/team.rs` alongside `RoleRef`.

**N_NEW_2 — `build_phase_gates` and `PhaseGates` are deleted in the same atomic PR as the `BriefState` enum collapse.**

Not a new position from clean-arch R1, but rust-systems' concrete migration analysis (skip slice c, go directly to d) makes this sharper. The "stepping stone" slice c — adding `node_id` to `Verifying`/`Reviewing` while keeping those variants — is waste. Given the hard-cutover model (drain-and-restart), no deployed version needs to read both `Verifying { node_id }` and `Walking { node_id }`. The stepping stone only helps if a dual-FSM shadow-run is planned. It isn't.

**N_NEW_3 — Display strings for brief position derive from `node_id.0`, not from variant names.**

ddd-specialist N2 maps the three display-code `match` blocks that hardcode phase-name strings: `views.rs:162-166`, `cli_abort.rs:163-167`, `cli_decide.rs:174-178`. After collapse, `BriefState::Walking { node_id, .. } => node_id.0.as_str()` is the display arm. These three files must be updated in the atomic PR. The cfdb ban rule against phase-name string literals in display code enforces this fence post-merge.

**N_NEW_4 — Topology version pinning for `Walking.node_id` is a spec invariant, not prose.**

ddd-specialist's aggregate integrity rule: `Walking.node_id` resolves against the brief's pinned topology version only. The daemon always reads `agentry:team:{name}:v{version}` with the brief's pinned version in per-brief execution paths. This must be expressed as a cfdb ban rule (no `fetch_team` call in `lifecycle_driver.rs` or `daemon_resume.rs` that does not use the brief's pinned `topology.version`) and as an operational invariant in the rewritten spec.

**N_NEW_5 — Cfdb ban rules ship in the same epic, not follow-up issues.**

Business-domain N6 and `feedback_no_tech_debt_for_speed` align here. Three ban rules are mandatory deliverables:
1. No phase-name string literals in `orchestrator-runtime` or `orchestrator-types` (except the topology parser).
2. `BriefState` enum has exactly the variants `{Submitted, Authoring, Walking, Shipped, Failed}`.
3. `RunData` variant names must not match the legacy phase-name list.

These land in the same epic as the type collapse, not in a follow-up issue.

---

## Convergence map

The five lenses converge on more than they contest after reading each other:

| Item | Convergence status |
|---|---|
| Hard cutover (Q3a) | **Full convergence.** All 5 lenses agree. Drain-and-restart, no parallel FSM, no per-brief opt-in. |
| `WalkConfig` replaces `PhaseGates`, lives in `orchestrator-types` | **Full convergence.** All lenses agree on the type placement and the construction-in-runtime pattern. |
| `NodeId(String)` newtype | **Full convergence.** All lenses agree. |
| `BriefState` → 5 variants (Submitted, Authoring, Walking, Shipped, Failed) | **Near-full convergence.** ddd-specialist proposed 4 variants (Submitted/Walking/Shipped/Failed), rust-systems proposes 5 (preserving Authoring). Clean-arch sides with rust-systems for the `agent_id` reattach reason. |
| `build_phase_gates` deleted | **Full convergence.** All lenses treat it as the bridge's construction site. |
| Skip slice c (stepping stone) | **Full convergence.** Rust-systems analysis; all lenses accept. |
| Outbox persistence required | **Near-convergence.** Solid insists + clean-arch accepts; rust-systems contests. Captain must settle. |
| `RunData` typed enum + method-accessor ISP guard | **Near-convergence.** Rust-systems, solid, business-domain, clean-arch agree. ddd-specialist holds `serde_json::Value`. Captain must settle. |
| `BriefEvent::RoleDone` generalization | **Split.** Rust-systems proposes; ddd-specialist contests on Published Language grounds; clean-arch accepts with the trace-vs-FSM-input distinction. Captain must settle. |
| Q4: captain-decision as topology node (Q4a) | **Near-convergence.** Rust-systems, solid, business-domain, clean-arch agree. ddd-specialist holds Q4c. Captain must settle. |
| `Authoring` survival | **Split.** Rust-systems + clean-arch keep it; ddd-specialist collapses it into Walking. |
| Cfdb ban rules as mandatory deliverables | **Full convergence.** All lenses agree. |
