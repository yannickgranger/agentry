# Clean-arch — round 1

**Council:** v2-finale-fsm-collapse
**Lens:** clean-arch (hexagonal layering, dependency direction, port purity, screaming architecture)
**Date:** 2026-05-10
**Revision:** reframed to migration archaeology per operator instruction — destination is documented; job is to map the gap

---

## Archaeology

### Migration lineage: what has landed, where it stopped

The migration toward a topology-driven FSM was staged. Reading the spec and code together reveals a clear sequence with a hard stop:

| Slice | What landed | Clean-arch verdict |
|-------|-------------|-------------------|
| L.1 (#246) | `BriefState` enum, `handle()` pure function, `EventSource`/`StateProjector` ports, composition root in binary | Clean. I=0.0 on `orchestrator-types` confirmed. |
| 396a | `GatePolicy`, `GateConfig`, `PhaseGates`, `Decide`, pure `decide()` function | Clean. Types in `orchestrator-types`, no infrastructure imports. |
| 396b-1 | `role_name` field on `AcVerifierDone`/`ReviewerDone` events | Clean. Domain types only. |
| 396b-2 | `received`/`expected`/`policy` on `Verifying`/`Reviewing` variants; `build_phase_gates` in `lifecycle_driver` | **Bridge visible here.** `build_phase_gates` at `lifecycle_driver.rs:431-455` maps role-name prefixes to two hardcoded phase buckets. The doc comment on that function explicitly says: *"Policy is hardcoded `AllMustPass` for both phases — Pattern 3 (#397) lifts policy to per-edge config in topology JSON."* |
| 396b-3 | `handle()` calls `decide()` for evidence-based gating | Clean. Pure function unchanged. |
| E/1 | Empty-phase auto-skip in `post_coder_shipped` and the `Verifying` arm | **Bridge visible here.** Spec line 254: *"Pattern 3 (#397) collapses the phase enum entirely; this auto-skip is the tactical bridge."* |
| F6b / 449a | `AwaitingCaptainDecision` variant, `DisagreementSummary` | Additive. Fits the phase-enum shape. DOES NOT appear in topology JSON. |
| 471b | `daemon_resume::resume_orphans` reattaches `Authoring` and `AwaitingCaptainDecision` only; all other non-terminal states fall through to `DaemonRestartedDuringExecution` | **Bridge visible here.** `daemon_resume.rs:120-128`: `_ => false` for Verifying, Reviewing, Reworking, Shipping, Watching, Extension. Doc comment names the gap: *"requires the role-chain re-spawn story which lives in a future brief (#487b)."* |
| **#397** | **Never started.** | The migration halted here. |

### The three active bridges — concrete evidence

**Bridge 1: `build_phase_gates` — hardcoded role-family-to-phase mapping**

`crates/orchestrator-runtime/src/lifecycle_driver.rs:431-455`. The function pattern-matches `role_kind` return values against `"ac-verifier"`, `"verifier"`, `"reviewer"` strings to partition roles into two named buckets (`verifying`, `reviewing`). It hardcodes `GatePolicy::AllMustPass` for both. The resulting `PhaseGates { verifying, reviewing }` struct names the two phases as struct fields.

The bridge: topology JSON carries no per-phase label or per-edge policy. `build_phase_gates` imposes a two-phase interpretation on top of the raw role graph, using role-name prefix conventions that are not declared anywhere in the topology data.

**Bridge 2: `post_coder_shipped` and empty-phase auto-skip — hardcoded ordering**

`crates/orchestrator-types/src/lifecycle.rs:645-679`. This private function hardcodes the sequential evaluation: check verifying gate first, then reviewing gate. It is called from two sites: `lifecycle.rs:414` (Authoring + CoderDone{Shipped}) and `lifecycle.rs:554` (AwaitingCaptainDecision + CaptainAccepted). The function cannot express a topology where reviewing precedes verifying, or where a third intermediate phase exists.

The spec names this directly at line 254: *"the FSM phase enum is denser than the topology DAG — without auto-skip, leaner topologies fail with DaemonError because the phase has no event source. Pattern 3 (#397) collapses the phase enum entirely; this auto-skip is the tactical bridge."*

The auto-skip logic (`decide()` on empty `received` → Pass vacuously → skip) is the workaround for the mismatch. Once #397 lands, the topology walker traverses only nodes that exist in the graph; there are no "phantom phases" to skip.

**Bridge 3: `daemon_resume.rs` per-state reattach dispatch — hardcoded state-variant switch**

`crates/orchestrator-runtime/src/daemon_resume.rs:125-128`. The `should_reattach` decision is a match on concrete `BriefState` variants:

```rust
let should_reattach = match &record.state {
    BriefState::Authoring { agent_id, .. } => container_alive(agent_id).await,
    BriefState::AwaitingCaptainDecision { .. } => true,
    _ => false,
};
```

Every other non-terminal state — `Verifying`, `Reviewing`, `Reworking`, `Shipping`, `Watching`, `Extension` — falls through to `failed_dead`. The comment at line 121-124 names the gap: reattach for those states *"requires the role-chain re-spawn story which lives in a future brief (#487b)."*

This is the operational manifestation of the FSM/topology split-brain. The reason the `_ => false` arm exists is that those states are driven by in-process role-chain state in `handle_brief` (`shipped_roles`, `reworks_used`, `overrides_for`, `all_messages` — `daemon.rs:556-570`) which is gone on restart. There is no topology-derived way to reconstruct "which roles have shipped and which should fire next" because that derivation is inside `handle_brief`'s stack frame, not in `BriefState`.

**The in-process role-chain state inventory** (what gets lost on every daemon restart):
- `shipped_roles: Vec<RoleRef>` — `daemon.rs:570`
- `reworks_used: u32` — `daemon.rs:564`
- `overrides_for: HashMap<String, PermitOverrides>` — `daemon.rs:558`
- `all_messages: Vec<RoutedMessage>` — `daemon.rs:556`

None of these are persisted to Redis. All are computed fresh by `handle_brief` on each dispatch and lost on restart. This is why #487/#493 is a symptom: the role-chain progression state that would let the daemon know "we are mid-Verifying, these two ac-verifiers have shipped, spawn the reviewers next" does not exist in any durable store.

### What the migration destination says — reading the existing markers

Three spec lines declare the destination shape explicitly; no new design is needed:

- `brief_lifecycle.md:254` — "Pattern 3 (#397) collapses the phase enum entirely; this auto-skip is the tactical bridge."
- `brief_lifecycle.md:374` — "Pattern 3 (#397) will lift this [AllMustPass hardcode] to per-edge config in topology JSON."
- `brief_lifecycle.md:385` — "Pattern 3 (#397) lifts the hardcoded `AllMustPass` policy to per-edge config in the topology JSON."
- `lifecycle_driver.rs:429` — "Pattern 3 (#397) lifts policy to per-edge config in topology JSON."

The destination is: topology JSON carries per-edge policy, the FSM state carries a `node_id` reference, the runtime walks the graph rather than matching against hardcoded phase names.

### What the migration exposes — hidden assumptions the bridges are hiding

**Assumption A: exactly two named fan-in phases.**

`PhaseGates { verifying: GateConfig, reviewing: GateConfig }` is a struct with two named fields. Every call site that passes `&PhaseGates` (the `handle()` signature at `lifecycle.rs:320`, and every test) hardcodes the assumption that a brief lifecycle has exactly two fan-in phases. `agentry-self-host-v0.json` happens to have this shape, but a topology with one fan-in phase, three fan-in phases, or zero fan-in phases cannot be expressed without changing both the struct and `handle()`.

Breaking the bridge exposes this assumption and forces every `PhaseGates` consumer to be rewritten around a `HashMap<NodeId, GateConfig>` or equivalent.

**Assumption B: role-family membership is derivable from name prefixes.**

`role_kind()` at `lifecycle.rs:279-296` maps role-name prefixes to role-family strings (`"coder-*"` → `"coder"`, `"ac-verifier-*"` → `"ac-verifier"`, etc.). This function is the bridge between the topology's full role names and the FSM's phase-bucket assignment. It is called from `build_phase_gates` and from the trace translator.

After #397, phase assignment comes from topology edge structure, not role-name prefix. `role_kind()` may still be needed for the trace translator (mapping raw role names to `BriefEvent` variants) but its role in phase-bucket assignment disappears. The function will become a narrower translator aid, not a lifecycle-routing primitive.

**Assumption C: the role chain progression is an in-process concern separate from FSM state.**

The FSM (`handle()`) and the role-chain orchestrator (`handle_brief`) are currently two concurrent tasks with no shared data structure. The FSM knows the *lifecycle position* of the brief (which named state it is in); the orchestrator knows the *execution progress* (which roles have shipped). After #397, `BriefState::Walking { node_id, evidence }` unifies these: the FSM state IS the execution progress because `node_id` identifies the topology node and `evidence` captures which roles at that node have reported.

This means `handle_brief`'s in-process state (`shipped_roles`, etc.) becomes redundant — it is a local shadow of what `Walking.evidence` will carry durably in Redis. The migration removes both the shadow (in `handle_brief`) and the bridge (in `daemon_resume`'s per-state match).

### What stays clean and must not regress

- `handle()` pure-function invariant — `lifecycle.rs:316`. Zero async, zero Redis. The new `handle()` will take a topology-derived input (successor to `PhaseGates`) that is constructed before the call. This invariant must be preserved verbatim.
- `EventSource` / `StateProjector` port traits — no infrastructure types in signatures. Already clean; must remain.
- `orchestrator-types` I=0.0 — no new runtime dependencies can be added to that crate's `Cargo.toml` regardless of what types are added to it.
- `BriefStateRecord` shape — `brief_id`, `parent_brief_id`, `composition_role`, `at` are topology-neutral and survive.
- `RetryBudget`, `Reason`, `CiState` — no phase-enum coupling; survive.

---

## Proposed spec contribution

### The three deletions that close the bridges

The migration's completion requires three deletions, each closing one bridge:

**Deletion 1: `PhaseGates` struct** (`lifecycle.rs:718-723`).
Replace with a generic `WalkerTopology` type (or equivalent — name is council-decidable) that carries a `HashMap<NodeId, GateConfig>` keyed by topology node, not by hardcoded phase name. `WalkerTopology` lives in `orchestrator-types`; it is constructed by `orchestrator-runtime`'s successor to `build_phase_gates`.

**Deletion 2: `BriefState::Verifying`, `Reviewing`, `Reworking`, `Shipping`, `Watching`, `Extension`** variants.
Replace with `BriefState::Walking { node_id: NodeId, evidence: BTreeMap<NodeId, BTreeMap<String, EventVerdict>>, run_data: RunData, retry: RetryBudget }`.
`Submitted`, `Shipped`, `Failed` survive unchanged.

**Deletion 3: in-process role-chain state in `handle_brief`** (`shipped_roles`, `reworks_used`, `overrides_for` at `daemon.rs:556-570`).
Replace with a topology graph walk driven from `BriefState::Walking.evidence`. The daemon reads the current `Walking` state from Redis and derives which roles to spawn next from `(node_id, evidence, topology.message_graph)`. The in-process shadow is deleted; the FSM state in Redis is the single source of truth.

### The layer assignment of new types

The successor to `PhaseGates` (`WalkerTopology` or equivalent):
- **Type definition:** `orchestrator-types` (same crate as `PhaseGates` today). Must carry zero Redis/tokio types.
- **Construction:** `orchestrator-runtime` (same crate as `build_phase_gates` today). Reads `TeamTopology` (from Redis) and produces `WalkerTopology`.
- **Thread-through:** `projector_task` receives it as `Arc<WalkerTopology>` (same pattern as current `Arc<PhaseGates>` at `lifecycle_driver.rs:55`).

The `NodeId` type:
- `pub struct NodeId(pub String)` in `orchestrator-types`.
- Never a Redis key fragment directly. The adapter constructs Redis keys from `BriefId`, not `NodeId`.

### The `daemon_resume` bridge collapses automatically

Once `BriefState::Walking { node_id, evidence }` is the only non-terminal state (besides `Submitted` and `AwaitingCaptainDecision` or its successor), `daemon_resume.rs:125-128` becomes:

```rust
let should_reattach = !matches!(record.state, BriefState::Shipped | BriefState::Failed { .. });
```

Every non-terminal brief reattaches identically: read `Walking.node_id` and `Walking.evidence` from state, read topology, derive which roles to spawn. No per-variant dispatch. The `_ => false` arm and the "future brief (#487b)" comment disappear. This is how #487/#493 is subsumed — the reattach code becomes a two-line topology walk, not a per-state switch.

---

## Non-negotiables

**N1 — `handle()` pure-function invariant must survive the migration.**

The successor function signature must compile in `orchestrator-types` with no new runtime dependencies added to that crate's `Cargo.toml`. The mechanism: the topology-derived input (`WalkerTopology` or equivalent) is constructed by the runtime before the FSM call, not inside it. If completing the migration requires `handle()` to read a Redis key or call an async function, the approach is wrong.

**N2 — `PhaseGates` must be deleted, not shadowed.**

The struct at `lifecycle.rs:718-723` must be removed in the same slice that introduces its successor. A deprecated alias or re-export creates two topology-interpretation types in `orchestrator-types`. The migration leaves one: whatever the council names the successor. **CONTESTED**: rust-systems may prefer a multi-slice deprecated-but-present approach. The clean-arch counter is that a zombie `PhaseGates` alongside a new `WalkerTopology` violates the single-responsibility principle for `orchestrator-types` — it has two answers to "how does the FSM know which roles to wait for?"

**N3 — `build_phase_gates` is deleted alongside `PhaseGates`.**

The function at `lifecycle_driver.rs:431-455` is the bridge's construction site. Its deletion forces all callers to use the topology-graph-derived successor. The successor function lives in `orchestrator-runtime` at the same call sites in `daemon.rs:394` and `daemon_resume.rs:233`.

**N4 — The `_ => false` arm in `daemon_resume` is deleted, not extended.**

`daemon_resume.rs:128`. Adding reattach cases to this match one variant at a time (as 471a added `Authoring`, 487a added `AwaitingCaptainDecision`) is the per-state accumulation pattern that #397 exists to eliminate. The correct fix is not "add Verifying, Reviewing, etc. as cases" but "delete the match entirely and reattach all non-terminal states uniformly."

**N5 — In-process role-chain state in `handle_brief` is deleted, not persisted.**

The correct response to `shipped_roles`/`reworks_used` being ephemeral is not to serialize them to Redis as a new key. It is to derive the equivalent information from `BriefState::Walking.evidence` on every loop iteration. Adding a `agentry:brief:{id}:role_chain` Redis key to back up the in-process state would reproduce the split-brain at a lower level (FSM state vs. role-chain state as two parallel authorities).

---

## Q1-Q4 positions — archaeology-grounded

**Q1 — Typed `RunData` enum: CONFIRMED by migration's original intent.**

The existing phase-variant payloads (`Shipping { pr_number, head_sha }`, `Watching { pr_number, head_sha }`) are already typed. The migration carries them forward as `RunData::PrTracking { pr_number, head_sha }`. Using `serde_json::Value` here would introduce a deserialization error path inside `handle()`, which violates N1 (pure function). The typed enum is the only option consistent with the existing design. No new design decision required.

**Q2 — Pure projection (no in-process state): CONFIRMED by bridge deletion N5.**

Once the in-process role-chain state is deleted, the daemon derives role-spawn decisions from `(Walking.evidence, topology.message_graph)` on every loop iteration. This is pure projection: the inputs are `BriefState` (from Redis) and `TeamTopology` (from Redis). No separately-stored in-process state. #487/#493 is subsumed automatically.

**Q3 — Hard cutover (Q3a): CONFIRMED by prior council precedent (L.4).**

The prior lifecycle council chose hard cutover (drain in-flight, swap, verify) for the same reason: a parallel-run bridge layer would need to understand both FSM shapes, which creates a third artifact describing the lifecycle. The migration's destination eliminates bridge layers; adding a parallel-run bridge for the cutover itself is contradictory. The acceptable cost (lost in-flight work during the cutover window) is operator-known.

**Q4 — `AwaitingCaptainDecision` as a topology node (Q4a) with universal events.**

The `AwaitingCaptainDecision` variant was added AFTER the migration's planned endpoint. It fits the phase-enum shape (hence it was expressed as a variant) but it does not appear in `agentry-self-host-v0.json`. From the clean-arch perspective: if it is a platform primitive (captain intervention is always available), then `CaptainAccepted`/`CaptainRejected` should be universal `BriefEvent` variants handled by the universal-aborts arm of `handle()` — no topology node required, no `AwaitingCaptainDecision` variant. If it is topology-specific (only teams that declare a captain-decision node support it), it is a topology node (Q4a). The cleaner option architecturally is the universal-events approach: it eliminates the `AwaitingCaptainDecision` state variant entirely while preserving the captain-decision flow, keeping `BriefState` to its three-variant destination (`Walking`, `Shipped`, `Failed`). **CONTESTED**: business-domain lens may have a view on whether captain intervention is a platform-level or topology-level concept.

---

## Bundling thesis: confirmed with sharper reasoning

The three issues are one migration, not three problems:

- **#397** closes bridges 1 and 2 (phase enum → topology walker)
- **#487/#493** exposes bridge 3 (in-process role-chain state) as a consequence of bridge 1+2 not being closed yet
- **Bridge 3** closes automatically when bridge 1+2 close (`daemon_resume` becomes a two-line topology walk)

Doing #487/#493 before #397 would mean persisting the in-process role-chain state to Redis (a new key, a new split-brain) to enable reattach for Verifying/Reviewing/etc. That work is immediately obsoleted by #397 and would need to be deleted when #397 lands. The bundling prevents that wasted effort.
