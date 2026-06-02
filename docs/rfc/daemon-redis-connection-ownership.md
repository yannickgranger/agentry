# RFC: Daemon Redis connection-ownership

**Status:** Finalized post-council — 4 lenses (rust-systems, clean-arch, solid-architect, ddd-specialist), self-discovery, every claim `file:line`-cited. Diagnosis upheld; Q1–Q5 resolved in §8.
**Scope:** the daemon's redis connection topology where blocking stream-readers and non-blocking sweepers/gates co-tenant a single `ConnectionManager`. Triggered by #748 (no-state-orphan reaper is a live no-op), but the bug is a symptom of an unowned architectural boundary.
**Constraint (operator-directed):** in-place restructuration — **no new parallel abstractions, no connection-pool/registry framework.** Create only what the revised architecture strictly requires (an invariant + its fence + the spec prose). Apply the *existing* `redis_io::connect` idiom; do not invent a new one.

---

## 1. Symptom

On the deployed daemon the no-state-orphan reaper deletes nothing: a seeded body-only orphan survives ≥6 min (≥12 reaper ticks); the reaper logs only its startup line; 0% CPU; no panic; no `reaper tick failed`. Yet the same function + adapters reap the identical orphan in 0.04 s when given a dedicated connection (`crates/orchestrator-runtime/tests/reaper_no_state_orphan_real_redis_test.rs`, run with `AGENTRY_REDIS__URL` set → PASS).

Prior misdiagnoses this corrects:
- **#771 (merged a813177) is a behavioral no-op.** Its premise — redis surfaces `ERR no such key` as `ErrorKind::ExtensionError` — is false on redis **0.27.6**: it is `ResponseError` (probed: `code=Some("ERR")`). The pre-#771 guard already handled it. #771 did not fix #748.
- **The two-SHA anchor was vacuous.** The regression test early-returns PASS without `AGENTRY_REDIS__URL`, and the behavior-anchor-verifier never ran (the `agentry-bugfix-v0` topology in redis was a stale 4-node registration with no verifier node — since reconciled to the 5-node seed).

## 2. Diagnosis — two connection trees, one unowned boundary

> **Post-RFC note (2026-06-02):** `daemon.rs` was decomposed after this RFC
> (RFC-orchestrator-runtime-cleavage relocation briefs; #1395 residual). The
> `daemon.rs:NN` line references in this section are **pre-decomposition** —
> the wiring they point to now lives in `brief_sequencer.rs` /
> `brief_execution_driver.rs` / `bin/orchestratord.rs`. The architecture
> described (reaper dedicated connection) is implemented; only the line
> anchors are stale.

The daemon process holds **two** independently-created `ConnectionManager`s (both via `orchestrator_infra::redis_io::connect(&cfg.redis)`), each `clone()`d (ConnectionManager is Arc-internal: every clone shares one underlying multiplexed connection).

### Tree 1 — `conn_for_factories` (`bin/orchestratord.rs:30`) — correctly isolated per concern
| Consumer | Site | Redis op | Blocking? |
|---|---|---|---|
| build-provenance marker | `bin/orchestratord.rs:40-44` | `SET` | no (one-shot) |
| per-brief `RedisEventSource` (trace reader) | `bin/orchestratord.rs:31-33` → `lifecycle_redis.rs:77` | `XREAD BLOCK 2000` | **yes** |
| per-brief `RedisStateProjector` | `bin/orchestratord.rs:34-38` | `XADD`/`SET` | no |

### Tree 2 — daemon `conn` (`daemon.rs:83`) — the violation
| Consumer | Site | Redis op | Blocking? | Cadence |
|---|---|---|---|---|
| agent-state projector | `daemon.rs:105` → `projector.rs:63` | `XREAD BLOCK 2000` | **yes** | continuous |
| **no-state / wall-clock / stale-trace reaper** | `daemon.rs:138-140` → `reaper_ports.rs` | `SCAN`/`GET`/`XINFO`/`DEL` | **no** | every 30 s |
| watchdog (if `XAI_API_KEY`) | `daemon.rs:149-151` | `GET`/`XADD` | no | per tick |
| executor dispatch | `daemon.rs:174` | mixed | no | per brief |
| main brief loop | `daemon.rs:179` `read_next_brief(..,5_000)` | `XREAD BLOCK 5000` | **yes** | continuous |
| intake gates (auth-probe, reject, verdict, backfill, fetch_project) | `daemon.rs:240,253,268,286,397,438,460,471` | `GET`/`SET`/`XADD` | no | per brief |
| per-brief clones (`conn_clone`, `conn_for_verdict_emit`, `conn_for_brief`) | `daemon.rs:463,500,503` | mixed | no | per brief |
| legacy per-brief `RedisStateProjector` | `daemon.rs:1662,1707` | `XADD`/`SET` | no | per brief |

**The boundary that no component owns:** on Tree 2, **two continuous blocking readers** (main loop `XREAD BLOCK 5000`, agent-state projector `XREAD BLOCK 2000`) share one multiplexed connection with a **continuous non-blocking sweeper** (the reaper) plus every per-brief non-blocking gate. A blocking command serializes the redis server on that connection: until the blocking `XREAD` returns, no other command on the connection is answered.

The bin-level listeners that do blocking reads (`dream_listener.rs:60`, `meta_captain_dispatcher.rs:65`) were each given a **dedicated** connection (`bin/orchestratord.rs:64,120`) — the correct pattern, applied by instinct. Tree 2 never received the same discipline. There is no named invariant, so the next non-blocking consumer added to Tree 2 inherits the starvation.

### 2.1 Timing mechanism (this is the "timing consideration")

Three numbers interact:
- block windows: **2 s** (projector) + **5 s** (main loop) → worst-case a Tree-2 non-blocking command waits ~**7 s** behind in-flight blocking reads.
- `RedisConfig.response_timeout_ms` = **10_000 ms** — the ConnectionManager's response watchdog; a command with no reply within it errors `backend error: timed out` (documented at `lifecycle_redis.rs:62-69`, root cause of #580).
- 7 s < 10 s, so the reaper's commands **do** eventually return — they are slow, not failed. That is exactly why there is **no** `reaper tick failed` log (`reaper_ports.rs` run-loop only logs on `Ok(reaped>0)` or `Err`).

`tick()` (`reaper_ports.rs`) issues **O(N) sequential commands**: `list_state_records()` (SCAN over all `:state` keys) + per-record `read_max_wall_seconds` + `last_trace_event_age` (the wall-clock + stale-trace passes) **before** `reap_no_state_orphans` runs at the tail. With N ≈ thousands of keys and each command paying 2–7 s, a single tick takes **hours**; the no-state sweep is never reached. The reaper is silently grinding, not hung.

**Knife's edge:** because 7 s < 10 s only by margin, adding a third Tree-2 blocking reader, lengthening a block window, or growing the keyspace pushes per-command latency past `response_timeout_ms` → the reaper starts erroring and dies (#580-class). The current "slow no-op" degrades to "crash" with no code change.

### 2.2 Evidence
- `starve_probe` (throwaway, prod redis): `SCAN` latency **0 ms** with no competitor → **~5000 ms** under one `XREAD BLOCK 5000` on a sibling clone.
- live daemon (958e824 and a fresh 7a488cc): seeded body-only orphan survives ≥6 min; reaper silent since startup.
- `reaper_no_state_orphan_real_redis_test` PASSES with a **dedicated** ConnectionManager → function/adapters are correct; the defect is the shared connection.

### 2.3 Why it stayed invisible
- reaper run-loop logs only on `reaped>0`/`Err` → a starved (slow, non-erroring) reaper emits nothing (`reaper_ports.rs`).
- the only anchor was vacuous (URL-absent skip + verifier-less topology).
- the symptom is scale-dependent (keyspace growth crossed the latency-vs-tick-budget threshold), so it presented as a regression though the reaper code is byte-identical since it last reaped.

## 3. Refined scope (per "refine scope from the diagnosis")

In: **Tree 2** connection ownership — the reaper as the starved victim; the main-loop + agent-state-projector blocking readers as the saturators; the per-brief gates/dispatch/verdict-emit as degraded (latency-taxed but functionally tolerant) co-tenants; intake as both a co-tenant and the gate that must guarantee a behavior anchor is *verifiable*.

Out / already correct: Tree 1 (`conn_for_factories`) isolates per-brief lifecycle; the four bin listeners each own a dedicated connection. No change there beyond confirming the invariant holds.

## 4. Proposed restructure (in-place, parsimonious — no new abstraction)

**Invariant (the thing the architecture was missing):** *a continuous non-blocking redis consumer MUST NOT share a `ConnectionManager` with a continuous blocking reader. Each continuous blocking reader, and each starvation-sensitive non-blocking sweeper, owns a dedicated connection obtained from `redis_io::connect`.*

Concrete, minimal changes (all reuse the existing `redis_io::connect` idiom — nothing new is invented):
1. **Reaper gets its own connection.** At `daemon.rs:138`, build the reaper inventory/sink from a dedicated `redis_io::connect(&cfg.redis)` rather than `conn.clone()` — identical to how `dream_listener`/`meta_captain_dispatcher` are wired in the bin.
2. **Audit the other Tree-2 non-blocking consumers** (intake gates, verdict emission, executor dispatch, watchdog, legacy per-brief state projector). They are per-brief (bursty), not continuous sweepers, and tolerate the 2–7 s tax today — but the council should decide whether the agent-state projector (a *blocking* reader) should also leave Tree 2 so the main loop is the only blocking reader on the dispatch connection. Bias: move only what the invariant strictly requires.
3. **Observability:** add a reaper per-tick heartbeat (scanned/reaped/duration at `debug`/`info`) so a slow reaper is visible, never silent again. (`reaper_ports.rs` run-loop.)
4. **Fence against regression:** a `.cfdb/queries/*.cypher` (or arch-check) rule asserting the reaper's inventory/sink are not constructed from a connection shared with a blocking-`XREAD` task — plus the invariant written into the owning spec so `graph-specs check` keeps spec↔code in lockstep.

**Non-goals / explicitly rejected:** a `ConnectionPool`, a `ConnectionRegistry`, a "connection broker" type, or any indirection layer. The fix is *which existing function provides each task's connection*, not a new ownership abstraction. Adding a type here would be the split-brain the diagnosis warns against.

## 5. Reproducer / integration test FIRST (timing-aware)

Land the reality anchor before touching wiring (precursor), red against the shared-connection architecture and green after:
- spawn a continuous `XREAD BLOCK 5000` on a clone of a `ConnectionManager` (mimics main loop + projector saturating Tree 2);
- on a sibling clone, run a reaper sweep over a seeded body-only orphan wrapped in `tokio::time::timeout`;
- assert it reaps within a bound (e.g. **3 s**, well under `response_timeout_ms` so the failure mode is *starvation*, not the watchdog) — RED on the shared clone, GREEN on a dedicated connection.
- Timing robustness: the bound must sit between the block window (≤5 s) and `response_timeout_ms` (10 s) is *not* available — instead assert "reaped within 3 s" which a dedicated connection meets (~ms) and a starved one cannot (≥5 s). Seed exactly one orphan; clean up before asserting; skip when `AGENTRY_REDIS__URL` is absent (now safe — the reconciled bugfix-v0 verifier runs it with redis).
- This is anchored through a testable seam so it flips RED→GREEN on the *wiring* change (see Open question Q2).

## 6. graph-specs deliverable

The reaper is owned by `specs/concepts/monitoring.md` (the no-state-orphan reaper is documented in its Watchdog section). The connection-ownership invariant (§4) is added there as prose tied to the reaper's pub surface, so `graph-specs check` enforces it. The council decides whether the invariant deserves its own H2 in `monitoring.md` vs a short cross-cutting note (parsimony: prefer extending `monitoring.md`, not a new concept doc — `configuration.md` owns `RedisConfig.response_timeout_ms`, which the invariant references).

## 7. Open questions for the council (cite file:line)
- **Q1.** Is the **agent-state projector** (`daemon.rs:105`, blocking) a problem co-tenant of the reaper, or only the main loop? Should it move off Tree 2 too, or is one dedicated connection for the reaper sufficient? Bias toward the minimum.
- **Q2.** Where is the testable seam that makes the wiring change anchorable RED→GREEN without booting the full daemon, without adding a new abstraction? (Candidate: a `pub` connection-provider fn the daemon and the test both call; is that the parsimonious seam or a smell?)
- **Q3.** Should the fence be cfdb (`.cfdb/queries/*.cypher`) or arch-check, given it must express "inventory/sink connection ∉ blocking-XREAD tasks"? Is that expressible structurally?
- **Q4.** Does the intake-side gap (a behavior-anchored brief whose resolved topology lacks a verifier node — the vacuity that hid this) belong in THIS restructure or as a separate `intake_validation.md` slice? It is in scope per "intake + reaper + the middle" but is a distinct boundary.
- **Q5.** Is `response_timeout_ms` (10 s) the right knob, or should continuous blocking readers be capped so the non-blocking budget is provably bounded even on one connection? (Prefer dedicated connections over tuning timeouts — confirm.)

## 8. Council resolution (finalized)

Four lenses independently verified the diagnosis against the code (file:line). **The diagnosis holds.** Corrections and decisions:

### Corrections to §2 (adopted)
- **Serialization is client-side, not server-side** (rust-systems). `redis_io.rs:29-35` builds one `redis::aio::ConnectionManager` (`new_with_config`); every `.clone()` shares one Arc-wrapped multiplexed socket — no new TCP connection. A blocking `XREAD` occupies *that single client socket* for its window; Redis serves other clients fine. No command on any clone is sent until the in-flight blocking read returns. Observable effect identical; mechanism is the client multiplexer.
- **The Tree-1 per-brief reader is the lifecycle/FSM `RedisEventSource`** (clean-arch), distinct from the Tree-2 **agent-state** projector (`daemon.rs:105` → `projector.rs:63`). Two different projectors; §2's tables should not conflate them.
- **Only 2 of the 4 bin listeners are blocking readers** (clean-arch): `dream_listener` (`dream_listener.rs:60`) and `meta_captain_dispatcher` (`meta_captain_dispatcher.rs:65`) do `XREAD BLOCK`; `routine_tick_scheduler` and `fleet_idle_tracker` are `tokio::time::sleep` timers — dedicated conns are fine but not required by the invariant. The invariant applies only to blocking-`XREAD` tasks.
- **tick() is worse than O(N), un-pipelined** (rust-systems): `list_state_records` (`reaper_redis.rs:34-77`) does a serial SCAN + a separate GET per key, then per-record GET/XINFO, then the no-state SCAN+GETs at the tail — every op a separate round-trip, each paying 2–7 s under the blocking readers.

### Decisions
- **Q1 — move the reaper only.** The invariant ("a continuous *non-blocking sweeper* must not share a `ConnectionManager` with a continuous blocking reader") is satisfied the instant the reaper (`daemon.rs:138-139`) gets a dedicated `redis_io::connect`. The agent-state projector (`daemon.rs:105`) is a second blocking reader and a saturator, but the remaining Tree-2 co-tenants (watchdog, intake gates, executor, per-brief clones incl. the transitive `RedisStateProjector` at `daemon.rs:1662/1707`) are **per-brief bursty** — latency-taxed (≤7 s) but functionally tolerant (clean-arch, solid-architect). The principled line is **cadence**: continuous sweepers need isolation; bursty per-brief commands tolerate sharing. The projector is documented in the spec as a **future migration candidate** (the 7 s saturation is the knife's-edge toward `response_timeout_ms`), not part of this slice.
- **Q2 — no new function (it is a smell, rust-systems).** The wiring change is anchored **statically** by the fence below: `arch-check.sh` is RED at the bug commit (`daemon.rs:138-139` constructs the reaper from `conn.clone()`) and GREEN after the fix (`redis_io::connect`). The runtime seam (`RedisInventory::new`/`RedisReaperSink::new`) already exists; no provider fn is added. The timing reproducer (§5) proves the *mechanism*; the live reprobe is the reality gate. Three anchors, zero new abstraction.
- **Q3 — fence = `arch-check.sh` grep, not cfdb** (solid-architect). cfdb cannot express data-flow/alias ("is this `ConnectionManager` arg the same object passed to a blocking task?"); its `:CallSite` models the callee name only, no argument-position relations — documented at `arch-ban-podman-outside-spawner.cypher:30-31`. The enforceable proxy: ban `clone()` as the constructor argument to `RedisInventory::new`/`RedisReaperSink::new` in `daemon.rs` (the sole production call site — fires exactly on regression). This grep doubles as the Q2 wiring anchor.
- **Q4 — OUT of this slice** (clean-arch, ddd-specialist). The intake verifier-node gap is a distinct boundary owned by `intake_validation.md`, and the invariant is **already written** at `brief_contract.md:154-160` ("a `requires_behavior_anchor` brief MUST dispatch on a topology including `behavior-anchor-verifier`" — "gate bypass equivalent"). The fix is pure *enforcement* of existing spec at intake (`daemon.rs:204-225` is the sibling #753 WARN). The verifier-node vacuity that hid #748 was a Redis-state drift (stale 4-node `agentry-bugfix-v0`), already reconciled; the intake fence prevents recurrence. **Separate slice.**
- **Q5 — dedicated connection, not timeout tuning** (rust-systems). `response_timeout_ms` is a global ConnectionManager knob; raising it shifts the latency tax onto intake/verdict/dispatch and still timeouts for large N. There is no per-command override. Dedicated conn is provably sufficient (the real-redis test passes with one).

### Spec home (ddd-specialist)
EXTEND `monitoring.md ## Watchdog` (the reaper already lives there, `monitoring.md:100-116`) with the connection-ownership invariant prose. `configuration.md` owns `RedisConfig.response_timeout_ms` but hosting the sharing rule there would blur its bounded context. **No new concept doc; no new abstraction** — the "dedicated conn per blocking reader" pattern already exists in the bin listeners but was never written into any spec, and that absence is precisely why Tree 2 drifted. The prose annotates existing pub items (no new H2) so `graph-specs check` stays clean.

### Resulting slices
1. **#748 fix (this RFC):** reaper → dedicated `redis_io::connect` (`daemon.rs:138-139`) + reaper per-tick heartbeat (`reaper_ports.rs` run-loop) + `arch-check.sh` grep fence + `monitoring.md ## Watchdog` invariant prose. Anchors: arch-check grep (static red→green) · timing-aware starvation reproducer (mechanism, §5) · live reprobe (reality gate). `redeploy: daemon`.
2. **Intake verifier-node fence (separate slice):** enforce `brief_contract.md:154-160` at intake in `intake_validation.md` scope — independent boundary, distinct test seam.
