# Solid-architect — round 1

**Council:** v2-finale-fsm-collapse
**Issues:** #397 + #487/#493 (bundled)
**Lens author:** solid-architect
**Date:** 2026-05-10
**Mode:** migration archaeology — #397 is a stopped migration, not a new design

---

## Archaeology

### Migration history reconstruction

The migration toward topology-driven lifecycle has proceeded in
documented slices. Each slice moved one thing from "hardcoded in Rust"
to "derived from topology data." The migration stopped mid-way.

| Slice | What it moved | Status |
|---|---|---|
| L.1 | `BriefState` enum, `handle()`, `BriefEvent`, `RetryBudget` — pure types in `orchestrator-types` | Shipped |
| 396a | `GatePolicy`, `GateConfig`, `PhaseGates`, `decide()` — topology gate types landed additively | Shipped |
| 396b-1 | `role_name` field on `AcVerifierDone`/`ReviewerDone` — multiset key prerequisite | Shipped |
| 396b-2 | `received`/`expected`/`policy` evidence shape on `Verifying`/`Reviewing`; `build_phase_gates` bridge | Shipped |
| 396b-3 | Evidence-based gating via `decide()` — serial first-event arms replaced | Shipped |
| E/1 | Empty-phase auto-skip — `decide()` vacuous Pass on empty `expected_roles` | Shipped |
| **#397** | **Delete phase enum; `Walking { node_id }`; policy from topology JSON per-edge** | **STOPPED** |

Every "Pattern 3 (#397) will fix this" comment in the code is a
**migration marker** — a known debt left in place because the next
slice hasn't landed yet.

### Bridge inventory — complete static scan

The following are the tactical bridges that exist solely because the
migration stopped at E/1. Each is a rework target for #397.

**Bridge B-1: `build_phase_gates` — the primary bridge**
- File: `crates/orchestrator-runtime/src/lifecycle_driver.rs:431-455`
- Comment at line 428-429: "Policy is hardcoded `AllMustPass` for both
  phases — Pattern 3 (#397) lifts policy to per-edge config in topology
  JSON."
- What it does: translates topology role names into `PhaseGates` with
  two hardcoded fields (`verifying`, `reviewing`) and hardcoded
  `AllMustPass` policy.
- SOLID violation: two change drivers (topology role-name conventions
  change → must update; phase enum gains a new phase → must update).
  Pure CCP violation: a function that must change whenever EITHER of
  two independent domains changes belongs to neither.
- Rework target: replaced by reading gate config directly from topology
  JSON per-node. `build_phase_gates` disappears entirely.

**Bridge B-2: `PhaseGates` struct — hardcoded phase vocabulary**
- File: `crates/orchestrator-types/src/lifecycle.rs:719-723`
- What it does: names exactly two phases (`verifying`, `reviewing`) as
  struct fields. Any topology with a different phase count (zero
  verifiers, three review stages) needs `PhaseGates` to match.
- SOLID violation: ISP — callers in `Watching` state are compiled
  against a struct describing two phases they have no relation to.
  OCP — adding a third fan-in phase requires a new struct field and
  all call sites.
- Rework target: replaced by `HashMap<NodeId, GateConfig>` keyed by
  topology node id. `PhaseGates` deleted.
- Call sites: `lifecycle_driver.rs:55` (projector_task parameter),
  `lifecycle_driver.rs:77` (handle call), `lifecycle_driver.rs:433`
  (build_phase_gates return type), `daemon_resume.rs:233` (reattach
  path), `daemon.rs:394` (dispatch path).

**Bridge B-3: `AllMustPass` hardcoded at both build and test sites**
- Files: `lifecycle_driver.rs:445-454` (production), every
  `tests/lifecycle.rs` test helper that constructs `PhaseGates` with
  `GatePolicy::AllMustPass` (30+ call sites in tests alone).
- What it does: topology JSON (`agentry-self-host-v0.json`) has
  `max_retries: 2` but no gate policy field. The runtime fills in
  `AllMustPass` without reading any topology data.
- SOLID violation: OCP — a topology that needs `Majority { threshold_pct:
  67 }` for verifiers cannot express this without changing Rust code.
- Rework target: gate policy read from topology JSON per-node fan-in
  edge. Tests that hard-construct `AllMustPass` gates become
  topology-derived.

**Bridge B-4: `role_kind()` — role-name-to-phase-assignment hardcoding**
- File: `crates/orchestrator-types/src/lifecycle.rs:279-297`
- What it does: maps role name prefixes (`"ac-verifier-"`,
  `"reviewer-"`, `"coder-"`, etc.) to short kind strings. Used by
  `build_phase_gates` to assign roles to `verifying` or `reviewing`
  buckets.
- SOLID violation: OCP — a new role family with a different prefix
  requires a new arm in this function AND a new assignment rule in
  `build_phase_gates`. Two touch points.
- Note: `role_kind()` has a dual use — it is also used in
  `lifecycle_ports.rs:101,133` for event translation (mapping Done
  events to `BriefEvent` variants). The event-translation use survives
  the migration (the translator still needs to know what kind of role
  emitted a Done). Only the phase-assignment use in `build_phase_gates`
  is a bridge; the event-translation use is permanent.
- Rework target (partial): the phase-assignment use disappears when
  `build_phase_gates` disappears. The event-translation use remains but
  is not a bridge — it is the correct seam between the topology's
  role-name vocabulary and the FSM's event types.

**Bridge B-5: empty-phase auto-skip in `handle()` — E/1 tactical bridge**
- File: `crates/orchestrator-types/src/lifecycle.rs:457-477`, 640-679
- Comment in spec at line 254: "Pattern 3 (#397) collapses the phase
  enum entirely; this auto-skip is the tactical bridge."
- What it does: when a phase's `expected_roles` is empty, `decide()`
  returns `Pass` vacuously and the FSM skips straight to the next
  phase. This compensates for leaner topologies that don't use all
  phases the enum declares.
- SOLID violation: the spec names this explicitly as a bridge. Its
  existence IS the proof that the phase enum is denser than any given
  topology — the runtime must compensate at execution time for states
  the topology leaves empty.
- Rework target: after collapse to `Walking { node_id }`, skipping a
  phase is structural — the topology DAG simply has no such node. A
  topology with no verifier phase has no `"verifying"` node; the walker
  never enters it. The auto-skip function disappears.

**Bridge B-6: `post_coder_shipped()` helper — double phase-skip chaining**
- File: `crates/orchestrator-types/src/lifecycle.rs:645-679`
- What it does: chains the auto-skip logic for BOTH phases after a
  coder ships, calling `decide()` twice in sequence to resolve whether
  to enter Verifying, skip to Reviewing, or skip straight to Shipping.
  Shared by `Authoring + CoderDone{Shipped}` and `AwaitingCaptainDecision
  + CaptainAccepted` arms.
- SOLID violation: this function exists because the phase enum is fixed
  and the runtime must eagerly determine which phase to enter. In the
  topology-driven model the walker reads the next node from the DAG
  without pre-computing a chain.
- Rework target: replaced by "find next ready node in topology DAG"
  which is the generic walker step. `post_coder_shipped` disappears.

**Bridge B-7: synthetic `step-N` cursor — not a real trace-stream ID**
- File: `crates/orchestrator-runtime/src/lifecycle_driver.rs:45-49, 76`
- Comment: "L.3b will replace it with the real trace-stream entry id
  once the L.2 adapter exposes its internal cursor."
- What it does: writes `"step-{N}"` as the projector cursor to Redis
  instead of the actual Redis stream ID from the trace stream. The
  cursor key (`agentry:brief:{id}:state_projector_cursor`) is therefore
  not a valid XREAD starting point — it cannot be fed back to XREAD
  directly for crash-recovery replay.
- SOLID violation: SRP — the projector's cursor should represent a
  position in the trace stream, not an internal step counter. The
  `state_projector_cursor` key documents a lie: it claims to be a
  stream cursor but is a synthetic counter. Crash recovery replays from
  `0-0` (spec line 492-495) not from this cursor, making the cursor
  unused for its documented purpose.
- Rework target: the projector passes the real stream entry ID from the
  trace `XREAD` response as the cursor. This unlocks per-brief
  point-in-time replay for reattach (instead of always replaying from
  `0-0`).

**Bridge B-8: `Shipping { pr_number: 0, head_sha: String::new() }` stubs**
- Files: `lifecycle.rs:467-468, 519-520, 660-661` (FSM transitions);
  `lifecycle_ports.rs:169-170` (shipper role Done translation)
- What it does: the `Shipping` state carries `pr_number` and `head_sha`
  but those values are only known when the shipper emits them. The
  transitions into `Shipping` use zero/empty stubs; the real values are
  sealed when `ShipperDone` arrives and the FSM transitions to
  `Watching`. The shipper's Done translator also uses stubs because
  the PR number/SHA ride on the shipper's outbox message, not the Done
  event.
- SOLID violation: the `Shipping` variant carries fields it cannot
  populate at entry time. This is a side-effect of the phase enum
  pre-declaring all fields — the walker has to carry empty values
  until they become known.
- Rework target: in the topology-driven model, `run_data` for the
  shipper node is populated when the shipper's role-data message
  arrives. The FSM does not need to carry stubs from phase-entry time.

**Bridge B-9: `AwaitingCaptainDecision` as FSM state variant — new debt**
- File: `lifecycle.rs:162-165`
- What it does: adds a ninth non-terminal `BriefState` variant for a
  domain event that is semantically an operator-gated synchronization
  barrier. The FSM match arms for this state (`lifecycle.rs:548-562`)
  have the same structure as the other phase arms: enter on one event,
  exit on one of two events.
- SOLID violation: this is the newest addition to the migration debt.
  F6b added a variant AFTER the migration destination (#397) was
  already filed. The operator-gated synchronization pattern
  (`AwaitingCaptainDecision`) is the exact same concept that Q4a
  proposes to model as a topology node. Adding it as a state variant
  instead created another rework target for #397.
- The `daemon_resume.rs:125-129` `should_reattach` match already
  special-cases this variant: `BriefState::AwaitingCaptainDecision { .. }
  => true`. Every new operator-gated state adds another arm. This is
  the ISP / OCP failure accumulating in real time.
- Rework target for Q4: see below.

**Bridge B-10: `cli_decide.rs::state_kind_label()` exhaustive match**
- File: `crates/orchestrator-runtime/src/cli_decide.rs:170-184`
- What it does: a `match state { ... }` with one arm per `BriefState`
  variant to produce a label string. Every new variant requires a new
  arm.
- SOLID violation: OCP. This is the fan-out of the fat enum into every
  consumer. `cli_abort.rs:169` has the same pattern for
  `AwaitingCaptainDecision`.
- Rework target: after collapse to 3 variants (`Walking | Shipped |
  Failed`), the label is either the `node_id` string (for Walking) or
  the terminal name. Zero match maintenance.

### CCP analysis — post-migration single change driver

**Before (current state):**
- Lifecycle semantics change → edit `lifecycle.rs` (BriefState variants,
  BriefEvent variants, handle() arms)
- Topology shape changes → edit `lifecycle_driver.rs::build_phase_gates`
  AND `seed/topologies/*.json`
- Gate policy changes → edit `lifecycle_driver.rs::build_phase_gates`
  (hardcoded AllMustPass) AND topology JSON (no field yet for policy)

Three change drivers, three edit locations, always at least two in sync.
That is CCP-incorrect: a single logical change (add a new phase, change
gate policy) requires edits in multiple modules that are in different
CCP groups.

**After (post-migration):**
- Lifecycle semantics change → edit topology JSON (add/remove nodes and
  edges with gate config)
- Gate policy changes → edit topology JSON (per-edge policy field)
- FSM walker logic change (a bug in the traversal algorithm) → edit
  `lifecycle_driver.rs` (the walker code, NOT the topology)

One change driver per crate. CCP restored. The topology JSON becomes
the single change driver for lifecycle shape; the walker code becomes
the single change driver for traversal correctness.

**Which mid-migration source is the cleanest survivor as canonical
authority during the transition?**

The topology JSON (`seed/topologies/agentry-self-host-v0.json`) is
already the canonical authority — the migration just hasn't finished
making the Rust code read from it. The topology currently declares:
- Which roles exist (roles array)
- Which roles message which (message_graph edges)
- How many retries (max_retries)

But NOT:
- Which nodes are fan-in gates (implied by role-kind prefix)
- What gate policy applies (hardcoded AllMustPass in Rust)
- What node class each role has (implied by role-kind prefix)

The migration's finishing move is to ADD these three declarations to the
topology JSON schema, so the topology is 100% self-describing and the
Rust walker reads everything from it.

### SRP for "reattach orphan" — same or different responsibility?

**Pre-migration answer:** reattach is a DISTINCT responsibility from
"execute topology walk." Evidence: they live in separate files
(`daemon_resume.rs` vs `lifecycle_driver.rs`/`daemon.rs`), they have
different triggers (boot scan vs message arrival), and the reattach
code has explicit commentary distinguishing itself from the DAG walker
(`daemon_resume.rs:189-204`).

**Post-migration answer:** reattach collapses INTO "execute topology
walk." Here is why:

Today the reattach path at `daemon_resume.rs:205-248` must:
1. Read brief body from Redis
2. Fetch team topology
3. Call `build_phase_gates(team)` — the bridge function
4. Construct `EventSource` + `StateProjector`
5. Spawn `projector_task`

Steps 1-3 are the "figure out where the brief is in the lifecycle"
work. Step 5 spawns the standard projector.

The "Limitation (v0 reattach)" at `daemon_resume.rs:189` says: the
reattach path only re-spawns the projector (which observes the final
Done event from the current role) but does NOT re-spawn the role chain
(which would spawn the NEXT role after the current one finishes).
That is the #487/#493 gap.

Post-migration, a full reattach is:
1. Read `agentry:brief:{id}:state` → get `node_id`
2. Fetch team topology → get the full DAG
3. Walk the DAG from `node_id` to find which downstream roles haven't
   received their required upstream events yet
4. Spawn those roles (and their projectors)

Step 4 IS "execute topology walk" — it is identical to what the daemon
does at brief dispatch time. The two paths unify. Reattach is no longer
a separate code path; it is "restart the topology walk from the current
node."

**Conclusion:** "reattach orphan" and "execute topology walk" are the
SAME responsibility post-migration. The SRP violation was introduced by
having role-chain state in process memory (`handle_brief`'s `shipped_roles`
Vec and `reworks_used` counter) which makes them appear separate — you
need extra code to "undo" the in-process state loss. Once role-chain
state lives in Redis (derivable from the trace + topology), there is
nothing extra to undo at boot time.

### Q4 — AwaitingCaptainDecision: tactical bridge or permanent feature?

**Finding:** `AwaitingCaptainDecision` is a tactical bridge — a new
state variant added (F6b / #449) AFTER the migration destination (#397)
was already filed.

Evidence:
1. Its reattach arm in `daemon_resume.rs:127-128` is the exact pattern
   the migration eliminates (`should_reattach` keyed by state variant
   name).
2. Its `state_kind_label` arm in `cli_decide.rs:180` is one of the fan-out
   match arms the migration eliminates.
3. Its FSM arms (`lifecycle.rs:548-562`) follow the same enter/exit-on-event
   pattern as every other phase arm — the "coder disagrees → park →
   captain decides" sequence is a topology concept, not a type-system
   concept.
4. The `cli_decide.rs::require_parked()` guard (line 105) pattern-matches
   on `BriefState::AwaitingCaptainDecision { .. }` to validate state
   before accepting a captain command. Post-migration this becomes
   "does the brief's current `node_id` name a captain-decision node?"

**What `AwaitingCaptainDecision` actually models:** an operator-gated
synchronization barrier with specific entry events (`CoderDisagreed`)
and exit events (`CaptainAccepted`, `CaptainRejected`). In the
topology-driven model, this is a node declaration:

```json
{
  "id": "awaiting-captain-decision",
  "node_class": "operator_gated",
  "inbound": [{ "from": "coder", "event_filter": "coder_disagreed" }],
  "outbound_on": {
    "captain_accepted": "<next_node>",
    "captain_rejected": "failed"
  }
}
```

The `CaptainAccepted`/`CaptainRejected` BriefEvents survive as typed
FSM inputs — they do not disappear. Only the dedicated state variant
disappears; the concept is expressed in the topology's node declaration.

**The `post_coder_shipped()` helper's dual call sites** (Authoring and
AwaitingCaptainDecision arms) are further evidence that the two arms
share the same "post-coder logic" — because after captain acceptance,
the brief is semantically in the same position as after coder ships:
it proceeds through the remaining topology nodes. In the topology-driven
model, both arms execute "find next node after the coder node and walk
from there." One code path, zero duplication.

### Stability metrics (updated for migration context)

**`orchestrator-types` (home of `lifecycle.rs`):**
- Ca (consumers): `orchestrator-runtime` depends on it; `orchestratord` binary.
  Ca ≈ 2.
- Ce: serde, serde_json. Ce ≈ 2.
- I = 2/(2+2) = **0.5** — moderately unstable.
- A: nearly all pub surface is pure types and one pure function. A ≈ 0.85.
- D = |0.85 + 0.5 - 1| = **0.35** — Zone of Pain edge.

The D value (0.35 > 0.3 threshold) is explained by the migration's
incompleteness: the `PhaseGates` struct (A-reducing concrete type with
two hardcoded field names) sits in an otherwise abstract crate.
Post-migration, `PhaseGates` is deleted; A rises toward 1.0 and D
falls toward 0. The migration completion naturally fixes the
main-sequence positioning.

**`orchestrator-runtime` (home of bridges B-1 through B-3, B-7):**
- Ca ≈ 1 (binary). Ce ≈ 5. I = 5/6 = **0.83** — highly unstable.
- A ≈ 0.05. D = **0.12** — acceptable for an implementation crate.
- Post-migration: `build_phase_gates` (deleted), `PhaseGates` references
  (deleted), `should_reattach` match (simplified to node-class lookup).
  Complexity drops; I remains high (implementation crate is meant to be
  unstable). D stays acceptable.

---

## Proposed spec contribution

### What survives the migration (no change)

These are NOT bridges — they are correct permanent design:

- `BriefEvent` as a narrow typed enum, separate from `EventKind`
  (N2 from prior council). The event-translation use of `role_kind()`
  in `lifecycle_ports.rs` is correct and permanent.
- `handle()` as a pure function. Zero I/O. Lives in `orchestrator-types`.
- `decide()` as a pure function. Topology-agnostic gate evaluation.
- `RetryBudget`, `Reason`, `CiState`, `ReworkTarget` — all survive.
- `BriefStateRecord` with `parent_brief_id` / `composition_role` fields.
- The Lua atomic write in `lifecycle_redis.rs`.
- The trace stream as authoritative event log (crash recovery).
- `CaptainAccepted` / `CaptainRejected` as `BriefEvent` variants.
  The EVENTS survive; only the STATE VARIANT disappears.

### What the migration finishing move produces

**`BriefState` after collapse** (3 variants from 11):
```rust
pub enum BriefState {
    Walking {
        node_id: NodeId,           // String newtype
        evidence: BTreeMap<NodeId, EventVerdict>,
        retry: RetryBudget,
        run_data: RunData,         // typed, accessor-only (see N-SOLID-4)
    },
    Shipped,
    Failed { reason: Reason },
}
```

`NodeId` is `struct NodeId(String)` — a newtype, not an enum. This is
the structural fence that prevents recreating the phase enum at one
level of indirection.

**Topology JSON additions** (new schema fields to enable self-description):
- Per-node `gate_config: { policy: "all_must_pass" | "fail_fast" |
  { majority_pct: N }, expected_role_kinds: [...] }` — replaces
  hardcoded `AllMustPass` in `build_phase_gates`.
- Per-node `node_class: "container_bound" | "operator_gated"` —
  replaces the `should_reattach` match in `daemon_resume`.
- Per-node `accepts: [event_kind, ...]` for operator-gated nodes —
  declares which events unblock the node.

### Q1 — RunData: typed enum with accessor-only surface

Typed enum (`Q1a`) with a strict ISP guard: callers use method
accessors (`run_data.agent_id() -> Option<&str>`, `run_data.pr_number()
-> Option<u32>`), never exhaustive match. This preserves Rust type
safety while presenting a narrow interface.

### Q2 — Pure projection (with one Redis key addition)

Role-chain progression is pure projection from (state + topology +
trace) EXCEPT for inter-role messages (`all_messages` Vec in
`daemon.rs::handle_brief`). These must be persisted to
`agentry:brief:{id}:outbox` as roles ship. This is the single addition
needed to make reattach a pure projection. Without it, post-reattach
briefs cannot reconstitute what messages upstream roles sent downstream.

### Q3 — Hard cutover

Q3a. Same reasoning as prior lifecycle council's L.4. Parallel run
extends the bridges indefinitely; per-brief opt-in requires a dispatch
router that knows two FSMs.

The migration brief must project `AwaitingCaptainDecision` records to
`Walking { node_id: NodeId("awaiting-captain-decision"), ... }` as part
of the cutover so parked briefs are not simply failed and lost.

### Q4 — AwaitingCaptainDecision as topology node (Q4a)

The state variant is a bridge (B-9). It becomes a topology node with
`node_class: "operator_gated"`. The `CaptainAccepted`/`CaptainRejected`
BriefEvents survive. The `cli_decide.rs` guard changes from
`matches!(state, BriefState::AwaitingCaptainDecision { .. })` to
`state.node_id() == "awaiting-captain-decision"`.

---

## Non-negotiables

### N-SOLID-1 — All 10 bridges are rework targets; none are preserved (CCP)

Every bridge in the inventory (B-1 through B-10) is a rework target
for the finishing slice. No bridge is preserved as a "permanent design
choice." Each bridge's existence is explained by the migration stopping
at E/1; none represent correct final design.

Specifically: `PhaseGates`, `build_phase_gates`, the auto-skip logic
in `post_coder_shipped`, the `AllMustPass` hardcoding, and the
`should_reattach` state-variant match all disappear in the finishing
move.

### N-SOLID-2 — `NodeId` is a String newtype, never an enum (OCP)

`NodeId(String)` is the structural fence against recreating the phase
enum. If `NodeId` were an enum, every new topology node type would
require a new Rust variant — the same OCP failure the migration is
resolving. `NodeId` must be representable by arbitrary topology authors
without Rust code changes.

**CONTESTED:** the rust-systems lens may want typed NodeIds for
compile-time exhaustiveness. The counter: exhaustiveness is the
topology schema validator's job. Rust's match exhaustiveness is the
wrong fence for topology-declared concepts.

### N-SOLID-3 — `build_phase_gates` is deleted, not wrapped (CCP)

`build_phase_gates` must not be renamed, wrapped, or generalized. It
must be deleted. A generalized `build_gate_map(team) -> HashMap<NodeId,
GateConfig>` is its replacement, but only if gate config is actually in
the topology JSON schema. If the finishing move reads `AllMustPass` from
Rust instead of from JSON, it has simply renamed the bridge.

The test for completion: does the topology JSON contain a gate policy
field? If yes, the bridge is gone. If no, it has been renamed.

### N-SOLID-4 — `RunData` variant accessors are methods, not match arms (ISP)

Any consumer of `RunData` must access node-specific data via methods
(`run_data.agent_id()`, `run_data.pr_number()`), not via exhaustive
match on `RunData` variants outside the `RunData` implementation itself.
The variant set is an internal detail; the method surface is the ISP
boundary.

### N-SOLID-5 — Reattach is unified with topology walk; `daemon_resume.rs::should_reattach` match is deleted (SRP)

Post-migration, reattach = "restart the topology walk from the current
`node_id`." The `should_reattach` match on `BriefState` variants is
deleted and replaced by a `node_class` lookup from the topology. No
state-variant-specific reattach policy remains in `daemon_resume.rs`.

This is the structural proof that #487/#493 is subsumed: the role-chain
re-spawn problem disappears when the role chain is derivable from the
topology + persisted trace.

### N-SOLID-6 — Outbox persisted to Redis as roles ship (SRP corollary)

**CONTESTED:** `all_messages` in `handle_brief` (`daemon.rs:556`) is
the one piece of role-chain state not currently derivable from the
persisted trace alone. If this is not persisted (`agentry:brief:{id}:outbox`),
the "pure projection" claim for post-migration reattach is structurally
false for any brief past its first role. The finishing move must decide:
either persist the outbox, or accept that reattach for mid-chain briefs
still loses role-chain context. Accepting the loss means #487/#493 is
only partially subsumed.

### N-SOLID-7 — `AwaitingCaptainDecision` variant does not survive as a BriefState variant (CCP)

The `CaptainAccepted`/`CaptainRejected` BriefEvents survive. The
`AwaitingCaptainDecision` BriefState VARIANT does not. F6b implemented
the right domain concept (operator-gated synchronization) in the wrong
layer (FSM state variant instead of topology node). The migration
finishing move absorbs it correctly.

Consequence: `cli_decide.rs` loses its `state_kind_label()` match and
its `require_parked()` variant check; both become node-class or
node-id string comparisons, which are stable against topology evolution.

---

*Summary: #397 is a stopped migration with 10 documented bridges. The
finishing move deletes all 10 and adds gate-config + node-class fields
to the topology JSON schema. Post-migration, "reattach" collapses into
"restart topology walk from current node_id" — #487/#493 is fully
subsumed when the outbox is persisted. `AwaitingCaptainDecision` is
bridge B-9: the events survive, the state variant does not.*
