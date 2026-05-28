---
status: draft
author_council: council/reconciler/synthesis.md
code_landing_pr: null

---

<!--
aliases:
- "reaper"          # narrowed: the reaper is the reconciler's terminal-axis sweep, not a separate concept
- "absence-telemetry"
-->

# Reconciler

agentry's **absence-telemetry / brief-FSM-state-safety engine**. An
in-daemon `tokio` poll loop that holds DECLARED expectations about each
in-flight brief (its wall-clock budget, the freshness of its trace, the
presence of its `:state` key, and its FSM-desired next transition) and
fires on the **ABSENCE of a load-bearing transition** — "the thing that
should have happened didn't." Absence is itself a first-class signal,
and it can only be emitted BY THE CHECK (a poll), never by the absent
party: a dead container cannot push its own death. The reconciler is the
**superset of today's reaper** — the reaper's three detectors
(wall-clock, stale-trace, no-state) are the reconciler's first three
axes; the reconciler widens their outcomes from terminal-only
(`terminate orphan`) to FSM-advancing (`drive the brief toward its
declared next state`).

**Bounded context — part of `brief_state_stream`.** This concept is a
**sibling concept doc within the `brief_state_stream` bounded context**,
NOT a new context. It extends two invariants that context already owns:
`INV-brief_state_stream-derived-projection` (the state-stream is a
derived projection rebuildable from `trace + cursor`, so the reconciler
can always re-derive desired state) and
`INV-brief_state_stream-reaper-direct-terminal-write` (the
poll-driven sweep writes the terminal record directly through the
`StateProjector` port, independent of `projector_task` liveness,
reconciled by the Lua `TERMINAL_GUARD`). It is authored as a separate
file only because `/pre-council` does not overwrite the existing
`brief_state_stream.md`; the file boundary is NOT a context boundary.
Distinct from `monitoring` (which owns *observation* of the running
fleet — the Watchdog, agent index, dashboards); the reconciler owns
*repair* of the state substrate, and is a conformist consumer of
monitoring's connection-ownership invariant (see Context Mapping).

## ReconcileAxis

The closed set of detection axes. A closed enum, NOT an open strategy
registry.

`WallClock | StaleTrace | NoState | FsmAdvancement`

The first three are the reaper's existing pure detectors renamed
(`is_orphan` → `WallClock`, `is_trace_orphan` → `StaleTrace`,
`is_no_state_orphan` → `NoState`). `FsmAdvancement` is net-new — the
absence of the FSM-desired next transition.

**`NoState` is a secondary-substrate axis, not a per-record peer.** The
first two detectors evaluate a `BriefStateRecord` in one per-record pass
(`process_record`); `NoState` is a separate sweep over a *different*
key-set (`SCAN agentry:brief:*:body`, keep ids with no `:state`) and has
no `BriefStateRecord` to evaluate — it detects the *absence* of one
(origin #748, threshold deliberately generous to never race a live
intake). The closed enum unifies the three at the *engine/outcome* level
(one `ReconcileOutcome` vocabulary), NOT at the iteration-substrate
level; an implementation keeps the dual substrate.

**`FsmAdvancement` has two build dependencies that do not exist on
`develop` today** — the only axis that is not a rename of working code:

1. `brief_lifecycle.md ## DesiredAdvancement` — a pure
   `desired_next(state, walk_config, entry_node) -> AdvancementView`
   (`Settled | OwedAdvance { target: NodeId } | AwaitingInbound { nodes:
   Vec<NodeId> }`), the *inverse* of the existing forward
   `compute_ready`/`inbound_satisfied`. It runs `decide` per downstream
   of the current frontier: a `Pass`-able downstream the walker has not
   advanced to is `OwedAdvance`; all-`Wait` is `AwaitingInbound`. This
   belongs to the lifecycle context (it is a pure derivation over the
   same `(state, walk_config, entry_node)` tuple `handle` already
   takes), authored additively the way `decide` was in #396a *before*
   the walker consumed it. `AdvancementView` is **transient — NOT
   `Serialize`/`Deserialize`** (parallel to `Decide`): it is a derived
   reconciler-facing projection, never persisted, so it cannot leak into
   `BriefStateRecord` (which stays the sole persisted projection).
2. `brief_state_stream.md` `BriefInventory::walk_topology(brief_id) ->
   Option<(WalkConfig, NodeId)>` — re-derived via `build_walk_config` +
   `derive_entry_node`, never cached or forked. The current
   `BriefInventory` surfaces a record but **not** the topology, so the
   reconcile loop cannot compute `desired_next` without this.

`FsmAdvancement` drift is the *divergence* between the derived
`OwedAdvance` target and the brief's actual `Walking.node_id` — NOT
elapsed wall-clock (that is `WallClock`'s job; the two axes are
distinct). Until both dependencies land, the `FsmAdvancement` arm is a
**no-op** behind the three terminal-axis detectors; `desired_next` MUST
land before any caller. This keeps the alpha reconciler shippable as the
reaper-superset while the FSM-advancing capability follows.

WHY closed-enum: compiler-exhaustive (a new axis forces every match arm
to be revisited) and cfdb-fenceable (the axis set is statically
enumerable). An open `Box<dyn ReconcileStrategy>` registry would hide
which axes exist behind a dyn-dispatch boundary that no static check can
enumerate — forbidden by agentry's closed-match doctrine
(`dreaming.md` closed-`Trigger`-set / no-skipped-arm rule).

## ReconcileOutcome

The result of evaluating one brief against one axis. An enum, not a
`bool`.

`Healthy | Terminated { reason: Reason } | Advanced { to: BriefState } | Skipped { cause }`

- depends on: BriefState
- depends on: Reason

WHY: a `bool` cannot distinguish *advanced* from *terminated* from
*not-mine-to-touch*. `Terminated` carries the terminal `Reason` (the
reaper's existing outcome). `Advanced` carries the non-terminal
`BriefState` the FSM was driven to (the net-new outcome). `Skipped`
carries its `cause` — `verdict-emitted` (idempotent no-op),
`operator-gated` (a `Walking { run_data: OperatorDecision }` node is
legitimately quiet), or `not-my-node-class` (partitioning seam, see the
node-class prose note below).

## ReconcilerTask

The in-daemon `tokio` task — one long-lived `run` spawned at daemon
boot, mirroring the reaper's `run`. It **unifies the reaper**: there is
no second poll loop. It owns a dedicated `ConnectionManager` (never
shared with a blocking `XREAD` reader, per the conformist Context
Mapping below).

- depends on: ReconcileAxis
- depends on: ReconcileOutcome
- depends on: SubstrateProbe
- depends on: ReconcilerSink

## SubstrateProbe

The read/detection complement to the kill *effect*. A port whose
adapter shells `podman ps`, replacing the infra leak currently
open-coded in `reaper_redis.rs::kill_containers`. Zero infra types in
the signature; aligned with the #722 executor-port boundary (a *read*
port distinct from the executor's *spawn/kill effect* surface).

```rust
pub trait SubstrateProbe {
    async fn container_alive(&self, brief_id: &BriefId) -> Result<bool, ProbeError>;
}
```

- returns: Result<bool, ProbeError>

## StateVersion

A `u64` carried on `BriefStateRecord`, `#[serde(default)]`. Incremented
per `LUA_PROJECTOR_WRITE` success. Version `0` = unversioned (a record
written before the field existed, or a bootstrap write).

WHY: brief-local optimistic concurrency, NOT a global ledger sequence.
Sourcing it from a B8 amendment-ledger sequence would couple every
`:state` write to a not-yet-built ledger and invert the dependency
direction. A local `u64`, `#[serde(default)]` so pre-existing records
deserialize to `0`, is sufficient and decoupled (no B8 coupling).

## StateVersionGuard

A **second inline guard branch added to the existing
`LUA_PROJECTOR_WRITE` script body** (`lifecycle_redis.rs`, origin
#246/691948d; terminal branch added #969). `TERMINAL_GUARD` is NOT a
separately-named composable Lua unit — it is one `if existing_terminal
and not incoming_terminal then return redis.error_reply(...)` branch
inside that single script. `StateVersionGuard` is a sibling branch in
the same script: it reads the existing record's `version`; rejects a
write whose `existing_version != expected_version` **only when**
`expected_version != 0` (version-0 bypass — see
`INV-reconciler-cas-migration-window`). On rejection it returns
`redis.error_reply('VERSION_GUARD ...')`, surfaced as the new
`StateProjectorError::VersionGuardRejected` variant (added to the
existing error enum at `lifecycle_ports.rs`, alongside `Backend`,
`LuaFailed`, `TerminalGuardRejected` — NOT a new error type).

- returns: StateProjectorError

WHY: `TERMINAL_GUARD` enforces terminal-monotonicity only (no
non-terminal write over a terminal record). CAS enforces general
per-version optimistic concurrency. They are DISTINCT checks that run as
two branches of the one atomic `EVALSHA` — CAS does not replace
`TERMINAL_GUARD`, it runs alongside it. **The guard topology, stated
precisely** (verified against `lifecycle_driver.rs` `742d1bf`):

1. Lua `TERMINAL_GUARD` — rejects a non-terminal write over a terminal
   record. It does NOT block terminal→terminal (a `Shipped` record can
   today be overwritten by a `Failed`).
2. Lua `StateVersionGuard` (CAS, this concept) — once `expected_version
   != 0`, this is the SOLE general **cross-writer** lost-update AND
   terminal→terminal (Shipped-downgrade) protection: a stale
   `expected_version` is rejected, so a second writer cannot clobber a
   record advanced by the first. Co-atomic with `TERMINAL_GUARD` in one
   `EVALSHA`, no interleave window.
3. The `742d1bf` Rust gate is NOT a cross-writer Shipped-downgrade
   guard. It is a **single-task orphan-exit liveness guard**: on
   `projector_task` error-exit it writes `Failed{DaemonError}` only if
   the *dying task's own in-memory* `state` is `Submitted|Walking`
   (`matches!`), so the task's best-effort orphan write cannot clobber a
   terminal it already reached in-memory. It reads the in-memory state,
   never the persisted `:state`, so it gives NO protection against a
   different writer (reconciler / resumed projector / team-aggregate).

`INV-reconciler-idempotent-republish` therefore relies on CAS +
`TERMINAL_GUARD` + the SETNX verdict gate — NOT on the Rust liveness
gate. A writer that needs cross-writer Shipped-downgrade safety MUST
pass a correct `expected_version` (the CAS path); it cannot lean on the
`742d1bf` gate, which does not see other writers. Reading the Rust gate
as cross-writer protection would re-open the #969 walking→failed→walking
race from the Shipped-downgrade side.

## ReconcilerSink

The reaper-side write port. Widens the reaper's existing `ReaperSink`
(`reaper_ports.rs`) — keeps `terminate_orphan` (the existing terminal
write, signature unchanged: `&mut self, brief_id, reason`) and adds
`advance_state` (the net-new non-terminal CAS-guarded write).

```rust
pub trait ReconcilerSink {
    // Unchanged from ReaperSink — the existing terminal write. Returns
    // () (best-effort terminal write, errors logged) per the inherited
    // ReaperSink contract.
    async fn terminate_orphan(&mut self, brief_id: &BriefId, reason: Reason);
    // Inherited from ReaperSink, signature unchanged — best-effort
    // container kill on terminal disposition. The *alive-check* it
    // currently open-codes (`podman ps`) moves to `SubstrateProbe`; the
    // kill *effect* stays here. NOT dropped by the rename.
    async fn kill_containers(&mut self, brief_id: &BriefId);
    // Net-new: non-terminal, CAS-guarded.
    async fn advance_state(
        &mut self,
        id: &BriefId,
        record: BriefStateRecord,
        expected_version: u64,
    ) -> Result<(), StateProjectorError>;
}
```

- implements: production adapter in `reaper_redis` (renamed `reconciler_redis`)
- depends on: BriefStateRecord

**Cursor parameter.** `StateProjector::write(record, last_trace_id)`
advances the projection cursor as part of its `EVALSHA`. The reconciler
is poll-driven, NOT a trace-stream `XREAD` reader, so it has no incoming
trace event to source `last_trace_id` from. `advance_state` therefore
re-reads the brief's *existing* cursor (the `last_trace_id` already
persisted) and threads it back into `StateProjector::write` unchanged —
the advance moves `:state` and `version`, NOT the trace cursor. The
reconciler MUST NOT invent or fabricate a trace id; cursor monotonicity
stays owned by the live projector path.

**Not a third write surface — delegates to `StateProjector`.**
`brief_state_stream` owns the one canonical `:state` write port,
`StateProjector` (`lifecycle_ports.rs`), whose `RedisStateProjector`
adapter is the sole executor of `LUA_PROJECTOR_WRITE`. `ReconcilerSink`
is the reaper-*facing* port: both `terminate_orphan` and `advance_state`
route the actual `:state` mutation through `StateProjector` /
`LUA_PROJECTOR_WRITE` (with `TERMINAL_GUARD` + the new
`StateVersionGuard`), exactly as today's reaper `terminate_orphan`
already calls `RedisStateProjector::write`. It MUST NOT open-code a raw
`SET` or a parallel Lua script. Error type is therefore
`StateProjectorError`, not an invented `SinkError`. This avoids a
split-brain: `ReconcilerSink` and `StateProjector` are NOT two competing
write boundaries — one delegates to the other.

WHY `expected_version: u64` is **non-optional**: CAS must be visible at
the type level. An `Option<u64>` would let a caller forget the guard and
silently fall back to an unguarded write; a required `u64` (with `0`
meaning "bypass during the migration window") forces every caller to
state its concurrency expectation explicitly.

**INV-reconciler-sink-asymmetric-error-discipline.** The two methods
have deliberately asymmetric error contracts and a caller MUST honour
both: `terminate_orphan` returns `()` — best-effort, errors swallowed
and logged (inherited `ReaperSink` semantics; safe because
`TERMINAL_GUARD` makes the terminal write idempotent and the FSM will
not re-enter a terminated brief). `advance_state` returns
`Result<(), StateProjectorError>` and its `VersionGuardRejected` MUST be
surfaced and handled — it signals a lost CAS race, and the correct
response is to **abandon this tick's advance and re-derive next tick**
(the brief moved under us), NEVER to retry with a stale
`expected_version` or fall back to an unguarded write. Treating a
non-terminal advance failure as best-effort (the way a terminal write
is) would silently drop a real state divergence — the inverse of the
idempotency the reconciler exists to guarantee.

#### Context Mapping (not enforced by graph-specs)

- pattern: conformist
- upstream: monitoring
- downstream: reconciler
- rationale: the reconciler adopts `monitoring.md:135`'s
  connection-ownership invariant verbatim — a continuous non-blocking
  sweeper MUST obtain its own dedicated `ConnectionManager` and never
  share it with a continuous blocking `XREAD` reader, or its sweeps get
  client-side-serialized behind the in-flight block. The reconciler
  conforms to monitoring's model rather than negotiating a shared
  kernel; the invariant is monitoring's to define and the reconciler's
  to obey.

- pattern: published_language
- upstream: registry
- downstream: reconciler
- rationale: the reconciler reads `NodeClass` + `NodeId` (registry's
  published language) for node-partitioning. The read is strictly
  read-only — partition *enforcement* is the #1354 multi-Captain seam,
  not an alpha concern — so a published-language consumer relationship
  (not a shared kernel) is correct: the reconciler depends on registry's
  stable wire-form vocabulary without co-owning it. (NodeClass is today
  validator-exemption-only published metadata; the NodeClass-keyed
  reattach once promised by #495 never shipped — #495 closed with
  `RunData`-keyed reattach — so the partition seam is owned by #1354, not
  a closed issue.)

#### Operational invariants (not enforced by graph-specs)

- **INV-reconciler-idempotent-republish.** Re-running the reconciler
  against an already-reconciled brief is a no-op: the same tick re-run
  produces no duplicate terminal write, no duplicate verdict, no version
  skew. Enforced by the composition of CAS (`StateVersionGuard`) +
  `TERMINAL_GUARD` + the SETNX-gated verdict emit. **WHY:** this is the
  make-or-break fleet-safety property — the reconciler writes to *live*
  briefs, and a non-idempotent re-run corrupts the state of a brief that
  is still executing.

- **INV-reconciler-no-escape-from-terminal-accounting.** An `Advanced`
  (non-terminal) write MUST NOT let a brief dodge the terminal-accounting
  contract that intake-reject #625 relies on. Advancing a brief through
  the FSM is legitimate; advancing it in a way that loses the eventual
  obligation to record a single terminal outcome is not. **WHY:** the
  permit-release + intake-accounting cascade is gated on a brief reaching
  exactly one terminal state; a non-terminal advance that severs that
  obligation re-opens the intake-stall scar (#1298) from the other side.

- **INV-reconciler-degrades-to-detection-latency-not-loss.** Under flood
  (many stalled briefs at once) the reconciler does MORE ticks, never
  DROPS a brief. Each tick is a full re-scan of the in-flight set; a
  brief missed this tick is caught next tick. **WHY:** the absence-net
  must be exhaustive — a brief silently skipped is a zombie holding a
  permit forever, which is exactly the failure the reconciler exists to
  prevent. Backpressure manifests as latency, never as loss.

- **INV-reconciler-dedicated-connection.** The `ReconcilerTask` obtains
  its own `ConnectionManager` via `redis_io::connect` and never shares
  it with a blocking `XREAD` reader. **WHY:** conformist adoption of
  `monitoring.md:135` — a shared connection serializes the sweep behind
  any in-flight blocking read, defeating the poll's liveness guarantee.

- **INV-reconciler-tick-cadence-bounds-detection-window.** The poll
  interval is a fleet-safety knob: it bounds the worst-case window
  between a brief stalling and the reconciler noticing. It is a source
  `const`, not a ratchet / baseline / allowlist. **WHY:** detection
  latency is a deliberate operational tradeoff (sweep cost vs. window
  tightness); it is tuned by editing the constant in a reviewed change,
  not accreted via a per-environment override file.

- **INV-reconciler-no-raw-state-set.** No component writes the
  `agentry:brief:{id}:state` key via a raw `conn.set`. Every write goes
  through the `StateProjector` port so CAS + `TERMINAL_GUARD` cover it.
  Writers 5 & 6 — `daemon_resume::mark_failed:361` and
  `intake_validation::emit_intake_reject:732` — migrate through
  `StateProjector`. enforced-by candidate:
  `arch-ban-raw-set-to-state-key.cypher`. retire-when: never (this is a
  permanent contract). **WHY:** a raw `SET` bypasses both guards,
  re-opening the lost-update and terminal-override races CAS exists to
  close.

- **INV-reconciler-cas-migration-window.** Version `0` bypasses the CAS
  guard until writers 5 & 6 have migrated through `StateProjector` and
  all live records carry a non-zero version. **Concrete close
  trigger** (the bypass is dropped — `expected_version == 0` becomes a
  rejected write — only when BOTH hold): (1) the
  `arch-ban-raw-set-to-state-key.cypher` fence is green on `develop`
  (no raw `:state` `SET` remains, i.e. writers 5 & 6 are gone), AND
  (2) a sweep confirms zero live `:state` records carry `version == 0`.
  Until both, the bypass stays. **WHY:** a hard cutover would reject
  legitimate writes against records created before the `version` field
  existed; the bootstrap window lets the field roll in via
  `#[serde(default)]` without a flag-day rejection storm. The two-part
  trigger makes "migration complete" observable rather than asserted.
  **Abandoned-record caveat:** a permanently-`version`-0 dead-brief
  record (one never rewritten through `StateProjector` again) keeps
  condition (2) false indefinitely, holding the bypass open. The
  version-0 sweep MUST therefore be paired with terminal-cleanup TTL/DEL
  (`cleanup_failed_brief` / `cleanup_shipped_no_op_brief`, 30-day TTL per
  `brief_state_stream.md`) so abandoned records age out rather than
  pinning the window. This is detection-latency, never loss — the bypass
  staying open longer only delays CAS becoming mandatory; it never drops
  a brief.

NodeClassPredicate is a SEAM, not a v1 type: the alpha reconciler runs a
single-element reconcile-all predicate (this daemon reconciles every
brief). The multi-Captain node-class filter ("this daemon owns
reconciling briefs whose entry node is in node-class X") is deferred to
**#1354**. (It was originally deferred to "#495-beta wiring
`registry.md ## NodeClass` into per-node reattach policy" — but #495
closed shipping `RunData`-keyed reattach, NOT NodeClass-keyed, so that
target is dead; #1354 is the new owning issue.) The alpha spec leaves
only the seam — the `Skipped { cause: not-my-node-class }` outcome
variant — so the partition can be added later without reshaping
`ReconcileOutcome`.

The per-project semaphore permit — whose non-release is the intake-stall
cascade the reconciler ultimately repairs — is an implementation detail
of brief admission, NOT a reconciler spec concept. The reconciler drives
a stalled brief terminal so the permit releases through the existing
admission gate; it does not own, model, or mint the permit. There is
deliberately no `## Permit` heading.

#### Build obligations (carried into the implementing brief)

The verbs of the brief that lands this concept MUST include, or the
mechanical reviewer will reject as incomplete:

- **`StateProjectorError::VersionGuardRejected` is a breaking enum
  addition.** The enum is NOT `#[non_exhaustive]`; adding the variant
  fails every existing exhaustive `match` on it. The brief MUST audit
  all `match StateProjectorError` call sites and add the arm — and MUST
  NOT silence the failure by adding `#[non_exhaustive]` (that would hide
  the new rejection path from callers, violating the closed-match
  doctrine). The compile failure is the desired forcing function.
- **`BriefStateRecord.version: u64` MUST carry `#[serde(default)]`**
  (not `Option<u64>`) so pre-existing records deserialize to `0`; the
  struct has no `#[serde(deny_unknown_fields)]`, so the addition is
  back-compatible.
- **`BriefInventory::walk_topology` MUST also extend the
  `Box<dyn BriefInventory>` forwarding impl** (`reaper_ports.rs`), or
  `Box<dyn BriefInventory>` stops satisfying the trait at the
  composition root.
- **`desired_next` lands in `brief_lifecycle.md ## DesiredAdvancement`
  BEFORE any `FsmAdvancement` caller** (the no-op-until-deps rule
  above), authored as a pure fn — no I/O — like `decide`.
