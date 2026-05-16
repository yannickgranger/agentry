# Solid-architect — round 2

**Council:** v2-finale-fsm-collapse
**Lens author:** solid-architect
**Date:** 2026-05-10

---

## Updated positions on contested items

### C1 — RunData shape

**Confirmed with business-domain's naming guard added.**

My R1 proposed typed enum with method-accessor ISP guard. Business-domain N1
adds the precise naming rule: variant names must be DATA-CLASS-typed, not
NODE-NAME-typed. `RunData::Pr { pr_number, head_sha }` is acceptable (names the
class of data). `RunData::Shipping { pr_number, head_sha }` is not (names a
methodology phase). Rust-systems' shape (`None`, `Coder`, `PrTracking`,
`CaptainDecision`, `Extension`) satisfies the rule — none of those names are
phase names.

My N-SOLID-4 (method-accessor guard) strengthens the business-domain rule:
even if a variant has an acceptable name, callers outside the `RunData` impl
must not exhaustively match on it. The combination gives two fences: (1) no
phase names in variant names, (2) no exhaustive match propagation. Both are
cfdb-encodable.

### C2 — AwaitingCaptainDecision

**Split verdict: Q4a (topology node) for new briefs, but DDD's `node_id` carry
is correct regardless.**

My R1 proposed Q4a with `NodeClass::OperatorGated`. DDD proposed Q4c (process
wait state) carrying `node_id`. Clean-arch proposed universal events (no state
variant). Business-domain also proposed Q4a but with explicit topology node.

The SRP argument for Q4a (my R1) is:
- Q4c perpetuates the pattern of special-casing state variants. Every new
  operator-gate type adds another arm to `daemon_resume`.
- Q4a makes the reattach logic uniform: `node_class == "operator_gated"` →
  always reattach. No per-variant dispatch.
- The `CaptainAccepted`/`CaptainRejected` events survive as typed `BriefEvent`
  variants; the state variant is the bridge (B-9 in my R1).

However, DDD's point that `AwaitingCaptainDecision` needs to carry `node_id`
is architecturally correct REGARDLESS of Q4a vs Q4c. If the variant survives
(Q4c), it must carry `node_id` so the resume path knows where to continue. If
it becomes a topology node (Q4a), the `Walking { node_id }` carries the position
naturally. Either way: the position must be persisted.

**Held: Q4a is the cleaner long-term design.** SRP: "execute topology walk" and
"operator-gated synchronization" are not two responsibilities — they are two
node classes within the same topology walk. Operator-gated nodes are nodes;
the walker handles them with a `node_class` check. This eliminates the special
case in `daemon_resume` permanently.

**But concede to synthesis:** if the captain decides Q4c (with `node_id` carry)
is the right call for migration continuity, my SRP argument does not block it.
The implementation difference is one match arm in `daemon_resume` vs none.

### C3 — Authoring variant survival

**Concede to rust-systems: `Authoring` may survive as a named variant.**

My R1 said reattach should be keyed by `NodeClass` from topology. Rust-systems
argues `Authoring.agent_id` is load-bearing for container-alive check and that
collapsing it into `Walking { node_id: "coder-node", run_data: RunData::Coder {
agent_id } }` makes `daemon_resume` destructure `Walking` plus `RunData` to find
`agent_id` — fragile.

The CCP analysis: `Authoring` has a different reattach class (container-alive
check) that IS deterministically expressible from the topology if the coder node
carries `node_class: "container_bound"`. So `Authoring` IS collapsible into
`Walking` without losing semantic precision.

**But the migration cost is real.** Rust-systems' `Authoring` survival preserves
one named variant that is operationally meaningful (it is the only state where a
container is alive and checkable). The compile-time safety from the named variant
(`daemon_resume` explicitly handles the container check) outweighs the purity
argument.

Revised position: `Authoring` survival is acceptable if the topology node for
the coder carries an explicit `node_class: "container_bound"` attribute. This
way the reattach logic can eventually be unified without a named-variant match —
the `node_class` is the hook. The named variant is a transitional concession, not
a permanent decision.

**If `Authoring` survives, the cfdb ban rule for `BriefState` variants must be
revised to: `{Submitted, Authoring, Walking, Shipped, Failed}`** — not the
strict 3-variant shape I proposed in my R1.

### C4 — BriefEvent generalization

**Partial concede to DDD, not full concede to rust-systems.**

Rust-systems proposes generalizing the four role-Done variants to a single
`RoleDone { node_id, verdict, findings, run_data }`. DDD holds all four variants
as Published Language because the trace stream is consumed by dashboard and
operator tooling.

My NodeClass design implies generalization at the reattach level (the reattach
logic reads `node_class`, not event variant names). But the event variants live
in `BriefEvent`, not in reattach logic.

The ISP argument for generalization: `translate_trace_entry` today has four
role-Done dispatch arms (`CoderDone`, `AcVerifierDone`, `ReviewerDone`,
`ShipperDone`). Adding a new role family requires a new arm. Under
`RoleDone { node_id }`, the translator emits one event type and the walker
dispatches by `node_id`. OCP is preserved.

The Published Language argument for keeping them: the trace stream is a
durable log. Operators grep for `"kind":"coder_done"` in trace records today.
Migrating to `"kind":"role_done"` breaks existing tooling.

**Compromise position:** keep the four typed Done variants in `BriefEvent` for
the trace stream (Published Language preserved). The walker internally maps
`node_id` to role-class for dispatching — but the FSM's event type surface
remains stable. This is the ISP seam: the translator is the boundary where
`role_by_agent[agent_id] → node_class` dispatches to the right `BriefEvent`
variant. The variant names remain; the translator's dispatch table is what
changes (from `role_kind()` prefix match to `WalkConfig.node_configs[node_id]`
lookup).

**Not contested with rust-systems on the translator change** (threading
`WalkConfig` into `RedisEventSource`) — that is correct and necessary.

### C5 — `handle()` signature: current node's GateConfig vs full WalkConfig vs TeamTopology

**Hold N2 against DDD; align with rust-systems on WalkConfig.**

DDD proposes `handle(state, event, &TeamTopology)` directly. My N2 proposes
current node's `GateConfig` only. Rust-systems proposes `WalkConfig`
(pre-computed adjacency + per-node configs).

The performance argument against `&TeamTopology` is concrete: `handle()` is
called per-event per-brief. Threading the full `TeamTopology` means O(N) edge
scans inside a pure function. Pre-computing `WalkConfig` at dispatch time
(once per brief) gives O(1) per-node lookup inside `handle()`.

The ISP argument remains: `handle()` called for a `Walking { node_id: shipper }
+ ShipperDone` event should not be compiled against the full verifier and
reviewer gate configs. `WalkConfig` is the correct level of abstraction — it
carries exactly what the walker needs, keyed by `NodeId`, pre-derived from
topology.

**Revised N2: `handle()` takes `&WalkConfig`, not `GateConfig` for the current
node only.** The `WalkConfig` is the minimum necessary topology-derived context
for the DAG walk. It is pre-computed by the rust-systems-proposed
`build_walk_config(team)` (successor to `build_phase_gates`) and threaded as
`Arc<WalkConfig>` through `projector_task`. This is the exact pattern 396b-2
established — precomputed once, cached, threaded.

---

## C6 deep dive — Outbox persistence: WITHDRAW N-SOLID-6

### The question

My R1 N-SOLID-6 claimed: `all_messages: Vec<RoutedMessage>` in `daemon.rs::handle_brief` is
NOT derivable from the trace alone and requires a separate Redis key
(`agentry:brief:{id}:outbox`) to enable pure-projection reattach.

Clean-arch N5 said the opposite: delete the in-process state, not persist it;
derive from `(Walking.evidence + topology.message_graph)` on every loop.

Rust-systems said: the `role_by_agent` memo is reconstructed from trace replay;
in-process state is scaffolding for the orchestrator task, reconstructable at
restart.

### The evidence

Reading `spawner.rs:455-461`:

```rust
if let EventKind::Message { to, payload } = &ev.kind {
    outbox.push(RoutedMessage { from, to, payload, at });
}
redis_io::append_trace(conn, &brief.id, agent_id, &ev).await?;
```

`EventKind::Message` events are written to the trace stream before being added
to the in-process `all_messages` Vec. The outbox is already in the trace — it is
not held only in process memory.

Therefore:
- **Who said what to whom:** derivable by scanning the trace for
  `EventKind::Message` events, filtering by `message_graph.edges` to identify
  which messages route to which downstream roles.
- **Content:** fully present in the trace payload.
- **`overrides_for`:** derived from `EventKind::Message` events whose edge has
  `permit_overrides_from` set — this is deterministic from (messages in trace +
  edge metadata).
- **`all_messages` reconstruction:** replay `EventKind::Message` events from
  trace, re-apply the same edge-routing logic as `daemon.rs:682-708`. Pure
  function of (trace + topology).

**The trace replay IS sufficient. N-SOLID-6 is withdrawn.**

### Why clean-arch N5 is correct

Clean-arch N5 says: delete the in-process shadow; derive from
`(BriefState::Walking.evidence + topology.message_graph)`. This is correct
because:

1. `all_messages` is redundant with the trace — the trace carries every
   `EventKind::Message` record durably.
2. The reconstruct-at-restart operation is O(trace length), which at
   agentry-self-host-v0 scale (8 roles, ~50 events per brief) is microseconds.
3. At 1000 concurrent briefs: 1000 × O(50) = 50,000 event replays at boot.
   Still sub-second. Not a scaling concern at agentry's current and projected
   throughput.

### The scalar correctness argument my R1 missed

My R1 was wrong for a simpler reason than I realized: `all_messages` is not
state that MUST be persisted for correctness because the downstream roles do not
`XREAD` from a Redis channel that carries those messages — they receive them as
`TeamContext.messages` when the daemon SPAWNS them. If the daemon is restarted
before spawning a downstream role, it reconstitutes `all_messages` from the
trace and spawns the downstream role with the correct `TeamContext`. The
messages are NEVER in-flight between two persistent stores — they are
reconstituted from the trace at spawn time. No Redis key is needed.

**Final position on C6: WITHDRAW N-SOLID-6.** The pure-projection claim is
correct. The `all_messages` Vec is a performance cache over the trace stream,
not load-bearing state. Clean-arch N5 stands. Delete the in-process shadow;
derive from trace when needed.

### One caveat: `finalize_shipped_team` chain-trigger case

`daemon.rs:830` calls `finalize_shipped_team(conn, brief, workspace, &all_messages)`
to collect chain-trigger brief paths that may live inside the workspace
directory. The `all_messages` argument is used at `daemon.rs:846` to find
`next_brief_refs` via `collect_chain_paths`.

This is a one-time post-shipping operation, not a per-event loop. It runs
after the terminal state is reached, before workspace teardown. Under the
topology-driven model, chain-trigger brief paths are still discoverable from
the trace's `Message` events at terminal time — the same O(trace) replay,
done once. No architectural issue.

---

## New non-negotiables surfaced by reading other lenses' R1

### N-SOLID-8 — RunData variant names must not be phase names (from business-domain N1)

Adding the naming rule as a hard non-negotiable: any `RunData` variant whose
name matches a methodology phase name (`Verifying`, `Reviewing`, `Shipping`,
`Watching`, `Authoring`, `AwaitingCaptainDecision`, etc.) is rejected. Variant
names must be data-class typed: `None`, `Coder`, `PrTracking`, `OperatorDecision`,
`Extension`. This is cfdb-encodable as a ban rule and must ship in the same epic
(per business-domain N6 and `feedback_no_tech_debt_for_speed`).

### N-SOLID-9 — Walking.node_id resolves against the brief's PINNED topology version (from DDD)

DDD's aggregate integrity rule is correct and must be a non-negotiable:
`Walking.node_id` resolves exclusively against the `(team_name, version)` named
in the original `Brief` record. The daemon always reads `agentry:team:{name}:v{version}`
with the pinned version in per-brief execution paths. Topology upgrades do not
affect in-flight briefs.

This is expressible as a cfdb ban rule: `fetch_team` calls inside
`lifecycle_driver.rs` and `daemon_resume.rs` must use the brief's pinned
topology version, not a hardcoded version or "latest." Ships in the same epic.

### N-SOLID-10 — `build_walk_config` is the sole construction site (from rust-systems N6)

The successor to `build_phase_gates` (call it `build_walk_config`) lives in
`orchestrator-runtime/src/lifecycle_driver.rs` as a single `pub fn`. No other
file constructs a `WalkConfig`. The cfdb ban rule (rust-systems proposed ban
rule 3) enforces this. Endorsed.

---

## Convergence map

| Item | My R1 | Other lenses | R2 position |
|---|---|---|---|
| C6 outbox persistence | N-SOLID-6: REQUIRE Redis key | clean-arch N5: DELETE; rust-systems: trace sufficient | **WITHDRAWN.** Trace is sufficient. Clean-arch N5 correct. |
| C1 RunData | Typed enum, method-accessor guard | rust-systems: typed; ddd: serde_json::Value; biz-domain: typed, data-class names | **Held.** Typed enum + data-class naming rule (N-SOLID-8 added). |
| C2 AwaitingCaptainDecision | Q4a (topology node) | ddd: Q4c (carries node_id); clean-arch: universal events; biz-domain: Q4a | **Held Q4a.** DDD's node_id carry is correct regardless. Not blocking synthesis on Q4c if captain decides. |
| C3 Authoring survival | Collapse into Walking | rust-systems: keep named variant | **Partial concede.** Authoring survival acceptable if coder topology node carries node_class: "container_bound". Not a permanent design decision. |
| C4 BriefEvent generalization | NodeClass implies generalization | rust-systems: generalize RoleDone; ddd: keep Published Language | **Compromise.** Keep typed Done variants in BriefEvent. Translator dispatch changes from role_kind() prefix to WalkConfig node_class lookup. Published Language preserved. |
| C5 handle() signature | Current node's GateConfig | rust-systems: WalkConfig; ddd: full TeamTopology | **Revised to WalkConfig.** ISP maintained; performance argument correct. N2 updated. |
| Bridge inventory | B-1 through B-10 | All lenses confirm bridges; ddd adds dashboard/CLI display arms (B-10a) | **Confirmed.** |
| CCP analysis | Post-migration: single change driver per layer | All lenses confirm | **Confirmed.** |
| SRP on reattach | Post-migration: reattach = topology walk | All lenses confirm | **Confirmed.** |
| Bundling thesis | Correct from SRP | All lenses confirm | **Confirmed.** |
| Q3 migration | Hard cutover | All lenses: Q3a | **Confirmed.** |

### Items I contest from other lenses

**DDD N4 (`handle(state, event, &TeamTopology)`):** Rejected in favor of
`WalkConfig`. Full topology in a pure function is an O(N) performance cost
paid per-event. Pre-computed `WalkConfig` is the established pattern (396b-2).
DDD's motivation (conformist relationship with BC-1) is preserved — `WalkConfig`
is derived from `TeamTopology` by the runtime before the call. The pure function
sees topology-derived data, not topology directly.

**DDD N5 (`run_data: serde_json::Value`):** Rejected. A `serde_json::Error`
path inside the pure `handle()` function violates the pure-function invariant
that every lens agrees is non-negotiable (N1 in clean-arch, N1 in rust-systems).
Typed `RunData` with an `Extension` escape hatch (rust-systems' shape) is the
correct resolution.

**Rust-systems: delete `BriefEvent` role-specific Done variants for `RoleDone`:**
Opposed (see C4 above). Published Language is the right fence for the trace
stream. The cost of keeping four typed Done variants is one match arm per
variant in `translate_trace_entry`; the cost of migrating the trace stream's
Published Language is breaking all existing operator tooling that greps for
`coder_done`, `ac_verifier_done`, etc.
