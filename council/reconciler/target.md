# Council target — the reconciler concept

**Author:** Captain (Claude Opus 4.7), session 2026-05-28
**Status:** Pre-council framing. This is the council's INPUT, NOT the
spec. The /grill-me + 7-lens council produces the canonical
`specs/concepts/reconciler.md`; this document frames what is SETTLED
(do not re-deliberate) and what is OPEN (the lenses' actual job).
**Date prepared:** 2026-05-28
**Loop step:** Step 2 (TeamCreate council) of
`docs/architectural-control-loop.md`. The settled-design conversation
(Step 1, /grill-me) is captured in session memory
`a0-session:2026-05-28-reconciler-shape-converged`.

---

## 0. One-paragraph thesis

The reconciler is agentry's **absence-telemetry engine**: a component
that holds DECLARED expectations about a brief (its FSM-desired next
transition, its wall-clock budget, its topology DAG fan-out) and fires
when the *actual* state is absent — "the thing that should have
happened didn't." Absence is itself a first-class signal, and it can
only be emitted BY THE CHECK (a poll), never by the absent party — a
dead container cannot push its own death. The reconciler is **the
reaper, generalized**: today's `reaper_ports.rs` / `reaper_redis.rs`
already does exactly this on three axes (wall-clock budget, stale
trace, no-state residue) by writing terminal `:state` directly through
the `StateProjector` port. The reconciler is the structural
generalization of that pattern from "detect orphans, terminate them"
to "detect any absent load-bearing transition, drive the FSM toward
its declared next state."

---

## 1. The scar — why this concept exists

The **brief-FSM-state-stall bug family**: #1251 / #1298 / #1261 /
#1313. The mechanism, recurring across all four:

1. A brief's `projector_task` (the per-brief push consumer,
   `lifecycle_driver::projector_task`) dies — on a non-transient Redis
   error after `PROJECTOR_NEXT_MAX_ATTEMPTS` (5) retries
   (`lifecycle_driver.rs:39`) — and is never respawned. OR the brief's
   container exits silently without emitting its terminal `Done` event.
2. The brief's `agentry:brief:{id}:state` key freezes in a
   non-terminal value (`Submitted` or `Walking`). The trace stream that
   the dead `projector_task` was reading is now read by nobody, so any
   event XADDed to it (including a reaper's `BudgetExhausted`) lands on
   a stream with no consumer.
3. The frozen brief holds a project-semaphore permit. The permit is
   never released because release is gated on terminal transition.
4. The held permit cascades to **intake stall** (#1298): new briefs
   cannot mint because the permit pool is exhausted by zombies.

**Acute version: FIXED.** Two commits closed the acute family:

- `742d1bf` — translator silent-drop fix + the `projector_task`
  orphan-guard. The orphan-guard (`lifecycle_driver.rs:118-139`,
  `:236-269`) ensures that *every* `Err` exit from the FSM drive loop
  writes a terminal `Failed { DaemonError }` before the task detaches,
  instead of leaving the brief frozen non-terminal.
- `c4e027b` — the reaper's **direct terminal write**. The reaper no
  longer relies on a running `projector_task` to consume its
  `BudgetExhausted` trace event; it writes the terminal `:state`
  directly through the `StateProjector` port
  (`reaper_redis.rs:436-485`, `terminate_orphan`), reconciled with any
  live projector by the Lua `TERMINAL_GUARD`.

Both prerequisites verified landed; issues #1251/#1298/#1261/#1313 all
closed.

**The reconciler is the STRUCTURAL GENERALIZATION of those
point-fixes.** The acute fixes hardened two specific absence-detection
paths (FSM-loop-Err and wall-clock-budget). The reconciler asks: what
is the *general* shape of "a load-bearing transition that should have
fired but didn't," and what is the one component that owns detecting
and repairing it? Today that detection is scattered across the reaper
(three sweeps), the projector orphan-guard, and `daemon_resume` (boot
scan). The reconciler unifies them under one declared-expectation model.

---

## 2. The converged shape — SETTLED (lenses ratify + sharpen, do NOT re-open)

These were resolved in the /grill-me design conversation. The council
**ratifies + sharpens these into a canonical spec; it does NOT
re-deliberate them.** Each is marked **SETTLED**.

- **SETTLED — Absence-telemetry framing.** The reconciler holds
  DECLARED expectations and fires on their absence. "Absence is a
  signal." The signal is emitted by the check, never by the absent
  party (watchdog-timer / dead-man's-switch generalized). This targets
  the failure class that pure event-monitoring is blind to *by
  definition* — silent death, stalled brief, reviewer-that-never-fired.

- **SETTLED — In-daemon, a `tokio` task in `orchestratord`.** NOT a
  separate container, NOT an LLM agent. A dedicated reconciler
  container reintroduces who-watches-the-watchman regress (it can die
  silently too → still needs a poll under it) and re-centralizes what
  the fleet model rejected. The reconciler is "the reaper,
  generalized," and the reaper is already an in-daemon side task
  (`reaper_ports::run`, spawned at daemon boot).

- **SETTLED — Hybrid push + poll.** Consume the push events already on
  the trace stream (fast path = the projector pattern, already exists)
  AND poll for absence. The poll is **irreducible**: a dead container
  cannot emit its own death; the poll is the mechanism that converts
  silence into a signal. agentry already half-has this split
  (projector = push fast-path + reaper = poll absence-net); the
  reconciler unifies and generalizes them.

- **SETTLED — Writes go through the `StateProjector` port,
  CAS-guarded.** Add a `STATE_VERSION_GUARD` to `LUA_PROJECTOR_WRITE`
  and a `version` field to `BriefStateRecord`. Writers 5 & 6 (the two
  raw-`SET` bypassers, see §3 archaeology) migrate through the port so
  CAS covers them. NOTE for the rust-systems lens: today's guard is
  `TERMINAL_GUARD` (terminal-vs-nonterminal monotonicity only); CAS
  generalizes it to per-version optimistic concurrency. The two are NOT
  the same fence — see the OPEN concurrency question §4.

- **SETTLED — Expectations are DECLARED, not learned.** Sourced from
  `max_wall_seconds` (brief budget) and the topology DAG (the
  FSM-desired next transition). NOT learned baselines / pattern-of-life.
  The PHOSPHENE learned-baseline / Bayesian-fusion / predictive-cortex
  approach is rejected as over-engineering (see §5 prior art).

- **SETTLED — `projector_task` becomes a best-effort accelerator; the
  reconciler is the load-bearing recovery path.** Today `projector_task`
  is load-bearing (its death is the scar's root cause). The shape
  inverts: the push consumer accelerates the common case, the
  reconciler's poll guarantees liveness.

> **Council instruction:** these six are SETTLED. Do NOT spend a round
> re-arguing push-vs-poll, in-daemon-vs-container, or
> declared-vs-learned. Lenses that re-open a SETTLED item without new
> evidence are out of scope; lenses that find a *contradiction between
> a SETTLED item and the archaeology in §3* MUST surface it (that is
> exactly what the council is for — see §6 archaeology contradictions).

---

## 3. Archaeology — what exists today (cite at file:line)

> **Read every file below before authoring a lens verdict.** The
> converged shape in §2 was written from a session save; §6 records
> where the live code has already moved past it.

### 3.1 The reaper — the pattern the reconciler generalizes

`crates/orchestrator-runtime/src/reaper_ports.rs` — the port surface +
pure detection logic. KEY FINDING: the reaper is **already** a
multi-axis absence detector, not the single-axis wall-clock reaper the
converged shape assumes.

- `BriefInventory` trait (`:116-180`) — the READ port. Yields every
  in-flight `BriefStateRecord` (`list_state_records`), reads declared
  budget (`read_max_wall_seconds`), trace age (`last_trace_event_age`),
  body age (`body_age_seconds`), no-state residue ids
  (`list_no_state_orphan_ids`), and terminal idempotency
  (`verdict_emitted`). This IS the "declared expectation + actual
  state" read surface a reconciler needs.
- `ReaperSink` trait (`:186-246`) — the WRITE port.
  `terminate_orphan` (`:243`) is the direct terminal `:state` write;
  `push_event`, `kill_containers`, `delete_orphan_keys` are the
  side-effects.
- Three pure detectors: `is_orphan` (wall-clock budget, `:67`),
  `is_trace_orphan` (stale trace, `:89` — note it already special-cases
  `Walking { run_data: OperatorDecision }` as legitimately quiet),
  `is_no_state_orphan` (`:107`).
- `run` (`:313`) + `tick` (`:367`) — the poll loop. `tick` runs the
  state-record sweep then the no-state sweep. `process_record`
  (`:402`) is the per-brief detection cascade (verdict-emitted →
  wall-clock → stale-trace), short-circuiting on first reap.
- Constants: `REAPER_INTERVAL_SECONDS = 30` (`:30`),
  `STALE_TRACE_THRESHOLD_SECONDS = 600` (`:49`),
  `NO_STATE_ORPHAN_THRESHOLD_SECONDS = 3600` (`:59`),
  `DEFAULT_WALL_CLOCK_SECONDS = 1800` (`:36`),
  `REAPER_AGENT_ID = "wall-clock-reaper"` (`:41`).

`crates/orchestrator-runtime/src/reaper_redis.rs` — the production
adapters.

- `RedisInventory` (`:23`) — SCAN-pages `agentry:brief:*:state`, walks
  body JSON to `budget.max_wall_seconds`, reads trace age via `XINFO
  STREAM` `last-generated-id`.
- `RedisReaperSink::terminate_orphan` (`:436-485`) — **THE direct
  terminal-write path.** It constructs a `Failed` record and writes it
  through a per-call `RedisStateProjector` (`:451-453`), NOT a raw
  `SET`. Handles `TerminalGuardRejected` as an expected idempotent
  race (`:460-468`). Emits the verdict via the SETNX-gated
  `emit_terminal_verdict` (`:478`). `kill_containers` (`:360`) shells
  `podman ps --filter label=agentry.brief={id}` then `podman kill`
  per match — this is the **substrate-probe** the clean-arch lens must
  classify (§4).

### 3.2 The state-write substrate — what CAS extends

`crates/orchestrator-runtime/src/lifecycle_redis.rs`:

- `LUA_PROJECTOR_WRITE` (`:175-194`) — the atomic three-key write
  (state_log XADD, state SET, cursor SET). It **already carries
  `TERMINAL_GUARD`** (`:176-189`): reads existing `:state`, decodes
  both kinds, rejects a non-terminal write over a terminal record with
  `redis.error_reply('TERMINAL_GUARD ...')`. The CAS work EXTENDS this
  script with a `version` compare-and-set — it does not invent the
  guard pattern.
- `RedisStateProjector::write` (`:210-280`) — lazy `SCRIPT LOAD` +
  `EVALSHA`, maps the Lua error reply into
  `StateProjectorError::TerminalGuardRejected { existing_state_kind,
  attempted_state_kind }` (`:264-272`). The CAS variant adds a
  version-mismatch error arm here.
- `read_brief_state` (`:303-322`) — the symmetric reader for the
  `:state` key. The reconciler's "actual state" read uses this (or the
  reaper's `list_state_records`).
- Precedent for a second Lua atomic guard: `LUA_DOL_EMIT_ATOMIC`
  (`:502-509`) — `SET NX EX` + `XADD` under one EVAL. Shows the
  established shape for adding atomicity to a multi-write.

### 3.3 The push fast-path

`crates/orchestrator-runtime/src/lifecycle_driver.rs`:

- `projector_task` (`:91-117`) — the per-brief push consumer. Pulls
  `BriefEvent`s from an `EventSource`, walks
  `orchestrator_types::lifecycle::handle`, writes via `StateProjector`.
- `PROJECTOR_NEXT_MAX_ATTEMPTS = 5` (`:39`) +
  `projector_next_backoff` (`:45`) — the retry budget whose exhaustion
  is the scar's death point.
- The **orphan-guard** (`742d1bf`, `:118-139` + the terminal write at
  `:236-269`) — every `Err` exit now writes terminal `Failed {
  DaemonError }` before the task detaches. This is one of the
  point-fixes the reconciler generalizes.

### 3.4 The two raw-SET writers that bypass the port (writers 5 & 6)

These MUST migrate through the `StateProjector` port for CAS to cover
all `:state` writers.

- `crates/orchestrator-runtime/src/daemon_resume.rs::mark_failed`
  (`:339`) — boot resume scan. Writes `Failed {
  DaemonRestartedDuringExecution }` via **raw `conn.set`**
  (`:361`), then best-effort XADDs `:state_log`. This is **writer 5**.
- `crates/orchestrator-runtime/src/intake_validation.rs::emit_intake_reject`
  (`:684`) — every intake-reject gate. Writes `Failed { IntakeRejected
  { kind } }` via **raw `conn.set`** (`:732`). This is **writer 6**.

The full writer census the council should treat as the CAS migration
scope (the canonical "who writes `:state`" set):
1. `projector_task` (via port) — push fast-path.
2. reaper `terminate_orphan` (via port) — already migrated.
3. `brief_execution_driver::write_team_terminal_state` (via port) —
   team-aggregate terminal (cited in `reaper_ports.rs:225`).
4. boot-resume re-projection (via port, the live projector path).
5. `daemon_resume::mark_failed` (RAW SET — migrate).
6. `intake_validation::emit_intake_reject` (RAW SET — migrate).

### 3.5 The claim primitive — seed for node-partitioned reconciliation

`crates/orchestrator-runtime/src/fleet_idle_tracker.rs`:

- `claim_emission_window` (`:158-183`) — the `SET NX EX` claim pattern
  via `redis_io::set_nx_ex(conn, PENDING_FLAG, "1", idle_seconds)`,
  returning `ClaimOutcome { Claimed | AlreadyClaimedByPeer | Failed }`
  (`:151`). This is the seed primitive if the council chooses a
  single-writer claim over CAS for the node-partitioned future (§4
  concurrency fork).

### 3.6 Specs

`specs/concepts/brief_state_stream.md` — the bounded context that
**owns the durable storage substrate behind the FSM** ("ratified",
code-landing L.2 #246).

- `INV-brief_state_stream-derived-projection` (`:108`) — "the
  state-stream is a DERIVED projection; `(trace + cursor)` is
  sufficient to rebuild it." This is the epistemic foundation the
  reconciler rests on: it can always re-derive desired state.
- `INV-brief_state_stream-reaper-direct-terminal-write` (`:151-169`) —
  **CRITICAL.** This invariant ALREADY EXISTS and already says the
  reaper "writes the terminal record **directly through the
  `StateProjector` port**, independent of `projector_task` liveness …
  reconciled by the Lua `TERMINAL_GUARD`." The converged shape's claim
  that the reaper does a raw "direct terminal-write" bypassing the port
  is contradicted (see §6). The reconciler EXTENDS this invariant.
- `StateProjector` / `EventSource` ports (`:53`, `:189`),
  `BriefStateRecord` (the type that gains the `version` field),
  `StateProjectorError` (`:198`), `INV-...-atomic-cursor-persist`
  (`:103`), `INV-...-terminal-only-verdict-emit` (`:129`),
  `INV-...-hard-cutover-deploy` (`:146`).

`specs/concepts/monitoring.md` — the context that owns *observation of
the running fleet* (the Watchdog, the SQLite agent index, AgentRow,
Selectors). The reaper's three passes are documented here
(`:120-145`). The **connection-ownership invariant** (`:135-145`) is
load-bearing for ANY new poll loop: a continuous non-blocking sweeper
MUST NOT share a `ConnectionManager` with a continuous blocking
`XREAD` reader, or its sweeps get client-side-serialized behind the
in-flight block. The reconciler MUST obtain its own dedicated
connection via `redis_io::connect`. **The council must decide whether
the reconciler sits inside `monitoring` (observation) or
`brief_state_stream` (state substrate) — see §4 ddd.**

`specs/concepts/registry.md ## NodeClass` (`:191-199`) — the partition
key. Wire-form is a bare string newtype (not a Rust enum) so classes
are addable by editing topology JSON. The literal `"operator_gated"`
exempts a node from single-terminal accounting. **Read-only in alpha
(#494); beta (#495) wires it into per-node reattach policy** — this is
the multi-Captain partitioning territory the reconciler's
node-partition question (§4) lands in. `## NodeId` (`:201-210`) keys
the `Walking` evidence multiset.

`specs/concepts/brief_lifecycle.md` — the FSM + `BriefEvent` variants
(the "desired state" the reconciler compares against). NOTE: the
phase-enum collapse from #397 has **landed** — the state is now
`BriefState::Walking { evidence: BTreeMap<NodeId, EventVerdict>,
run_data, retry }` (visible in `reaper_ports.rs:92`,
`registry.md:207-210`, `brief_lifecycle.md:1058-1071`). The reaper
already pattern-matches `Walking { run_data: RunData::OperatorDecision
}`. The reconciler's "FSM-desired next transition" is computed from
`(Walking.evidence, topology DAG, trace)`.

---

## 4. The OPEN questions — what the council actually decides

These are the council's job. Each is tagged with the lens(es) that
own it.

### Q1 — Bounded-context placement (ddd-specialist)

Does the reconciler **EXTEND `brief_state_stream`** (which already owns
the state substrate, `INV-derived-projection`, and
`INV-reaper-direct-terminal-write`), **EXTEND `monitoring`** (which
owns fleet observation + already documents the reaper's three passes +
the connection-ownership invariant), or is it a **new bounded
context**? The H1 prose of both candidates is in §3.6 — read them.

**Homonym risk (ddd MUST adjudicate):** three things touch `:state` —
the **reaper** (poll, terminal-only), the **reconciler** (poll +
push, all transitions), the **projector** (push, all transitions). Are
these three names for one concept, two, or three? The "reaper
generalized" framing (§2, §6) suggests reaper ⊆ reconciler. If so, is
"reaper" retired as a name, or kept as the reconciler's terminal-only
sweep? Cite ownership per the spec-first discipline; CREATE a new
context only if the §3.6 owners genuinely cannot absorb it without
blurring.

### Q2 — Layer + port purity (clean-arch)

Where does the reconciler sit — application layer? It reads three
ports: `StateProjector` (write), `TraceReader`/`EventSource` (push),
and a **substrate-probe port** (the `podman ps` liveness check
currently open-coded in `reaper_redis.rs::kill_containers:360`). The
substrate probe is an infra leak today (raw `tokio::process::Command`
shelling `podman`). Does the reconciler define a `SubstrateProbe` port
(container-alive? / kill) so the daemon stays infra-agnostic, aligned
with the executor port (#722/#723, which is for the container backend)?
No infra types in the reconciler's own signatures.

### Q3 — Types / invariants / H2 surface (the spec's pub surface)

The verifiability gate (§6 of `docs/architectural-control-loop.md`)
requires every `##` heading to map to a `pub` type. The council must
name:

- The reconciler's pub trait/struct (the tick entry point; cf. the
  reaper's `run`/`tick` free fns + `BriefInventory`/`ReaperSink`
  traits — does the reconciler reuse these or supersede them?).
- The **`version` field type** on `BriefStateRecord` (`u64`? a
  newtype?) and the CAS guard semantics (what does the Lua return on
  version mismatch; what `StateProjectorError` variant surfaces it).
- The **"expectation" model as a type** — is a declared expectation a
  first-class struct (e.g. `Expectation { brief, axis, deadline }`) or
  is it implicit in the detector fns the way the reaper's three pure
  predicates are today? This is the spec's most novel surface.

### Q4 — Concurrency: CAS vs single-writer claim (rust-systems) — RE-OPENABLE sub-fork

The operator leaned CAS in a recap but is **re-examining**. This is the
ONE concurrency decision the council may genuinely re-open:

- **CAS path:** `STATE_VERSION_GUARD` in `LUA_PROJECTOR_WRITE` +
  `version` on `BriefStateRecord`. Every writer reads-then-writes with
  an expected version; a stale write is rejected. Generalizes today's
  `TERMINAL_GUARD` (which is monotonicity-only, not per-version).
- **Single-writer claim path:** the reconciler claims a brief via the
  `SET NX EX` primitive (`fleet_idle_tracker::claim_emission_window`
  seed, §3.5) before writing, so only one writer touches a brief at a
  time. Belt-and-suspenders against the projector.

Also in rust-systems scope: the reconciler `tokio` task lifetime
(single long-lived task like the reaper's `run`, vs spawned-per-tick),
and the dedicated-connection requirement (monitoring.md:135 — MUST NOT
share the blocking-`XREAD` connection).

### Q5 — NodeClass partitioning (ddd + business-domain/fleet-ops)

In the multi-Captain future, "which node-class may reconcile this
brief" must be expressible. `registry.md ## NodeClass` (`:191`) is the
partition key — read-only in alpha #494, beta #495 wires per-node
reattach. How does the reconciler express its partition predicate
("this daemon owns reconciling briefs whose entry node is in
node-class X")? Is this in-scope for the first reconciler spec, or
deferred to #495-beta with only a seam left? (The operator's gate
question — see §7 — is whether to build the reconciler at all before
multi-Captain arrives; if deferred, this question only needs a seam.)

### Q6 — Relationship to the reaper: extend vs new task alongside (rust-systems + ddd)

The "reaper generalized" framing (§2) and the archaeology (§3.1 — the
reaper is already a multi-axis port-based poll loop) both point to
**EXTEND the reaper** rather than build a second task. But the council
must decide explicitly: does the reconciler subsume `reaper_ports.rs`
(rename + widen the existing traits/loop), or run as a distinct task
that calls into the reaper's detectors? Two poll loops on the same
keyspace risk the connection-serialization hazard (monitoring.md:135).

### Q7 — Composability with the B8 amendment ledger (business-domain)

Next-roadmap v3 names a **B8 amendment ledger** (immutable versioned
record of doctrine/state amendments; the shape Anthropic's Managed
Agents memory layer shipped). Does the reconciler's `:state` write
predate or postdate a ledger entry? I.e. is a reconciler-driven
terminal transition a ledger-worthy amendment, and if so, does the
write happen before or after the ledger append? This is a
forward-composability question — the answer shapes whether the
`version` field is local to `BriefStateRecord` or sourced from a
ledger sequence.

---

## 5. Prior art — PHOSPHENE (take the concept, leave the architecture)

`yg/phosphene` (agency forge) is an ambitious agent-health observation
system for the **predecessor agency orchestrator** (the PO/Lead/Coder
lead-dev model agentry explicitly rejected — an anti-bias pillar). It
is elaborate: NSA-SIGINT framing, SCADA, a five-layer stack
(sensors / reflexes / mood-FSM / Bayesian-fusion / predictive-cortex).
It almost certainly **never shipped** (P0s open; `mood.rs` is a
1187-line / 67-method god class, issue #45 — the over-engineering
tell).

**TAKE** the concept: absence-telemetry-as-signal, declared
expectation required, watchdog/dead-man's-switch generalized.

**LEAVE** the architecture: separate sensor grid, Bayesian fusion,
cortex / TTF / kill-chain, learned baselines. PHOSPHENE is both a
concept source AND a cautionary tale — an external, elaborate
observation system that tends never to ship is itself evidence FOR the
small in-daemon reaper-extension over a rebuilt observation platform.
Lenses tempted to "do it properly" with a richer model: this is the
anti-pattern the SETTLED `declared-not-learned` + `in-daemon`
decisions already foreclosed.

---

## 6. Where the live code CONTRADICTS the converged-shape session save

> **This is the highest-value input for the council.** The converged
> shape (§2) was written from a session memory save; the live code on
> `origin/develop` has already moved past several of its assumptions.
> Lenses MUST treat the live code (§3 file:line) as ground truth and
> sharpen §2 against it.

1. **The reaper is NOT single-axis.** The converged shape says the
   reconciler is "the reaper, generalized — widened from one axis
   (wall-clock budget) to all axes." But the live reaper
   (`reaper_ports.rs`) is **already three-axis**: wall-clock
   (`is_orphan`), stale-trace (`is_trace_orphan`), and no-state-residue
   (`is_no_state_orphan`). The generalization gap is narrower than
   stated — the reaper is already a port-based, multi-detector,
   poll-loop absence engine. The council should frame the reconciler as
   "widen the reaper's detectors from terminal-only outcomes to
   FSM-advancing outcomes," not "add poll to a single-axis reaper."

2. **The reaper already writes through the `StateProjector` port — it
   does NOT bypass it.** The converged shape (and the framing brief's
   archaeology hint) calls the reaper a "direct terminal-write" as if
   it bypasses the port. The live code
   (`reaper_redis.rs::terminate_orphan:436-485`) writes through a
   per-call `RedisStateProjector` and is reconciled by `TERMINAL_GUARD`
   — this is codified in `INV-brief_state_stream-reaper-direct-terminal-write`
   (spec `:151`). "Direct" means "independent of `projector_task`
   liveness," NOT "raw SET bypassing the port." The two genuine
   raw-SET bypassers are writers 5 & 6 (§3.4), not the reaper.

3. **`TERMINAL_GUARD` already exists; CAS is a DISTINCT, net-new
   fence.** The converged shape says "CAS would extend
   `LUA_PROJECTOR_WRITE`." Confirmed net-new: `grep` for
   `STATE_VERSION_GUARD` / `version: u64` / `StateVersion` across
   `crates/` and `specs/` returns nothing. But the script already has
   `TERMINAL_GUARD` (monotonic terminal protection). The council must
   be precise that CAS (per-version optimistic concurrency) is a
   *different* guard than TERMINAL_GUARD (terminal monotonicity) — they
   compose, they are not the same. Q4 owns whether CAS is even the
   right primitive vs a single-writer claim.

4. **The #397 phase-enum collapse has LANDED.** The state shape is
   already `BriefState::Walking { evidence, run_data, retry }`, not the
   legacy phase enum. The reconciler's "FSM-desired next transition" is
   computed from the `Walking` evidence multiset + topology DAG, which
   is the post-#397 world. Any lens reasoning from a phase-enum mental
   model is stale.

5. **The operator GATE (build-now vs defer) is itself open** — see §7.
   This council authors the *spec* (so the design is captured and
   anti-drift-fenced regardless of build timing), but the lenses should
   note: if the answer is DEFER, the spec ships with `status: draft`
   and only a seam is required for the multi-Captain partition (Q5).

---

## 7. The build-gate context (NOT a lens question — operator-owned)

The operator is **skeptical of building the reconciler now**. The
acute bugs are already fixed (`742d1bf` + `c4e027b`); the main standing
justification — multi-Captain fleet partitioning — is preview-v3, not
committed. The Captain's lean is **DEFER** (build when the
justification arrives, not drop). The pending evidence that would flip
defer→build is a single-daemon failure mode TODAY that the bug-fixes
did NOT close — not yet pressure-tested against current code.

**This gate is OUT of scope for the council.** The council authors the
canonical spec so the converged design is captured and
anti-drift-fenced (graph-specs + cfdb) whether or not code lands soon.
Spec authoring does not commit to a build date. If DEFER stands, the
spec ships `status: draft` and `/to-issues` waits. The reconciler is
also UNTRACKED — no forge epic exists; if filed, it is net-new (not in
P0–P4) and needs roadmap placement or an operator exception before any
build, per the active-roadmap rule in this repo's CLAUDE.md.

---

## 8. Lens-neutral framing — recommended lens set

Per `docs/architectural-control-loop.md` (Step 2 lens table) and the
parked open-question 4 ("agentry's first-pass lens set should drop
`quant-trader`"). Recommended **5 lenses**:

| Lens | Why this council needs it | Owns questions |
|---|---|---|
| **ddd-specialist** | The bounded-context placement (extend `brief_state_stream` vs `monitoring` vs new) and the reaper/reconciler/projector homonym are the single most load-bearing decision. | Q1, Q5, Q6 |
| **clean-arch** | Layer placement + the substrate-probe port purity (the `podman ps` infra leak). Dependency direction between reconciler, projector, and the executor port. | Q2 |
| **rust-systems** | The CAS-vs-claim concurrency fork, the `version` field type + Lua guard semantics, tokio task lifetime, the dedicated-connection requirement. | Q3, Q4, Q6 |
| **solid** | SRP/OCP on the reaper-vs-reconciler split (is widening the reaper's outcomes from terminal-only to FSM-advancing an OCP-clean extension or a god-object?); ISP on the read/write/probe port split. | cross-cuts Q2, Q6 |
| **business-domain** (agentry: Commandant / officer / runner / fleet doctrine) | Absence-telemetry as a fleet-safety pillar; NodeClass partitioning for multi-Captain; B8 ledger composability; the "runner holds primitives" check (the reconciler is a primitive, not a composer). | Q5, Q7 |

**Drop:** `quant-trader` (no money path). **Drop:** `llm-behavior`
(the reconciler is NOT an LLM agent — a SETTLED decision; no prompt
surface in scope).

**Escalation:** if contested Non-negotiables ≥ 3 across lenses, auto-
escalate to a second round with the full set + re-framing
(`architectural-control-loop.md` Step 2).

### The verifiability gate (binding on synthesis)

Before `specs/concepts/reconciler.md` is committed:

- Every `##` heading MUST map to a top-level `pub
  struct/enum/trait/type` in `crates/` (graph-specs Concept-level
  equivalence). If a heading has no pub type, rephrase as prose or
  remove. The reconciler's "expectation model" (Q3) is the most likely
  to need this discipline.
- Every "Operational invariant" SHOULD be expressible as a cfdb /
  graph-specs Cypher rule OR be explicitly flagged `[prose-only: ...]`
  with a reason and a `retire-when:` clause, following the exact form
  used in `brief_state_stream.md` (§3.6). A CAS-write invariant ("no
  `:state` SET outside the Lua projector script") is a strong candidate
  for a cfdb ban rule once writers 5 & 6 migrate — name it.

---

## 9. Council mechanism (per `~/.claude/CLAUDE.md` §2b + loop Step 2)

1. **TeamCreate, NOT parallel Agent calls.** The team boundary IS the
   lens isolation.
2. **Round 1 — parallel-isolated.** Each lens authors
   `council/reconciler/<lens>.md` (three sections: lens-specific
   archaeology, proposed spec contribution as markdown fragments,
   Non-negotiables flagged CONTESTED if disagreement suspected)
   WITHOUT reading other lenses' verdicts.
3. **Round 2 — cross-lens.** Each lens reads R1, addresses contested
   non-negotiables.
4. **Captain synthesis** — `council/reconciler/synthesis.md`: merge
   rationale + per-lens unique contributions + contested-resolution
   notes with explicit lens citations.
5. **Verifiability gate** (§8) before commit.
6. **Output:** `specs/concepts/reconciler.md` (likely `status: draft`
   pending the build-gate, §7) + a list of cfdb ban rules to file
   alongside.

This is **agentry's first dogfood of its own /grill-me → TeamCreate
council → spec loop** (the loop doc notes "Council … NOT yet used —
gap"). The mechanics are exercised; the reconciler is the proving case.

---

## 10. Reference index — read in this order

1. **This file** (`council/reconciler/target.md`) — lens-neutral
   framing.
2. **Session memory** `a0-session:2026-05-28-reconciler-shape-converged`
   — the /grill-me settled-design conversation (the §2 source).
3. **`crates/orchestrator-runtime/src/reaper_ports.rs`** — the pattern
   to generalize (read in full).
4. **`crates/orchestrator-runtime/src/reaper_redis.rs`** — the
   adapters; `terminate_orphan` is the through-port direct write.
5. **`crates/orchestrator-runtime/src/lifecycle_redis.rs`** —
   `LUA_PROJECTOR_WRITE` + `TERMINAL_GUARD`, `RedisStateProjector`,
   `read_brief_state`.
6. **`crates/orchestrator-runtime/src/lifecycle_driver.rs`** —
   `projector_task` (the push fast-path) + the orphan-guard point-fix.
7. **`crates/orchestrator-runtime/src/daemon_resume.rs`** +
   **`intake_validation.rs`** — writers 5 & 6 (raw SET, migrate).
8. **`crates/orchestrator-runtime/src/fleet_idle_tracker.rs`** — the
   `SET NX EX` claim seed.
9. **`specs/concepts/brief_state_stream.md`** — the substrate-owning
   context (INV-derived-projection, INV-reaper-direct-terminal-write).
10. **`specs/concepts/monitoring.md`** — fleet observation + the
    connection-ownership invariant (`:135`).
11. **`specs/concepts/registry.md ## NodeClass`** + `## NodeId` — the
    partition key + the evidence-multiset key.
12. **`specs/concepts/brief_lifecycle.md`** — the post-#397 FSM +
    `BriefEvent` variants (the desired state).
13. **`docs/architectural-control-loop.md`** — the loop this council
    is Step 2 of.

---

## 11. What this council does NOT decide

- **Build timing (build-now vs defer).** Operator-owned (§7). The
  council authors the spec regardless; `status: draft` if defer stands.
- **Forge epic / roadmap placement.** Net-new, untracked; needs
  operator placement per the active-roadmap rule. Not a lens question.
- **Implementation slicing.** That is `/to-issues` after the council.
- **The acute bug fixes** (`742d1bf`, `c4e027b`) — already landed,
  carry forward unchanged. The reconciler generalizes, it does not
  re-do them.
- **The executor port (#722/#723).** That is the container-backend
  seam (LocalPodman → Nomad → k8s), a DIFFERENT seam from the
  reconciler's substrate-probe; the council may reference it for the
  probe-port shape (Q2) but does not redesign it.

---

## Files in this council prep dir

- `target.md` (this file) — lens-neutral framing.

(`<lens>.md` files + `synthesis.md` are authored by the council
teammates; `specs/concepts/reconciler.md` is the loop output.)
