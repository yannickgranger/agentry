# DDD-specialist — round 2

---

## Updated positions on contested items

### C1 — `RunData` shape: CONCEDE typed enum, with one guard

**Conceding Q1b (`serde_json::Value`). Accepting Q1a (typed enum).**

Solid's method-accessor ISP guard resolves my concern. My objection was that a typed `RunData` enum would be exhaustively matched outside the FSM, recreating the phase enum at one level of indirection. The ISP guard eliminates that risk: callers call `run_data.pr_number()` → `Option<u32>`, never `match run_data { RunData::PrTracking { .. } => ... }` outside the enum's own module.

My "Conformist on topology Published Language" concern was also partially wrong: the variants are NOT node-name-typed (`RunData::Verifying`, `RunData::Reviewing`) — they are data-shape-typed (`RunData::PrTracking`, `RunData::CaptainDecision`). Business-domain names this correctly: "node-CLASS-typed, not node-INSTANCE-typed." A typed enum keyed by what data the node carries is a vocabulary primitive (runner doctrine), not methodology-in-Rust.

One guard I insist survives: **no `RunData` variant may carry a name that maps 1:1 to a topology phase name.** `RunData::Coder`, `RunData::PrTracking`, `RunData::CaptainDecision` — acceptable. `RunData::Verifying`, `RunData::Shipping`, `RunData::AwaitingDecision` — forbidden (same violation, smaller enum). This is cfdb-enforceable and must be a ban rule in the same epic.

Rust-systems' proposed `RunData` set (`None`, `Coder`, `PrTracking`, `CaptainDecision`, `Extension`) satisfies this guard.

### C2 — `AwaitingCaptainDecision` shape: UPDATE — move toward Q4a with conditions

**Updating R1 position. Partial concede from Q4c toward Q4a.**

Business-domain's optional-node argument resolves my primary objection. I had written: "every topology bears overhead of a node rarely reached." If the topology node is optional (teams that never produce coder disagreements simply omit it), the overhead argument evaporates.

The DDD distinction I drew — "operator override ≠ methodology step, therefore not a topology node" — is partially wrong. Business-domain's framing is sharper: captain-decide IS a methodology step for teams that choose to include it. A topology that declares an operator-gated node is describing its methodology ("when the coder disagrees, stop and ask the captain before proceeding"). That IS the team topology's job.

**Conditions for Q4a that DDD insists on:**

1. The topology node must be optional. Teams that omit it: a `CoderDisagreed` event from the coder node has no outbound edge to route to, so the FSM transitions to `Failed { reason: UnhandledDisagreement }` or similar. Teams that include it: the event routes to the captain-decision node normally.

2. The `AwaitingCaptainDecision` variant in `BriefState` is deleted. The brief is `Walking { node_id: "awaiting-captain-decision", run_data: RunData::CaptainDecision { disagreements }, ... }`. This keeps the three-variant FSM (`Walking`, `Shipped`, `Failed`).

3. The aggregate integrity rule still applies: `Walking.node_id` must resolve against the brief's pinned topology version. The captain-decision node, like all nodes, is a topology-version-scoped reference.

**I do NOT concede the clean-arch Q4 variant** (eliminate the state entirely, make `CaptainAccepted`/`CaptainRejected` universal events handled without a paused state). The brief must be visibly parked in the dashboard and in the verdict stream — operators need to see "this brief is awaiting a captain decision." A pure-universal-event model would make the brief appear to be `Walking` at the coder node indefinitely, which is misleading. The Q4a node makes the pause explicit and queryable.

**Remaining CONTESTED with clean-arch:** whether the topology node approach or the universal-events approach is cleaner for the platform. DDD insists the paused state must be observable as a distinct lifecycle position, which requires either a `Walking` at a specific node (Q4a) or a named state. Q4a is cleaner than a named state for the reasons both solid and business-domain argue.

### C3 — `Authoring` variant survival: CONCEDE to rust-systems N3

**Conceding the collapse of `Authoring` into `Walking`.**

Rust-systems' argument is technically correct: folding `Authoring` into `Walking` before `CoderStarted` is semantically wrong because `RunData::Coder { agent_id }` would be set before the coder has actually started. The current `Submitted → Authoring` transition carries the `agent_id` at the moment of spawn, not before. Under `Walking`, the brief would be at the coder node in `RunData::None` until `CoderStarted` fires, then the FSM would need to update `run_data` to `RunData::Coder { agent_id }` — which is a second transition on the same event, or a merged transition.

That said, my R1 vocabulary-purity goal (collapse to `{Submitted, Walking, Shipped, Failed}`) is achievable even with `Authoring` retained — `Authoring` is not a phase name, it is a primitive lifecycle concept ("the entrypoint role is actively running"). It does not encode methodology. A topology with three coder-equivalent roles in sequence could still model each as "authoring" without the enum needing to change. The term is generic enough.

**Final position:** retain `Authoring { agent_id, started_at, retry }` as a named variant. It is a legitimate lifecycle primitive (entry role is active), not a topology-specific phase name. The DDD vocabulary argument for its removal was overstated.

### C4 — `BriefEvent` generalization: PARTIALLY CONCEDE — split the difference

**Conceding partial generalization. Defending Published Language stability for operator-visible signals.**

Rust-systems proposes `RoleDone { node_id, verdict, findings, run_data }` replacing `CoderDone`, `AcVerifierDone`, `ReviewerDone`, `ShipperDone`. The argument is correct that a topology with arbitrary node types cannot maintain a static role-kind→event-variant mapping long-term.

However, the Published Language concern is real and must be addressed concretely. The trace stream is consumed by:
- The dashboard (parses `BriefEvent` JSON)
- Operator tooling (cfdb queries, forensics)
- Future external consumers (OSS users, v3 interfaces)

If `CoderDone` becomes `RoleDone { node_id: "coder-claude-agentry", verdict: "shipped", ... }`, the operator's dashboard filter "show me all briefs where the coder shipped" becomes a JSON field match on `node_id` rather than a variant match on `CoderDone`. This is MORE flexible, not less — it does not break the Published Language, it generalizes it. The event shape is stable; the discriminant moves from variant name to `node_id` field.

**The one Published Language boundary I defend:** `CoderDisagreed` and `CoderDoneNoOp` must remain as named variants. These are not just verdicts — they are behavioral discriminants that change routing logic. `CoderDisagreed` triggers the `AwaitingCaptainDecision` routing; `CoderDoneNoOp` triggers the no-op short-circuit. A generic `RoleDone { verdict: NoOp }` or `RoleDone { verdict: Disagreed }` would require consumers to know that certain verdict values have special routing semantics — that IS methodology knowledge in the Published Language. Named variants make the semantics explicit.

**Position for R2:** Accept `RoleDone { node_id, verdict, findings, run_data }` replacing `CoderDone`, `AcVerifierDone`, `ReviewerDone`, `ShipperDone`. Retain `CoderDisagreed` and `CoderDoneNoOp` as named variants. Keep all infrastructure/operator events unchanged.

### C5 — `handle()` signature — pre-built `WalkConfig` vs `&TeamTopology` directly: CONCEDE with DDD rationale

**Conceding `&TeamTopology` direct in favor of pre-built `WalkConfig` / `HashMap<NodeId, GateConfig>`.**

My Conformist argument — "passing topology directly IS the Conformist pattern" — conflated the relationship pattern with the API surface. Conformist means BC-2 adopts BC-1's types without translation, not that BC-2's core functions must take BC-1's aggregate directly.

The other three lenses' argument is correct from a pure-function perspective: `handle()` must remain a pure function with `orchestrator-types` I=0.0. If `handle()` takes `&TeamTopology`, it must perform O(N) graph walks on each call. The pre-built map (`WalkConfig` or `HashMap<NodeId, GateConfig>`) pre-computes this once at dispatch. The DDD principle is not violated: `WalkConfig` is DERIVED from `TeamTopology` at dispatch time (Conformist derivation), not a parallel independent description. The chain is: topology → `WalkConfig` → `handle()`. The ACL translator (`build_phase_gates`) dies; a simpler derived-at-dispatch builder takes its place.

**The critical DDD difference** between `PhaseGates` (the old bridge) and `WalkConfig` (the new derived map):

- `PhaseGates`: two named fields, hardcodes two phases, requires mapping role-kind prefixes to phase slots. Changes when EITHER the topology OR the phase enum changes. Split-brain.
- `WalkConfig` / `HashMap<NodeId, GateConfig>`: directly indexes topology nodes, no hardcoded phase count, no role-name-to-phase mapping. Changes only when topology schema changes. Single source of truth.

This is NOT an ACL translator. It is a topology-derived index, the Conformist pattern implemented correctly. I accept this.

**One constraint:** the `WalkConfig` builder function's name must not reintroduce "phase" semantics. `build_gate_map(team: &TeamTopology) -> HashMap<NodeId, GateConfig>` per solid-architect, or `WalkConfig::from_topology(team: &TeamTopology) -> WalkConfig`. The name `build_phase_gates` is deleted and must not have a spiritual successor.

### C6 — Outbox persistence: UPDATE — in-scope but scoped to reattach requirement

**Updating R1 position (I didn't take one). Partially aligning with solid, not fully.**

Solid argues `agentry:brief:{id}:outbox` must be persisted to Redis for pure projection to be true. Clean-arch argues it is not needed because the trace stream already carries everything.

My DDD analysis: the inter-role outbox (`all_messages` in `daemon.rs:556`) is a **routing artifact** — it is the choreography state for which roles received which messages. In a Conformist model, this state should be derivable from the topology graph walk over the trace stream. If the trace stream records "role X emitted event Y," and the topology declares "X → Z edge," then the daemon can deterministically re-derive "Z should have received Y" on restart.

**Position:** The outbox is derivable from `(trace, topology)` — it does NOT need a separate Redis key if the trace stream is authoritative (which the prior council established it is). Solid's concern is real but the solution is not a new Redis key — it is ensuring the trace stream's events carry enough information to re-derive the routing. If `RoleDone { node_id, verdict, ... }` events are written to the trace stream, the daemon can re-derive the full outbox state on restart by replaying the trace.

The one case where this may not hold: `permit_overrides` carried on edges — whether a specific role received narrowed permit overrides from an upstream role. This IS derivable from the trace if permit-override events are emitted to the trace stream when applied. If they are not currently emitted, this is a trace-completeness gap that should be fixed separately.

**Final position:** outbox persistence as a separate Redis key is NOT required IF (a) the trace stream is complete for all role-output events, AND (b) permit-override application events are written to the trace. Solid's N5 is in-scope as a requirement but the mechanism should be "emit override events to trace" not "persist outbox to Redis." CONTESTED with solid-architect.

---

## New non-negotiables surfaced by reading other lenses' R1

**NN1 — `role_kind()` deletion must be explicit in the migration inventory.**

Rust-systems surfaced this (`lifecycle.rs:279–297`). `role_kind()` maps role-name prefixes to static kind labels and is used in `build_phase_gates`. My R1 archaeology listed `build_phase_gates` for deletion but missed that `role_kind()` is the companion function that must also die. After #397, role classification moves to topology node metadata. `role_kind()` as a FSM routing primitive becomes obsolete. It may survive as a narrow display helper but must not be called in any lifecycle-routing path.

**Ban rule addition:** `role_kind()` may not be called in `lifecycle_driver.rs`, `daemon.rs`, or `daemon_resume.rs` after #397. Only in display/translation code if retained at all.

**NN2 — Topology node must declare reattach class (`NodeClass`) — surfaced by solid and endorsed.**

Solid's `NodeClass { ContainerBound, OperatorGated }` resolves the `daemon_resume.rs` match arm problem cleanly. The `AwaitingCaptainDecision` arm's "always reattach" vs `Authoring` arm's "container-alive check" is currently hardcoded. Under the topology-driven model, the node's class tells the reattach logic which policy to apply. This is DDD-correct: the topology is the Published Language that describes how each node behaves, including how to reattach after a restart.

**NN3 — cfdb ban rules are mandatory in-epic deliverables, not follow-ups.**

Business-domain's N6 aligns with `feedback_no_tech_debt_for_speed`. Three ban rules are non-negotiable:
1. No string literal matching legacy phase names outside the topology JSON parser.
2. `BriefState` enum has exactly the canonical set of variants.
3. `RunData` variant names do not map to phase names.

My R1 had proposed these — now confirmed across three other lenses. Agreed.

**NN4 — `post_coder_shipped` private helper must be deleted, not merely refactored.**

Clean-arch surfaced this implicitly (Bridge 2). The function at `lifecycle.rs:645–679` hardcodes the verifying→reviewing evaluation order. After #397, post-coder routing is a topology DAG walk from the coder node's outgoing edges. The private helper's logic becomes a special case of the general edge-traversal algorithm. Deleting it (not wrapping it) enforces this: if it survives, future briefs will be written against it, and the two-phase ordering will re-accumulate.

---

## Convergence map

Items R1 showed as contested but R2 reveals are actually agreed across all five lenses:

| Item | Agreed position | Notes |
|---|---|---|
| Bundle #397+#487/#493 | Yes — one bounded-context concern | All five lenses confirmed |
| Hard cutover (Q3a) | Yes — no parallel-run, no per-brief opt-in | All five lenses confirmed |
| `PhaseGates` deleted | Yes — same PR as `Walking` introduction | All five lenses confirmed |
| `build_phase_gates` deleted | Yes — replaced by topology-derived index builder | All five lenses confirmed |
| `daemon_resume` match collapses to `Walking` | Yes — #487/#493 subsumed mechanically | All five lenses confirmed |
| `NodeId` is a String newtype, not an enum | Yes — SOLID N1, rust-systems explicit position | All five lenses confirmed |
| cfdb ban rules are in-epic mandatory | Yes — business-domain N6, SOLID N7, my NN3 | All five lenses confirmed |
| `handle()` remains a pure function | Yes — I=0.0 constraint | All five lenses confirmed |
| Slice (c) (intermediate Verifying+node_id) is SKIPPED | Yes | Rust-systems explicit, others implicit |
| Topology version is pinned per brief | Yes — aggregate integrity rule | All five lenses confirmed |
| `BriefEvent` infrastructure/operator variants unchanged | Yes | Rust-systems, DDD, clean-arch aligned |

Items still contested going into synthesis:

| Item | Contestants | DDD position |
|---|---|---|
| Q4 mechanism (topology node vs universal events) | clean-arch (universal) vs DDD+solid+business-domain+rust-systems (topology node) | Q4a, with optional node |
| Outbox persistence scope | solid (separate Redis key) vs DDD+clean-arch (trace stream completeness) | Trace stream suffices IF complete |
| `CoderDisagreed` / `CoderDoneNoOp` as named variants | rust-systems (generalize into RoleDone) vs DDD (keep as named behavioral discriminants) | Keep named — routing semantics are not just verdicts |
