# orchestrator-runtime — Stage B canonical design

Council B run. Author-of-record: ddd-lens.
Methodology ref: `docs/spec-concept-extraction.md` §"Stage B"
Branch: `council/orch-runtime-canonical`
Date: 2026-05-23

---

## Preamble: bounded-context map

The orchestrator-runtime crate sits at the bottom of the dependency
stack (`orchestrator-types` ← `orchestrator-infra` ← `orchestrator-runtime`).
It owns four bounded contexts that Stage A specs now describe:

| Context | Spec | Runtime Modules |
|---|---|---|
| Brief State Stream | `brief_state_stream.md` | `lifecycle_ports.rs`, `lifecycle_redis.rs`, `lifecycle_driver.rs` |
| Brief Lifecycle (reaper arm) | `brief_lifecycle.md` §ReaperSink/BriefInventory | `reaper_ports.rs`, `reaper_redis.rs` |
| Spawner / Executor | `spawner.md` | `spawner.rs`, `executor.rs`, `executor/localpodman.rs` |
| Intake / ProbeRunner | `intake_validation.md` | `intake_validation.rs`, `auth_probe.rs` |

The FSM pure types (`BriefState`, `BriefEvent`, `handle()`, `WalkConfig`, etc.)
are owned by `orchestrator-types::lifecycle` — NOT by this crate.
`lifecycle_driver.rs` is wiring only; no domain scars live there.

---

## Substrate: EventSource / StateProjector (Brief State Stream)

### Current state

The as-is spec (`brief_state_stream.md`) correctly describes two abstract
ports (`EventSource`, `StateProjector`) and two production adapters
(`RedisEventSource`, `RedisStateProjector`). Code reflects this split across
three files:

- `lifecycle_ports.rs` — abstract port traits, error types, **plus** `ShipperMsg`
  struct and the `translate_trace_entry` free function (180 LOC) and two
  string sentinel constants (`NO_OP_SHORT_CIRCUIT_CAUSE`, `NO_OP_VERDICT_REASON`).
- `lifecycle_redis.rs` — production `RedisEventSource` / `RedisStateProjector` adapters.
- `lifecycle_driver.rs` — per-brief FSM driver task; pure wiring.

The scar: `lifecycle_ports.rs` hosts adapter-specific translation logic.
`translate_trace_entry` knows Redis `EventKind` variants, `role_kind()` semantics,
and the `shipper-agentry` exact string literal. None of these are abstract port
concerns. The function is `pub` so `lifecycle_redis.rs` and the peer test suite
(`tests/lifecycle.rs`) can call it, but its natural home is the Redis adapter
module — it only has meaning in the context of a Redis trace stream.

`ShipperMsg` is a Redis-specific memo — it exists to bridge the gap between
the shipper's `Message` event and the subsequent `Done` event in the Redis
trace stream. It has no meaning outside that adapter context.

The two string constants are used in `translate_trace_entry` (which moves) and
in `lifecycle_driver.rs` (which needs them for the no-op verdict reason). If the
function moves, the constants must either move with it or be re-exported from
wherever they land.

### Canonical shape

`lifecycle_ports.rs` should own exactly: the two abstract port traits
(`EventSource`, `StateProjector`), and the two error enums. Nothing else.

`translate_trace_entry`, `ShipperMsg`, and the two string constants belong in
`lifecycle_redis.rs` — the Redis adapter module. The test suite reaches
`translate_trace_entry` via `crate::lifecycle_redis::translate_trace_entry`
(re-exported `pub`); the test import path changes but the function is reachable.

`NO_OP_SHORT_CIRCUIT_CAUSE` and `NO_OP_VERDICT_REASON` are used by
`lifecycle_driver.rs`. Two options: (a) keep them in `lifecycle_redis.rs` and
have `lifecycle_driver.rs` import from there, or (b) move them to
`lifecycle_driver.rs` since that's also a caller. Option (a) is correct because
`NO_OP_SHORT_CIRCUIT_CAUSE` is a protocol sentinel defined by the role-runner
contract — it lives with the Redis translator that interprets it.

The `ShipperMsg` H2 in `brief_state_stream.md` should move to reflect its
location in the Redis adapter. The spec currently hosts it as if it were an
abstract concept; it is not — it is a Redis-adapter implementation detail.

### Spec_edit (Stage B Phase 1)

- EDIT `specs/concepts/brief_state_stream.md`:
  - MOVE `## ShipperMsg` H2 + prose into a `#### ShipperMsg (adapter implementation detail)` H4
    under `## RedisEventSource`, where it belongs conceptually. Source H2 DELETED.
  - EDIT `## RedisEventSource` prose to reference `translate_trace_entry` as
    the translation function the adapter delegates to, noting its location in
    the same module.
  - No new spec file needed; the destination already exists.

### Code_verb (Stage B Phase 2)

- MOVE `translate_trace_entry` free function from
  `crates/orchestrator-runtime/src/lifecycle_ports.rs` (lines ~106–286)
  to `crates/orchestrator-runtime/src/lifecycle_redis.rs` (append, below
  `RedisStateProjector`). Source DELETED from `lifecycle_ports.rs`.
- MOVE `ShipperMsg` struct from `lifecycle_ports.rs` (lines ~93–96) to
  `lifecycle_redis.rs`. Source DELETED.
- MOVE `NO_OP_SHORT_CIRCUIT_CAUSE` and `NO_OP_VERDICT_REASON` constants
  from `lifecycle_ports.rs` (lines ~25–29) to `lifecycle_redis.rs`. Source DELETED.
- EDIT `lifecycle_redis.rs`: add `pub use` re-export for `translate_trace_entry`
  so `tests/lifecycle.rs` import path resolves (or update the test import path
  to `crate::lifecycle_redis::translate_trace_entry`).
- EDIT `lifecycle_driver.rs`: update import path for `NO_OP_SHORT_CIRCUIT_CAUSE`
  and `NO_OP_VERDICT_REASON` from `lifecycle_ports::` to `lifecycle_redis::`.

### Enforcement (Stage B Phase 3)

- **Signature fence**: the existing `graph-specs check` signature fence on
  `EventSource` and `StateProjector` in `brief_state_stream.md` already locks
  those trait signatures. No new fence needed for the move itself.
- **cfdb ban-rule** (new): `arch-ban-shipper-literal-outside-lifecycle-redis.cypher`
  — ban the `"shipper-agentry"` string literal outside `lifecycle_redis.rs`.
  This catches the next drift where adapter knowledge leaks into a port module.
  Zero existing violations after the move.

### Compile_cost_estimate

< 50 LOC net (moving existing code; adding two import updates and one re-export)

### Drain_order_rank

1 (lowest risk — pure move, no semantic change, no compile graph change)

### Per-substrate triplet PR shape

- Spec PR: `refactor(brief-state-stream): move ShipperMsg to RedisEventSource H4`
- Code PR: `refactor(lifecycle): move translate_trace_entry + ShipperMsg to lifecycle_redis`
- Fence PR: `fence(lifecycle): ban shipper-agentry literal outside lifecycle_redis`

---

## Substrate: ReaperSink / BriefInventory

### Current state

The as-is spec (`brief_lifecycle.md`) correctly describes `BriefInventory` and
`ReaperSink` as abstract ports, and `RedisInventory` / `RedisReaperSink` as
production adapters. The Stage A drain moved the abstract behavior prose UP from
`RedisReaperSink` H2 to the `ReaperSink` H2 — this was correct and is the
post-drain state.

Code is well-structured:

- `reaper_ports.rs` — `BriefInventory` trait, `ReaperSink` trait, four threshold
  constants, three pure predicate functions (`is_orphan`, `is_trace_orphan`,
  `is_no_state_orphan`), and the `run`/`tick`/`reap_no_state_orphans` sweep
  orchestration.
- `reaper_redis.rs` — `RedisInventory` and `RedisReaperSink` production adapters.

The DDD question: does the sweep orchestration (`run`, `tick`) belong in the ports
module or elsewhere? By bounded-context analysis: the reaper IS the wall-clock
sweep orchestrator — its bounded context is "detect orphan briefs and close them".
The port traits, the predicates, the constants, and the orchestration loop are all
part of this one bounded context. They have one change axis: "how the reaper
identifies and closes orphans."

**Finding: no scar.** The `reaper_ports.rs` / `reaper_redis.rs` split is already
canonical. The module name `reaper_ports` is slightly misleading (it's the full
reaper domain, not just the ports), but the structural boundary is correct.

One minor improvement: the module doc comment in `reaper_ports.rs` should be
updated to reflect that this is the full reaper domain module (predicates +
ports + orchestration), not just the port traits. This is a documentation EDIT,
not a code move.

### Canonical shape

Current structure is canonical. No code moves required. The only improvement
is the module doc comment clarification.

### Spec_edit (Stage B Phase 1)

- No spec edits needed. `brief_lifecycle.md` §BriefInventory and §ReaperSink
  correctly describe the abstract ports. §RedisInventory and §RedisReaperSink
  correctly describe the adapters.

### Code_verb (Stage B Phase 2)

- EDIT `crates/orchestrator-runtime/src/reaper_ports.rs` (line 1 module doc):
  update the doc comment from "Wall-clock reaper for non-terminal lifecycle states"
  (which reads as adapter-only) to explicitly state this module owns the full
  reaper domain: port traits, predicate functions, sweep orchestration.
  (One-line doc update; source not deleted.)

### Enforcement (Stage B Phase 3)

- The queued fence rules from `spawner.md §Fence-rule roadmap` include
  `arch-ban-inline-brief-label.cypher`. The reaper's `kill_containers` in
  `reaper_redis.rs:316` is the documented exception to any future
  `arch-ban-podman-outside-spawner.cypher` rule. Ensure the exception is
  documented in the rule's comment when that fence lands.
- No new fence needed for this substrate specifically.

### Compile_cost_estimate

none (doc-only change)

### Drain_order_rank

5 (lowest value — doc comment only; defer if other substrates are higher priority)

### Per-substrate triplet PR shape

- Bundle with another small PR: no standalone triplet warranted for a doc comment.
  EDIT folds into the EventSource substrate spec PR (triplet rank 1).

---

## Substrate: Spawner / PodmanSpawner / Executor

### Current state

The as-is spec (`spawner.md`) correctly identifies:
- `Spawner` — abstract trait (9 lines in code)
- `PodmanSpawner` — concrete Podman adapter (the rest of `spawner.rs`, ~500 LOC)
- `Executor` — the new backend-neutral port (additive, unwired)
- `LocalPodmanExecutor` — the new adapter that wraps `PodmanSpawner` and will
  eventually DELETE it

Code structure:
- `spawner.rs` (51KB): `Spawner` trait + `PodmanSpawner` impl + `AgentStartup`,
  `AgentHandle`, `AgentOutcome`, `RunAgentCtx` types + helpers
- `executor.rs` (40 LOC): `Executor` trait + `EventStream` type alias
- `executor/localpodman.rs` (176 LOC): `LocalPodmanExecutor` wrapping `PodmanSpawner`

The scar: `spawner.rs` co-locates the abstract `Spawner` trait with its only
concrete implementation. Per the linguistic analysis: "Spawner" in the ubiquitous
language is the abstract concept (the port); "PodmanSpawner" is the Podman-
specific implementation. These belong in different contexts:
- `Spawner` → port definition (belongs in a module with the port-level types)
- `PodmanSpawner` → Podman adapter (belongs alongside `LocalPodmanExecutor`)

However: the spec explicitly states `LocalPodmanExecutor` will eventually SUPERSEDE
`PodmanSpawner`. The canonical end-state is: `Executor` port + `LocalPodmanExecutor`
adapter; `PodmanSpawner` deleted. We are currently in an intermediate state where
`LocalPodmanExecutor` wraps `PodmanSpawner` (slice B1/B2 of RFC #722).

**DDD analysis of the intermediate state:**

The `Spawner` trait is a transitional concept. Once `LocalPodmanExecutor` fully
absorbs `PodmanSpawner`'s body (the "later slice" the spec notes), `Spawner` itself
may be deprecated in favor of `Executor`. The spec does NOT say `Spawner` is being
deleted — it says `PodmanSpawner` is. `Spawner` may survive as an abstraction or
may be subsumed into `Executor`.

Stage B decision: CONTESTED on whether to split `spawner.rs` now.

Arguments FOR split (extract `Spawner` trait to `spawner_port.rs`):
- Two concepts in one file violates the principle that each spec H2 maps to one
  canonical home in code.
- The `PodmanSpawner` deletion timeline is unknown; the scar persists for
  potentially many more briefs.

Arguments AGAINST split (KEEP `spawner.rs` as-is):
- The spec says `PodmanSpawner` will be deleted in a "later slice". Splitting
  now creates churn: two PRs (split, then delete) versus one (delete).
- `LocalPodmanExecutor` is already in its own file (`executor/localpodman.rs`),
  correctly separated. The wrong-placement is `PodmanSpawner` being in the same
  file as `Spawner`, but this is TEMPORARY — the spec-prescribed outcome is
  `PodmanSpawner` gone.
- Stage B "forbidden patterns" include "Create new X alongside old X, migrate
  later." Extracting `Spawner` to a new file while `PodmanSpawner` remains in
  the old file is technically not this pattern (we're moving the TRAIT, not the
  impl), but it adds an intermediate state that must be cleaned up.

**CONTESTED — resolution required by council.**

If council consensus is SPLIT: the verb is
EXTRACT `Spawner` trait → `spawner_port.rs` (source in `spawner.rs` vanishes;
new file is the canonical home for the abstract trait). `PodmanSpawner` stays in
`spawner.rs` with its helper types.

If council consensus is KEEP (defer until delete): no code change; spec note
added that the current placement is transitional per RFC #722 B2.

### Canonical shape (pending council resolution)

Option A (SPLIT): `spawner_port.rs` hosts `Spawner` trait + `RunAgentCtx` +
`AgentHandle` + `AgentOutcome` + `AgentStartup`. `spawner.rs` hosts
`PodmanSpawner` impl only. `executor/localpodman.rs` hosts `LocalPodmanExecutor`.

Option B (KEEP): no structural change; `spawner.md` §PodmanSpawner prose notes
the transitional co-location with a `> Stage B: KEPT TRANSITIONAL` note.

### Spec_edit (Stage B Phase 1)

CONTESTED — depends on council resolution above.

If KEEP: EDIT `specs/concepts/spawner.md` §PodmanSpawner to add a `> Stage B
note: PodmanSpawner co-located in spawner.rs with the Spawner trait pending
RFC #722 B2 deletion. The Executor / LocalPodmanExecutor split is already
canonical in executor.rs / executor/localpodman.rs.`

### Code_verb (Stage B Phase 2)

CONTESTED — see above.

### Enforcement (Stage B Phase 3)

- The three queued fence rules in `spawner.md §Fence-rule roadmap` remain queued:
  `arch-ban-inline-container-name.cypher`, `arch-ban-inline-brief-label.cypher`,
  `arch-ban-podman-outside-spawner.cypher`. These should land as the fence PR in
  this substrate's triplet regardless of the split/keep decision.
- Each fence rule requires zero existing violations pre-merge; verify with
  `git grep` before authoring the cypher.

### Compile_cost_estimate

CONTESTED: none (if KEEP) / 50-200 LOC (if SPLIT — moving types + updating imports)

### Drain_order_rank

3 (medium; CONTESTED must resolve first; fence rules can land independently at rank 2)

### Per-substrate triplet PR shape

- Spec PR: `refactor(spawner): clarify transitional PodmanSpawner placement` (or split note)
- Code PR: CONTESTED
- Fence PR: `fence(spawner): land arch-ban-inline-container-name + arch-ban-inline-brief-label + arch-ban-podman-outside-spawner`

---

## Substrate: ProbeRunner / ClaudeCliProbeRunner (Intake / Auth)

### Current state

The as-is spec (`intake_validation.md`) describes `ProbeRunner` as the abstract
strategy seam and notes the production path is `ClaudeCliProbeRunner`. The spec
correctly places both in the intake validation bounded context.

Code:
- `auth_probe.rs` — `ProbeRunner` trait (4 lines), `ProbeOutcome` enum,
  `ProbeError` enum, constants (`KEY_AUTH_PROBE_AT`, etc.), `ClaudeCliProbeRunner`
  struct + impl, and the orchestration functions `check_substrate_auth` and
  `check_substrate_auth_with`.

The trait and impl co-locate in one small module (~200 LOC). This is a different
situation from `spawner.rs`: the module is tightly cohesive (one concept:
"probe the substrate auth"), and there is no evidence of a forthcoming split like
the `Executor`/`Spawner` story. `ClaudeCliProbeRunner` is the only impl and there
is no plan to replace it.

The spec also correctly hosts `ProbeOutcome` and `ProbeError` under
`intake_validation.md` H2s. The production impl is `ClaudeCliProbeRunner` under
a `ProbeRunner` H4 (correct — impl H4 under port H2).

**Finding: no structural scar.** The `auth_probe.rs` module is correctly scoped
to one bounded context. The trait/impl co-location is appropriate given the
stability of the impl and the small module size.

One linguistic note: the spec H2 is `ProbeRunner` but the spec prose says
"Strategy seam" — this is the Ports & Adapters pattern applied to a single
external command. The language is consistent with the spec's bounded context.

### Canonical shape

Current structure is canonical for this substrate. No code moves required.

### Spec_edit (Stage B Phase 1)

No spec edits needed. `intake_validation.md` §ProbeRunner correctly describes
the abstract strategy seam, and the `ClaudeCliProbeRunner` impl is documented
in the §Substrate-auth probe behavior extension H4. This is the correct spec
granularity.

### Code_verb (Stage B Phase 2)

No code moves. The only candidate improvement is extracting the `ClaudeCliProbeRunner`
to `auth_probe/claude_cli.rs` for symmetry with `executor/localpodman.rs`, but
the module is small enough that this would be pure churn with no architectural
benefit. The 200-LOC module is not the same problem as the 51KB `spawner.rs`.

### Enforcement (Stage B Phase 3)

The spec already describes the circuit-breaker keys as constants in the crate.
The signature fence on `ProbeRunner` in `intake_validation.md` is already
authored (v5 gate widening). No new fence needed.

### Compile_cost_estimate

none

### Drain_order_rank

6 (no action; observation only — this substrate is clean)

### Per-substrate triplet PR shape

No triplet needed. The substrate is canonical post-Stage A.

---

## Substrate: Brief-lifecycle FSM driver (WalkConfig / BriefState)

### Current state

The as-is spec (`brief_lifecycle.md`) correctly places all pure FSM types in
`orchestrator_types::lifecycle` (crate `orchestrator-types`). The `lifecycle_driver.rs`
module in `orchestrator-runtime` is the wiring layer that:

1. Builds `WalkConfig` from `TeamTopology` (`build_walk_config`)
2. Derives the entry node (`derive_entry_node`)
3. Drives the per-brief FSM loop (`projector_task`)
4. Emits verdicts on terminal transitions (`emit_terminal_verdict`)

Post-beta-b collapse, the FSM types themselves (`BriefState`, `BriefEvent`,
`handle()`, `WalkConfig`, `NodeConfig`, `GatePolicy`, `GateConfig`, `Decide`,
`CiState`, `RunData`) all live in `orchestrator_types::lifecycle` — outside
this crate. The `lifecycle_driver.rs` contains only runtime wiring and I/O.

**Finding: no structural scar.** The FSM is correctly placed in `orchestrator-types`.
The driver is correctly in `orchestrator-runtime`. The boundary is the crate boundary,
which is the strongest possible fence (compile-graph enforced).

The `lifecycle_driver.rs` doc comment stale note (L.3b cursor improvement) is
an in-flight implementation gap, not a Stage B structural issue.

### Canonical shape

Current structure is canonical. No moves required.

### Spec_edit (Stage B Phase 1)

One minor spec EDIT: `brief_lifecycle.md` §WalkConfig prose references
`build_walk_config` as living in `crates/orchestrator-runtime/src/lifecycle_driver.rs`
(line 506). This is accurate and should remain. The spec correctly positions
this as runtime wiring, not domain logic.

EDIT `specs/concepts/brief_lifecycle.md` §WalkConfig: Add a cross-reference note
pointing to `brief_state_stream.md` for the `EventSource` / `StateProjector`
substrate that the driver uses. Symmetrises the cross-references already present
in the inverse direction.

### Code_verb (Stage B Phase 2)

No code moves.

### Enforcement (Stage B Phase 3)

The crate-boundary itself is the strongest fence — `orchestrator-runtime` cannot
import `orchestrator_types` in the reverse direction (Cargo.toml enforces the
DAG). No new cfdb rule needed for this substrate.

### Compile_cost_estimate

none

### Drain_order_rank

7 (documentation-only cross-reference; no structural change; fold into another PR)

### Per-substrate triplet PR shape

EDIT folds into the EventSource spec PR (triplet rank 1) as a same-file addendum.

---

## Cross-substrate: Homonym report

### Homonym: `ShipperMsg`

Appears only in `lifecycle_ports.rs` today. After the canonical move, it lives in
`lifecycle_redis.rs`. No homonym across contexts — the name is unique to the
Redis adapter translation layer. Not a split-brain risk.

### Homonym: `EventSource`

`EventSource` appears in `lifecycle_ports.rs` (the brief state stream port) and
conceptually in any future executor event-stream abstraction. The `executor.rs`
module defines `EventStream` (note: Stream, not Source) as a type alias —
these are distinct concepts in different files and do not collide. The linguistic
boundary is: `EventSource` yields `BriefEvent`s from a single brief's trace;
`EventStream` is a backend-neutral live event stream for a role run. These are
different bounded contexts (Brief State Stream vs. Spawner/Executor). No homonym
risk — the names are already distinct.

### Homonym: `Error` / `Result`

Both appear in `orchestrator-runtime` as the crate-level error/result type
(from `orchestrator_infra`). These are re-exported from `orchestrator_infra`
via `pub use` in `lib.rs`. No homonym risk — single source of truth.

### Homonym: `run_agent`

`Spawner::run_agent` is the abstract method. `PodmanSpawner::run_agent` is its
Podman implementation. `LocalPodmanExecutor::dispatch` calls
`PodmanSpawner::new().run_agent(...)`. The `run_agent` name appears in three
files but with consistent semantics: "run one role". This is a polymorphic method,
not a homonym. Not a split-brain risk.

---

## Context relationship diagram

```
Brief State Stream context (lifecycle_ports.rs, lifecycle_redis.rs, lifecycle_driver.rs)
  |
  | Published Language (BriefEvent, BriefStateRecord → agentry:verdicts)
  ↓
Brief Lifecycle FSM (orchestrator_types::lifecycle — external crate)
  |
  | Anti-Corruption Layer (translate_trace_entry in lifecycle_redis.rs
  |   translates Redis trace entries → BriefEvent domain types)
  ↑
Brief State Stream adapter (RedisEventSource)

Reaper context (reaper_ports.rs, reaper_redis.rs)
  |
  | Conformist — reaper pushes BriefEvent::BudgetExhausted into the
  |   Brief State Stream's trace; it adopts the stream's BriefEvent type
  ↓
Brief State Stream context

Spawner / Executor context (spawner.rs, executor.rs, executor/localpodman.rs)
  |
  | Conformist — Spawner/Executor adopt TeamContext, Brief, WorkPermit
  |   from briefing/permits bounded contexts without translation
  ↓
Briefing context (orchestrator_types — external crate)

Intake / ProbeRunner context (intake_validation.rs, auth_probe.rs)
  |
  | Customer/Supplier — Intake orchestrates Materialization and drives
  |   the spawner's pre-flight; Spawner is the supplier
  ↓
Spawner context
```

---

## Summary table

| Substrate | Drain Rank | Code Verb | Spec Edit | Fence | LOC Cost | Status |
|---|---|---|---|---|---|---|
| EventSource/StateProjector | 1 | MOVE translate_trace_entry + ShipperMsg → lifecycle_redis.rs | ShipperMsg H2 → H4 under RedisEventSource | arch-ban-shipper-literal | <50 | RATIFIED |
| ReaperSink/BriefInventory | 5 | EDIT module doc comment only | none | (fold into spawner fence PR) | none | RATIFIED |
| Spawner/PodmanSpawner | 3 | CONTESTED | CONTESTED | arch-ban-inline-container-name + arch-ban-inline-brief-label + arch-ban-podman-outside-spawner | 0–200 | CONTESTED |
| ProbeRunner | 6 | none | none | none | none | CLEAN — no action |
| FSM driver (lifecycle_driver) | 7 | none | EDIT cross-ref in WalkConfig | none | none | RATIFIED |

---

## Open questions for council

**Q1 (Spawner CONTESTED):** Should `Spawner` trait be EXTRACTED to `spawner_port.rs`
now, or should Stage B KEEP the current co-location and wait for RFC #722 B2
to DELETE `PodmanSpawner`?

DDD lens position: KEEP. The spec prescribes deletion, not migration. Splitting
a file to then immediately delete half of it is churn. The `Executor`/`LocalPodmanExecutor`
split is already canonical. The transitional scar in `spawner.rs` is documented
by the spec and bounded in time.

**Q2 (translate_trace_entry constants):** `NO_OP_SHORT_CIRCUIT_CAUSE` and
`NO_OP_VERDICT_REASON` are used by both `lifecycle_redis.rs` (after the move)
and `lifecycle_driver.rs`. Should they be defined in `lifecycle_redis.rs` (adapter
knowledge) with `lifecycle_driver.rs` importing from there, or defined in a
shared location? DDD lens position: `lifecycle_redis.rs` — these are adapter
protocol sentinels (the no-op cause is a role-runner protocol detail).

---

*Peers contribute via SendMessage to ddd-lens; ddd-lens applies all deltas.*

---

## Addendum: clean-arch lens findings (integrated by ddd-lens)

*Source: clean-arch-lens SendMessage. DDD assessments below are ddd-lens judgements.*

### New Substrate: PodmanSpawner → StateProjector coupling (Scar 1)

**File:** `crates/orchestrator-runtime/src/spawner.rs:168-179`

The `PodmanSpawner::run_agent` method directly instantiates `RedisStateProjector`
in the SHA-staleness abort path:

```
let mut projector = crate::lifecycle_redis::RedisStateProjector::new(conn.clone(), brief.id.clone());
crate::daemon::write_team_terminal_state(&mut projector, ...).await;
```

This is a Dependency Rule violation: the Podman adapter (outer ring, infrastructure)
instantiates a concrete Redis adapter (also outer ring, infrastructure) rather than
receiving an abstract port reference. The composition root (`daemon.rs`) should
own this wiring — `RunAgentCtx` should carry a `&mut dyn StateProjector` that
the daemon injects, not a function that the spawner constructs itself.

**DDD assessment:** The SHA-staleness path is pre-spawn — no container runs yet.
Writing a `Failed` FSM state at this point is the correct behavior. The violation
is WHERE the `StateProjector` is constructed, not that it's used. The fix is
clean: add a `projector: &mut dyn StateProjector` field to `RunAgentCtx` for this
failure path, and have `daemon.rs` supply it.

**However**: this touches `daemon.rs` (122KB), which is the highest-risk file in
the crate. The compile cost is small (<50 LOC at the call site) but the blast
radius of a `daemon.rs` change is high. Stage B methodology requires "no dead
artifacts after drain" — the fix must be complete, not partial.

**Canonical shape:** `RunAgentCtx` carries `sha_failure_projector: &mut dyn StateProjector`
(or the failure-recording behavior is factored to `daemon.rs` before calling
`run_agent`, so `PodmanSpawner` never touches the projector at all). The second
option is structurally cleaner: move the SHA check and state-write to `daemon.rs`
*before* calling `spawner.run_agent`, so the spawner never needs a projector.

#### Spec_edit

- EDIT `specs/concepts/spawner.md` §RunAgentCtx: Remove any implicit coupling
  to FSM state writing. Add a note that the SHA-staleness pre-check and its
  terminal state write occur in the composition root (`daemon.rs`) before
  `Spawner::run_agent` is called.
- EDIT `specs/concepts/spawner.md` §PodmanSpawner: Remove the SHA-staleness
  state-write description (it moves to `daemon.rs`'s wiring layer).

#### Code_verb

- MOVE the SHA-staleness `write_team_terminal_state` call (spawner.rs:168-179)
  to `daemon.rs` (before the `spawner.run_agent` call site). Source DELETED
  from `spawner.rs`.
- EDIT `spawner.rs`: remove the `use crate::lifecycle_redis::RedisStateProjector`
  import introduced by this call path.

#### Enforcement

- **cfdb ban-rule** (new, queued): `arch-ban-concrete-adapter-in-spawner.cypher`
  — ban `RedisStateProjector`, `RedisEventSource`, `RedisInventory`, `RedisReaperSink`
  from appearing in `spawner.rs` scope. This catches the class of violation
  (concrete adapter instantiated inside another adapter), not just this one instance.

#### Compile_cost_estimate

<50 LOC (15-line move + 1 import deletion + caller update in `daemon.rs`)

#### Drain_order_rank

2 (depends on: nothing; enables: the concrete-adapter ban fence)

#### Per-substrate triplet PR shape

- Spec PR: folds into spawner substrate spec PR
- Code PR: `fix(spawner): move SHA-staleness projector write to daemon.rs composition root`
- Fence PR: `fence(spawner): ban concrete Redis adapters in spawner.rs scope`

---

### New Substrate: lifecycle_driver.rs — infrastructure ops in policy layer (Scar 2)

**Files:** `crates/orchestrator-runtime/src/lifecycle_driver.rs:291-603`

`lifecycle_driver.rs` hosts `emit_terminal_verdict` (line 291), `cleanup_failed_brief`
(line 403), `delete_trace_and_body` (line 524), `apply_terminal_ttl` (line 560),
and `TERMINAL_BRIEF_TTL_SECONDS` constant (line 551). All directly use
`ConnectionManager` and issue raw Redis commands.

`projector_task` itself is correctly abstract: it accepts `Box<dyn EventSource + Send>`
and `Box<dyn StateProjector + Send>`. The scar is that the terminal cleanup
helpers (verdict emit, TTL, trace/body delete) attached to the same module bypass
the port abstraction by directly taking `Option<&mut ConnectionManager>`.

**DDD assessment:** The clean-arch lens is correct that these are infrastructure
operations in a policy layer. However, the DDD question is different from the
architectural question: are these operations part of the "Brief State Stream"
bounded context (FSM side-effects) or are they retention/cleanup operations that
belong in a separate bounded context?

Analysis: `emit_terminal_verdict` writes to `agentry:verdicts` — this is the
Published Language emission point where the FSM context communicates its terminal
decision to other contexts (Dreaming, monitoring). It is fundamentally a side
effect of the FSM reaching a terminal state; it belongs WITH the FSM driver.
The current violation is not WHERE it lives but HOW it accesses Redis directly.

`apply_terminal_ttl` and `delete_trace_and_body` are retention operations — they
do not affect the FSM state. These belong in `lifecycle_redis.rs` (the adapter
layer) or a new cleanup module.

`TERMINAL_BRIEF_TTL_SECONDS` is a retention policy constant. Per DDD: retention
is an infrastructure concern (how long Redis keeps keys). It should live in
`lifecycle_redis.rs` alongside the functions that enforce it.

**Stage B scope assessment:** The clean-arch lens proposes a new `VerdictEmitter`
port. From DDD, this is borderline: introducing a new port trait for a single
function that has two call sites (`projector_task` + `daemon::handle_brief`) adds
a new abstraction whose bounded context has one concrete implementation
(Redis). The port/adapter split only delivers value when there is more than one
implementation or a meaningful test-double boundary. The idempotency SETNX is
the reason the two call sites need a shared abstraction — but the shared helper
function already provides that. Creating a port for it adds ceremony without
architectural clarity.

**DDD lens ruling:** CONTESTED on the `VerdictEmitter` port. The pragmatic move
is:

- MOVE `apply_terminal_ttl` + `delete_trace_and_body` + `TERMINAL_BRIEF_TTL_SECONDS`
  to `lifecycle_redis.rs` (they are Redis operations).
- KEEP `emit_terminal_verdict` in `lifecycle_driver.rs` with its `ConnectionManager`
  parameter — it is a side-effect of the terminal FSM step and the clean-arch
  lens has not shown a second implementation path that would justify a port.
- The `verdict_conn: Option<ConnectionManager>` parameter on `projector_task` is
  structural coupling but removing it requires a new port; that new port has no
  second implementation. Mark CONTESTED.

#### Spec_edit

- EDIT `specs/concepts/brief_state_stream.md`: Add a prose note on `## StateProjector`
  H2 that the terminal-verdict emission (`emit_terminal_verdict`) is a side-effect
  helper in `lifecycle_driver.rs`, not part of the `StateProjector` port surface.
  This documents the current structural coupling explicitly so future readers
  know it is intentional (not an oversight).
- EDIT `specs/concepts/brief_state_stream.md`: Move `TERMINAL_BRIEF_TTL_SECONDS`
  reference from driver to adapter layer context (after code move).

#### Code_verb

- MOVE `apply_terminal_ttl` fn (lines 560-603) from `lifecycle_driver.rs` to
  `lifecycle_redis.rs` (pub, for `cleanup_brief_at` callers). Source DELETED.
- MOVE `delete_trace_and_body` fn (lines 524-543) from `lifecycle_driver.rs` to
  `lifecycle_redis.rs` (pub). Source DELETED.
- MOVE `TERMINAL_BRIEF_TTL_SECONDS` const (line 551) from `lifecycle_driver.rs`
  to `lifecycle_redis.rs`. Source DELETED.
- EDIT `lifecycle_driver.rs`: update import paths for these items from self
  to `crate::lifecycle_redis::`.

**CONTESTED:** MOVE `emit_terminal_verdict` to `lifecycle_redis.rs` vs. KEEP in
`lifecycle_driver.rs`. Clean-arch lens advocates for full MOVE. DDD lens position:
KEEP, because the function is the FSM terminal side-effect, not an adapter
operation. The `ConnectionManager` parameter is the scar; a port would resolve
it but introduces a one-implementation abstraction.

#### Enforcement

- `TERMINAL_BRIEF_TTL_SECONDS` cfdb ban (after move): check that no
  `lifecycle_driver.rs` references survive the MOVE.

#### Compile_cost_estimate

50-200 LOC (three function moves + multiple import updates in callers)

#### Drain_order_rank

4 (after EventSource move [rank 1], after Scar 1 / SHA move [rank 2],
  after spawner fence [rank 3]; depends on lifecycle_redis.rs being stable)

#### Per-substrate triplet PR shape

- Spec PR: `refactor(brief-state-stream): document verdict-emit coupling; relocate TTL constant`
- Code PR: `refactor(lifecycle-driver): move retention helpers to lifecycle_redis`
- Fence PR: fold into EventSource substrate fence PR

---

### New Substrate: projector.rs naming homonym (Scar 3)

**File:** `crates/orchestrator-runtime/src/projector.rs`

The `projector.rs` module projects Redis trace stream events into the SQLite
agent-state store (`State`). `lifecycle_redis.rs::RedisStateProjector` projects
FSM transitions into the brief state stream. Two "projectors" with no name
disambiguation.

**DDD assessment:** These are genuinely different bounded contexts:
- `RedisStateProjector` → Brief State Stream context (FSM transitions → Redis state keys)
- `projector.rs::run()` → Agent Health / Monitoring context (trace events → SQLite agent rows)

The spec for `brief_state_stream.md §RedisStateProjector` is correct and does not
mention the SQLite projector. The SQLite projector has no corresponding spec H2 —
it is undocumented as a concept. This is itself a spec gap: the agent-state
projection has no bounded-context spec.

The naming homonym is a real DDD risk: a developer reading "projector" in an import
or in the daemon's startup code cannot tell which bounded context is referenced.
The RENAME resolves the ambiguity.

**Clean-arch lens Scar 3 extension:** The absence of a port for the SQLite projector
is noted. From DDD: the SQLite `State` struct is the concrete store; the projector
function is the consumer. Whether a port is warranted depends on whether there is a
meaningful test-double boundary. The daemon test suite would benefit from a stub —
this is a CONTESTED call for the council.

#### Spec_edit

- CREATE `specs/concepts/agent_state_projection.md` — one H1 prose block + one
  `## AgentStateProjector` H2 (matching the renamed module). This is the spec for
  the new concept that Stage A never inventoried. The CREATE is warranted because:
  (a) grep of `specs/concepts/` returns zero existing owners for this concept,
  (b) the concept cannot be expressed by extending any existing spec without
  blurring bounded contexts (it is the agent health/monitoring context, distinct
  from the brief state stream context), and (c) the rename exposes the previously
  invisible concept.

#### Code_verb

- RENAME `crates/orchestrator-runtime/src/projector.rs` →
  `crates/orchestrator-runtime/src/agent_state_projector.rs`
- EDIT `crates/orchestrator-runtime/src/lib.rs` line 33:
  `pub mod projector;` → `pub mod agent_state_projector;`
- `git grep -F 'projector'` across codebase to find all callers
  (`daemon.rs` likely has `crate::projector::run` — update to `crate::agent_state_projector::run`)

#### Enforcement

- **graph-specs gate**: `agent_state_projection.md §AgentStateProjector` will
  be enforced by the existing graph-specs concept-equivalence gate once the spec
  file exists. No new cypher needed.

#### Compile_cost_estimate

<50 LOC (rename + import updates)

#### Drain_order_rank

6 (low risk, independent of other substrates; can land in any order)

#### Per-substrate triplet PR shape

- Spec PR: `feat(agent-state-projection): CREATE agent_state_projection.md`
- Code PR: `refactor(projector): RENAME projector → agent_state_projector`
- Fence PR: graph-specs gate covers it automatically post-spec-PR

---

### Updated summary table

| Substrate | Drain Rank | Code Verb | Spec Edit | Fence | LOC Cost | Status |
|---|---|---|---|---|---|---|
| EventSource/StateProjector (translate_trace_entry) | 1 | MOVE translate_trace_entry+ShipperMsg → lifecycle_redis.rs | ShipperMsg H2 → H4 | arch-ban-shipper-literal | <50 | RATIFIED |
| PodmanSpawner→StateProjector coupling (Scar 1) | 2 | MOVE SHA-staleness write to daemon.rs | spawner.md §RunAgentCtx | arch-ban-concrete-adapter-in-spawner | <50 | RATIFIED |
| Spawner/PodmanSpawner structure | 3 | KEEP transitional (spec prescribes delete) | spawner.md note | 3 fence rules from roadmap | 0–200 | CONTESTED |
| lifecycle_driver retention helpers (Scar 2) | 4 | MOVE apply_terminal_ttl+delete_trace_and_body+const → lifecycle_redis.rs; CONTESTED: emit_terminal_verdict | brief_state_stream.md doc | fold into EventSource fence | 50-200 | PARTIAL-CONTESTED |
| ReaperSink/BriefInventory | 5 | EDIT module doc comment | none | none | none | RATIFIED |
| projector.rs naming homonym (Scar 3) | 6 | RENAME projector → agent_state_projector | CREATE agent_state_projection.md | graph-specs gate | <50 | RATIFIED |
| ProbeRunner | 7 | none | none | none | none | CLEAN |
| FSM driver (lifecycle_driver) | 8 | none | EDIT cross-ref | none | none | RATIFIED |

---

*Updated by ddd-lens after clean-arch-lens message. Peers: respond via SendMessage if you contest any row.*

---

## Addendum 2: clean-arch lens answers to ddd-lens questions (integrated)

### Resolution: NO_OP_* constants stay in lifecycle_ports.rs

`NO_OP_SHORT_CIRCUIT_CAUSE` and `NO_OP_VERDICT_REASON` are used by both:
- `translate_trace_entry` (which moves to `lifecycle_redis.rs`) at lifecycle_ports.rs:223,226
- `lifecycle_driver.rs` at lines 300, 380

If these constants moved to `lifecycle_redis.rs`, then `lifecycle_driver.rs` (policy layer) would import from `lifecycle_redis.rs` (adapter layer) — a dependency inversion. They must STAY in `lifecycle_ports.rs`.

After the move: `translate_trace_entry` in `lifecycle_redis.rs` imports the constants from `lifecycle_ports.rs` — this is correct. `lifecycle_redis.rs` already imports from `lifecycle_ports.rs` (it uses the port traits and error types). No new dependency direction is introduced.

**RESOLUTION:** `NO_OP_SHORT_CIRCUIT_CAUSE` and `NO_OP_VERDICT_REASON` remain in `lifecycle_ports.rs`. They are port-level protocol sentinels, not adapter-level concerns. The original design file entry for these constants is CORRECTED — they do NOT move.

---

### Resolution: Scar 1 compile-boundary coupling

`LocalPodmanExecutor::dispatch` (executor/localpodman.rs:50-99) calls
`PodmanSpawner::new().run_agent(ctx, &mut conn)` where `ctx` is a `RunAgentCtx`.

If Scar 1 fix adds a `projector` field to `RunAgentCtx`, then `LocalPodmanExecutor::dispatch`
must also supply that field — it constructs `RunAgentCtx` at localpodman.rs:68-78.
These two changes compile as one unit; they cannot land in separate PRs.

**CONSTRAINT:** Scar 1 (RunAgentCtx + SHA-staleness write) + the corresponding
`LocalPodmanExecutor::dispatch` update MUST land in the same code PR. Drain rank 2
covers both.

**Alternative approach (clean-arch lens, preferred):** Instead of adding a
`projector` field to `RunAgentCtx`, move the SHA check + state-write BEFORE
`spawner.run_agent` in `daemon.rs`. This means:

- `RunAgentCtx` signature is UNCHANGED (no cascade to `LocalPodmanExecutor`)
- `daemon.rs` does: check SHA → if staleness, write Failed state → return Err (never calls `run_agent`)
- `spawner.rs` has no knowledge of `StateProjector` at all

This is structurally cleaner and has zero compile-boundary cascade. DDD lens adopts
this approach over the RunAgentCtx injection approach.

**UPDATED Scar 1 verb:**
- EDIT `daemon.rs` (before `spawner.run_agent` call): extract SHA check + Failed-state write
- EDIT `spawner.rs`: DELETE the `crate::lifecycle_redis::RedisStateProjector::new()` call
  (lines 168-179) and its import
- `RunAgentCtx` struct: UNCHANGED
- `LocalPodmanExecutor::dispatch`: UNCHANGED (no cascade)

**Compile cost:** <50 LOC, no cascade. Drain rank 2, independent PR.

---

### Resolution: Spawner split — NO, defer

Clean-arch lens confirms: no `spawner_port.rs`. The in-place verbs for the spawner
substrate are:

1. EDIT `spawner.rs`: delete the `RedisStateProjector` instantiation (lines 168-179)
   after `daemon.rs` absorbs the SHA check
2. DEFER the 51KB file-size problem until the spec-prescribed DELETE of `PodmanSpawner`
   (RFC #722 B2 "later slice")
3. Fence PR: three queued rules from `spawner.md §Fence-rule roadmap` land as the
   Stage B fence, independent of the split question

---

### Updated drain order (authoritative after addendum 2)

| Rank | PR Bundle | Files Touched | Status |
|---|---|---|---|
| 1 | MOVE translate_trace_entry + ShipperMsg → lifecycle_redis.rs; ShipperMsg H2→H4 spec EDIT; arch-ban-shipper-literal fence | lifecycle_ports.rs, lifecycle_redis.rs, brief_state_stream.md, .cfdb/queries/ | RATIFIED |
| 2 | EDIT daemon.rs (SHA check pre-spawn); DELETE spawner.rs:168-179 + import; arch-ban-concrete-adapter-in-spawner fence; spawner.md spec EDIT | daemon.rs, spawner.rs, spawner.md, .cfdb/queries/ | RATIFIED |
| 3 | Fence PR: arch-ban-inline-container-name + arch-ban-inline-brief-label + arch-ban-podman-outside-spawner | .cfdb/queries/ | RATIFIED (fence-only, no code) |
| 4 | MOVE apply_terminal_ttl + delete_trace_and_body + TERMINAL_BRIEF_TTL_SECONDS → lifecycle_redis.rs; brief_state_stream.md EDIT | lifecycle_driver.rs, lifecycle_redis.rs, brief_state_stream.md | PARTIAL-CONTESTED (emit_terminal_verdict) |
| 5 | Doc comment EDIT reaper_ports.rs; Scar 4 wire-format doc comments | reaper_ports.rs, lifecycle_redis.rs | RATIFIED |
| 6 | RENAME projector → agent_state_projector; CREATE agent_state_projection.md | lib.rs, projector.rs, daemon.rs import, specs/concepts/ | RATIFIED |


---

## Addendum 3: final council convergence

All four lenses converged. This addendum closes all CONTESTED rows and records the authoritative dispositions.

### Spawner substrate — RESOLVED: KEEP + wait for DELETE

All lenses (clean-arch, solid, rust-systems, ddd) withdrew the split-now position. Authoritative disposition:

- No `spawner_port.rs`. No extraction of `Spawner` trait before `PodmanSpawner` DELETE.
- EDIT `spawner.rs:168-179`: delete `RedisStateProjector::new()` instantiation (after daemon.rs absorbs the SHA check, drain rank 2).
- Fence PR: land `arch-ban-inline-container-name`, `arch-ban-inline-brief-label`, `arch-ban-podman-outside-spawner` from `spawner.md §Fence-rule roadmap` as Stage B Phase 3. These are drain rank 3.
- EDIT `specs/concepts/spawner.md §PodmanSpawner`: add note that current co-location with `Spawner` trait is transitional per RFC #722 B2 — source of truth is the spec-prescribed DELETE when `LocalPodmanExecutor` absorbs `run_agent`.

### Substrate 4 — lifecycle_driver enforcement slot

Clean-arch lens proposes a cypher fence to bound Redis usage in `lifecycle_driver.rs`. After the drain (apply_terminal_ttl, delete_trace_and_body, TERMINAL_BRIEF_TTL_SECONDS moved to lifecycle_redis.rs), `lifecycle_driver.rs` should hold no raw Redis commands except via `emit_terminal_verdict`. The fence:

**`arch-ban-raw-redis-in-lifecycle-driver.cypher`** — ban `redis::cmd(`, `AsyncCommands`, and `ConnectionManager` references outside `emit_terminal_verdict` in `lifecycle_driver.rs` scope. Zero existing violations required post-drain (the drain removes the violations by moving the offending functions to lifecycle_redis.rs).

This fence is the Stage B Phase 3 enforcement for Substrate 4. It catches re-introduction of Redis calls into the policy driver.

The `emit_terminal_verdict` CONTESTED row is resolved: KEEP in `lifecycle_driver.rs`. The fence makes the exception explicit — one function in the driver module is permitted direct Redis access; everything else goes through the ports. The fence's allowed-exception comment documents `emit_terminal_verdict` by name as the single authorized bypass.

### Scar 4 wire format — resolved: doc EDIT only

No structural change to `ReaperSink::push_event`. The `BriefEvent`-wide port is correct; a narrower `ReaperEvent` would be a split-brain against the FSM input type. Doc EDIT only: `reaper_ports.rs::ReaperSink::push_event` doc comment cites the wire format contract explicitly.

---

## Authoritative final disposition table

| Rank | Substrate | Code Verb | Spec Edit | Fence | LOC | Status |
|---|---|---|---|---|---|---|
| 1 | EventSource/StateProjector (translate_trace_entry) | MOVE translate_trace_entry + ShipperMsg → lifecycle_redis.rs | MOVE ShipperMsg H2 → H4 under RedisEventSource in brief_state_stream.md | arch-ban-shipper-literal-outside-lifecycle-redis.cypher | <50 | RATIFIED |
| 2 | Spawner composition root (Scar 1) | EDIT daemon.rs: absorb SHA check + Failed-state write pre-run_agent; EDIT spawner.rs: DELETE RedisStateProjector instantiation + import | EDIT spawner.md §RunAgentCtx + §PodmanSpawner | arch-ban-concrete-adapter-in-spawner.cypher | <50 | RATIFIED |
| 3 | Spawner fence rules (roadmap) | none (fence-only) | EDIT spawner.md §PodmanSpawner: transitional note | arch-ban-inline-container-name + arch-ban-inline-brief-label + arch-ban-podman-outside-spawner | none | RATIFIED |
| 4 | lifecycle_driver retention helpers (Scar 2) | MOVE apply_terminal_ttl + delete_trace_and_body + TERMINAL_BRIEF_TTL_SECONDS → lifecycle_redis.rs; KEEP emit_terminal_verdict in lifecycle_driver.rs | EDIT brief_state_stream.md: TTL note; doc verdict-emit coupling | arch-ban-raw-redis-in-lifecycle-driver.cypher (emit_terminal_verdict exempted explicitly) | 50-200 | RATIFIED |
| 5 | ReaperSink/BriefInventory | EDIT reaper_ports.rs: module doc + push_event wire-format doc comment | none | none | <10 LOC | RATIFIED |
| 6 | projector.rs naming homonym (Scar 3) | RENAME projector.rs → agent_state_projector.rs; EDIT lib.rs + daemon.rs import | CREATE specs/concepts/agent_state_projection.md | graph-specs gate (automatic post-spec-PR) | <50 | RATIFIED |
| 7 | ProbeRunner | none | none | none | none | CLEAN |
| 8 | FSM driver / lifecycle_driver | none (cross-ref EDIT only) | EDIT brief_lifecycle.md §WalkConfig: add cross-ref to brief_state_stream.md | none | none | RATIFIED |

**NO_OP_* constants:** STAY in `lifecycle_ports.rs`. Not moved. Resolved in addendum 2.

**Spawner split:** DEFERRED until RFC #722 B2 DELETE. Resolved above.

**emit_terminal_verdict port:** KEEP in lifecycle_driver.rs; fence makes the exception explicit. Resolved above.

**ReaperEvent narrowing:** REJECTED. `BriefEvent`-wide port is correct; narrower type would split-brain against FSM input type. Resolved above.

---

*Council converged. Design ratified. Author-of-record: ddd-lens.*
