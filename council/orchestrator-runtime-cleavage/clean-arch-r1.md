# Clean-arch r1 — orchestrator-runtime cleavage RFC

## Verdict: RATIFY WITH REVISIONS

The RFC's direction is architecturally sound: it names two undeclared bounded contexts, adds three pure port traits, and relocates adapter construction to the composition root. The six-step landing sequence is well-ordered and each H2 lands with its backing code. Three substantive issues require resolution before dispatch: (1) `validate_intake` at `intake_validation.rs:229` leaks `ConnectionManager` into what will become a gate-6 entry point, creating a port-purity violation the RFC doesn't name or track; (2) `lifecycle_driver.rs`'s `cleanup_failed_brief`, `cleanup_failed_brief_at`, and `cleanup_shipped_no_op_brief` expose `ConnectionManager` in public signatures without port mediation; (3) `compose_meta_verdict` at `daemon.rs:2766` exposes `ConnectionManager` as a public `pub` signature, not `pub(crate)`, which the RFC's DolPort extraction must either absorb or explicitly track.

---

## Layering shape

**Composition root location verified:** `crates/orchestrator-runtime/src/bin/orchestratord.rs:17-40`. Today the root is partially correct — it builds lifecycle adapter factories (`EventSourceFactory`, `StateProjectorFactory`) and spawns dreaming tasks directly. However, `daemon::boot` at `daemon.rs:121-260` still constructs `RedisInventory::new` (line 198), `RedisReaperSink::new` (line 199), and `LocalPodmanExecutor::new` (line 234) inside the library, not in the binary. The RFC's step 3 correctly identifies and fixes this.

**Pure-domain ring:** `orchestrator-types` (no infra deps per `Cargo.toml` structure). Within `orchestrator-runtime`, only `anchor_resolver` and `submit_shape_check` are leaf modules with zero internal OR external infra deps.

**Application ring:** `daemon`, `intake_validation`, `lifecycle_driver`, `daemon_resume`, `materialization`. These contain business logic but currently reach directly into `redis::aio::ConnectionManager` — the core layer violation this RFC targets.

**Adapter ring (correct):** `lifecycle_redis`, `reaper_redis`, `redis_io` (via `orchestrator-infra`). These are the correct homes for Redis-typed pub surfaces.

**Layer violations the RFC identifies:**
- `daemon::boot` constructing `RedisInventory::new` / `RedisReaperSink::new` / `LocalPodmanExecutor::new` — AGREE, step 3 correctly relocates these to `bin/orchestratord.rs`.
- `messages_by_role_from_trace` issuing raw `conn.xrange_count` with `redis::streams::StreamRangeReply` — AGREE, step 4/6 closes this.
- `redis_io::append_trace` called directly from `spawner.rs` (5 sites), `daemon.rs` (4 sites listed in RFC, grep confirms 5), `lifecycle_driver.rs` (1 site) — AGREE, step 5 closes all 10.
- `daemon.rs:2815` `redis::cmd("SET")` for DOL SETNX — AGREE, step 7's `DolPort` closes this.

**Layer violations the RFC MISSES:**

**Miss 1 — `intake_validation::validate_intake` at `intake_validation.rs:229` exposes `ConnectionManager` in its `pub(crate)` signature.** The RFC's step 8 introduces `validate_intake_full` and widens `validate_intake` to `pub`. But `validate_intake` already takes `conn: &mut ConnectionManager` as its second parameter. Widening a function that exposes an infra type to `pub` at the same time the RFC wants to make it a spec-anchored bounded context entry point is a port-purity regression: the H2 `## ValidateIntakeFull` will anchor a `pub` fn whose signature contains an infra type. The RFC does not acknowledge this or add a port for it.

**Miss 2 — `lifecycle_driver::cleanup_failed_brief` at `lifecycle_driver.rs:486`, `cleanup_failed_brief_at` at `lifecycle_driver.rs:499`, and `cleanup_shipped_no_op_brief` at `lifecycle_driver.rs:519` all expose `Option<&mut ConnectionManager>` in their public signatures.** These are `pub` functions in the application-layer module `lifecycle_driver.rs`. No port mediates the Redis access; the `ConnectionManager` is passed as an optional direct handle so the function can append a trace event. The RFC's scope expands `TraceWriter` to all 10 `append_trace` callers; `lifecycle_driver.rs:584` is one of them. But the port threading stops at `redis_io::append_trace` — the `cleanup_*` family's `Option<&mut ConnectionManager>` parameter remains bare after step 5.

**Miss 3 — `daemon::compose_meta_verdict` at `daemon.rs:2766` is `pub` with `conn: &mut ConnectionManager` in its signature.** The RFC's step 7 introduces `DolPort` and extracts the DOL functions to `dispatch_on_landing.rs`. The RFC says `compose_meta_verdict` widens to `pub(crate)` (not `pub`) for cross-module access. But the existing function at `daemon.rs:2766` is already `pub` (confirmed by grep, doc-comment at line 2763 states "pub so the integration test... can drive the gate directly with a real Redis connection"). The RFC's DolPort extraction must either (a) ensure the post-extraction `compose_meta_verdict` in `dispatch_on_landing.rs` only accepts `&mut impl DolPort` not `&mut ConnectionManager`, or (b) explicitly track the residual `pub ConnectionManager` exposure as a deferred violation. The RFC does neither.

---

## Port additions

### `TraceWriter` (in `lifecycle_ports.rs`)

**Placement:** Correct home. `lifecycle_ports.rs` is the established pure-port file for this crate; the RFC's fan-out to 10 callers is complete and avoids partial-fence theatre.

**Purity:** The proposed trait signature (`&BriefId`, `&str`, `&Event`) contains only domain types and stdlib types. PASS.

**Adapter location:** `lifecycle_redis.rs` is the correct home for `RedisTraceWriter`. However, note that `RedisTraceWriter::append` must also call `delivery::record` internally (RFC §New ports). `delivery.rs` is a separate module in Group E; its `record` fn uses `redis` directly. The `RedisTraceWriter` adapter will need a `ConnectionManager` (for delivery) alongside its trace connection. This is an adapter-layer concern and not a purity violation — but the RFC does not state whether `RedisTraceWriter` will take ONE connection (used for both trace append and delivery record) or TWO. Recommend the RFC add a single sentence to step 5 narrowing this to "one connection, both writes on the same `ConnectionManager`."

**Anti-pattern check:** No `ConnectionManager` in the trait. Clean.

### `TraceReader` (in `lifecycle_ports.rs`)

**Placement:** Correct home. `lifecycle_ports.rs` is already imported by 11 internal modules.

**Purity:** `Result<Vec<(String, Event)>, EventSourceError>` — `Event` is from `orchestrator_types`, not infra. PASS.

**Adapter location:** `lifecycle_redis.rs`. Correct.

**Anti-pattern check:** Clean. The RFC closes the specific violation at `daemon.rs:997` (`redis::streams::StreamRangeReply` return type in `messages_by_role_from_trace`).

### `DolPort` (in `lifecycle_ports.rs`)

**Placement:** The RFC places the DolPort trait in `lifecycle_ports.rs` with its H2 anchored in `orchestration.md ## DispatchOnLanding`. This is a mild placement mismatch: `lifecycle_ports.rs` is scoped to brief-lifecycle FSM ports (`EventSource`, `StateProjector`), while `DolPort` is a post-terminal composition hook (a different bounded context). A dedicated `dispatch_on_landing_ports.rs` or `orchestration_ports.rs` would be a screaming-architecture improvement. However, since the RFC explicitly defers crate splits and `lifecycle_ports.rs` is already a catch-all for port traits, this is a minor concern — not a blocker.

**Purity:** `&BriefId`, `&Verdict`, `u64` — all domain or stdlib types. PASS.

**Adapter location:** RFC places `RedisDolAdapter` in `lifecycle_redis.rs`. Tolerable for now, but note the screaming-architecture signal: `lifecycle_redis.rs` already contains `RedisEventSource`, `RedisStateProjector`, and soon `RedisTraceWriter` + `RedisTraceReader`. Adding `RedisDolAdapter` further erodes the "lifecycle-only" naming claim. The RFC's non-goal of crate splits is the correct call for now; a separate `orchestration_redis.rs` or `dol_redis.rs` is a natural follow-on.

**Anti-pattern check:** The `try_emit_meta_verdict` signature takes `u64` (TTL in seconds) rather than a Redis-typed argument. Clean.

---

## Composition root cleanup (step 3)

**Is the binary the right home?** Yes. Moving `RedisInventory::new`, `RedisReaperSink::new`, `LocalPodmanExecutor::new` from `daemon::boot` to `bin/orchestratord.rs` is the textbook Clean Architecture composition-root pattern: the entry-point binary is the only layer that knows which adapter implements which port. `daemon::boot` becomes pure application-layer bootstrap after step 3.

**`impl Inventory + 'static` parameter bounds:** The RFC proposes `boot` gains `inventory: impl BriefInventory + 'static`, `sink: impl ReaperSink + 'static`, `executor: impl Executor + 'static`. These bounds are correct for `tokio::spawn`-able tasks. The `'static` bound is required because `tokio::spawn` requires `T: 'static`; this is not infra leaking into application — it is the runtime contract for async ownership transfer. PASS.

**Connection-isolation invariant (step 3's reaper fence):** The RFC notes that `scripts/arch-check.sh:84-115` currently greps `daemon.rs` for `Redis(Inventory|ReaperSink)::new` with `clone()`. After step 3 moves the construction to `bin/orchestratord.rs`, the grep target must shift. The RFC says "re-point from `daemon.rs` to `bin/orchestratord.rs` OR move the invariant into the new cfdb rule (9b)." Clean-arch lens strongly prefers the cfdb rule (9b) as the durable fence; the grep-in-a-shell-script is a fragile fallback. The RFC correctly acknowledges both; recommend the step-3 brief explicitly commits to which path is taken before dispatch.

---

## Dependency direction violations

Independent grep results:

1. `daemon.rs:30-31` — `use redis::aio::ConnectionManager; use redis::AsyncCommands;`. Application-layer module imports adapter-layer infra directly. The RFC's port additions (steps 4-8) progressively close this by threading port traits instead of `ConnectionManager`. After step 8, `daemon::run` and `daemon::handle_brief` should no longer need `ConnectionManager` in their signatures. The RFC does not enumerate all `ConnectionManager` signature sites in `daemon.rs` — there are at least 8 (lines 1068, 1123, 1166, 1234, 1297, 1401, 1577, 1775, 1908 from grep). The RFC acknowledges the signature threading cost for `TraceReader` in step 6 but does not enumerate which inner helpers lose their `ConnectionManager` parameter.

2. `lifecycle_driver.rs:21` — `use redis::aio::ConnectionManager;`. Three `pub` functions (`cleanup_failed_brief:486`, `cleanup_failed_brief_at:499`, `cleanup_shipped_no_op_brief:519`) expose `Option<&mut ConnectionManager>` in their signatures. After step 5's `TraceWriter` threading, these functions should receive `Option<&mut impl TraceWriter>` instead. The RFC's step 5 lists `lifecycle_driver.rs:584` as one of the 10 callers to route behind the port, but the `cleanup_*` signature changes are NOT enumerated. This is a gap.

3. `intake_validation.rs:18,229` — `validate_intake` takes `&mut ConnectionManager`. This is the application-layer gate-chain function. The RFC widens it to `pub` in step 8 for spec-equivalence, but leaves the `ConnectionManager` in the signature. Port mediation is absent.

4. `daemon.rs:669` — `conn.set(redis_io::STREAM_INTAKE_CURSOR_KEY, ...)` inside `daemon::run`. This raw Redis call is the cursor persistence; it is not behind any port. The RFC acknowledges this stays in the `BriefSequencer` context but does not add a port for cursor persistence. This is an accepted residual; not a blocker, but the `arch-ban-raw-redis-cmd-outside-adapter` deferred rule (tracked by `#TBD-raw-redis-cmd-fence`) must enumerate this as a known violator.

---

## Re-exports cleanup (step 2)

The RFC enumerates "all 18 test consumers" but grep returns **21 distinct test files** using the re-exported names (`orchestrator_runtime::{redis_io|transcript|Config|Error|RedisConfig|Result}` — 21 files by `grep -rln`). The RFC's step 2 says "run `grep -l ...` at brief-authoring time" which is the correct approach; the 18 count in the RFC text is stale and will be corrected by the grep at dispatch. Not a blocker, but the RFC should not commit to "18" — it should say "N (resolved at brief-authoring by grep)."

There are additional re-exports the RFC does not target: `lib.rs:47` re-exports `redis_io` and `transcript` — these are the ones step 2 deletes. No other re-exports exist in `lib.rs` beyond those two lines. The 35 `pub mod` declarations are correct module re-exposure, not infra-type re-exports. Step 2's scope is correctly bounded.

---

## Anti-dead-artifact invariants (9 invariants)

**Invariant 1 (no stub functions after MOVE):** Enforced by `cargo clippy -D dead_code`. From a clean-arch perspective, this prevents the composition boundary from being silently recreated via forwarding stubs that reintroduce the dependency. PASS — the RFC applies this uniformly.

**Invariant 4 (every new pub item has a same-PR caller):** Clean-arch concern — a pub item with no caller is either premature abstraction or a port without an adapter. The RFC correctly gates this. PASS.

**Invariant 8 (no alive-but-deferred cfdb violators in touched files):** This is the most load-bearing invariant from a layer-hygiene perspective. The RFC's step 5 touches `daemon.rs` and requires routing ALL `append_trace` callers through the port. However, `daemon.rs` also contains `redis::cmd("SET")` at line 2815 (DOL emit) and `conn.set(...)` at line 669 (cursor persistence). Invariant 8 says "if step 5 touches `spawner.rs`, all five `append_trace` callers route via `TraceWriter`; partial cleanup forbidden." But step 5 touches `daemon.rs` too — the RFC must clarify whether invariant 8 forces the raw-redis-cmd violations in `daemon.rs` to be cleaned in step 5 (scope explosion) or whether the invariant applies only to `append_trace` callers. This ambiguity is a brief-dispatch risk.

**Invariant 9 (deferred items track to filed issues):** The `#TBD-*` placeholders are appropriate as RFC-draft markers; the RFC explicitly states Captain files the issues at synthesis. PASS as protocol. The 10+ issue tracking requirement is acknowledged.

---

## cfdb rules (3 shipping + 2 deferred)

**`arch-ban-connectionmanager-in-ports.cypher` (step 9a):**
Pattern targets `ConnectionManager` use in `*_ports.rs` files. Current `lifecycle_ports.rs` has zero `ConnectionManager` references (verified). `reaper_ports.rs` has zero (verified — uses only `EventSourceError`, domain types). The pattern is correctly scoped. Schema risk acknowledged for `:Use` node type — the `:Literal` fallback is sound. This rule fences the critical port-purity invariant at the correct boundary.

**`arch-ban-adapter-construction-in-lib.cypher` (step 9b):**
Fallback to `:Literal { value =~ "RedisInventory::new|..." }` is appropriate given the cfdb receiver-type gap. After step 3 clears the constructions from `daemon.rs`, this rule has zero pre-existing violations. PASS. However, the rule's exemption scope is not stated — should it exempt `tests/*.rs`? Test doubles construct `RedisInventory::new` in integration tests. The RFC should add an `is_test=false` qualifier to the `:Literal` pattern, following the `arch-ban-podman-outside-spawner.cypher` precedent.

**`arch-ban-dol-callers.cypher` (step 9c):**
File-by-file exemption list matches the precedent crate in `arch-ban-podman-outside-spawner.cypher:46-66`. Correctly structured. Zero pre-existing violations after step 7. PASS.

**Deferred `arch-ban-redis-streams-in-application.cypher`:**
The 7 pre-existing violators cited are accurate per grep: `bin/orchestrator.rs:194`, `cli_agents.rs:48`, `projector.rs:24/90`, `executor/localpodman.rs:108`, `meta_captain_dispatcher.rs:24`, `dream_listener.rs:21`. The deferral leaves live layer violations in `projector.rs` (application-layer module issuing `redis::streams::StreamReadReply` directly) and `meta_captain_dispatcher.rs` (application layer). These violations are real but scope-appropriate to defer.

**Deferred `arch-ban-raw-redis-cmd-outside-adapter.cypher`:**
18+ violators. The deferred rule leaves `daemon.rs:669` (cursor SET), `daemon.rs:2815` (DOL SETNX), `lifecycle_driver.rs:398` (verdict emit SETNX), `lifecycle_driver.rs:647,667` (SCAN + EXPIRE in `cleanup_brief_at`) all unmediated after RFC completion. These are real application-layer infra leaks. The deferred tracking issue must enumerate these specifically; "18+" without a concrete list risks the violations being invisible to the issuing captain.

---

## Crate granularity

The RFC defers crate splits. From a clean-arch lens, the current single-crate shape has a specific sustainability concern: `orchestrator-runtime`'s `Cargo.toml` lists `reqwest`, `rusqlite`, `redis`, `tokio`, and `meilisearch-sdk` all as direct dependencies. Every consumer of `orchestrator-runtime` (per discovery: `quality-fast`, `agentry-role-runtime`, `validators`, `coder-precommit`, `trace-query`) transitively rebuilds against all five infra frameworks on ANY change to any `pub mod`.

The `reqwest` dep is used exclusively by `captain_freshness` (Group F, captain CLI) and `watchdog` (Group D). After the RFC's cleavage, these will still be in the single crate, meaning a change to `watchdog.rs` triggers recompilation of `coder-precommit` which has no interest in HTTP. This is a Stable-Abstractions Principle violation: the most-imported modules (`lifecycle_ports` at 11 refs, `materialization` at 13 refs) are abstract (port traits, materialization logic), but they co-compile with concrete infra adapters that could be independently versioned.

The RFC's non-goal stance is operationally correct — crate splits after a cleavage that doesn't compile is the right sequence. But the council should record that the `reqwest`+`rusqlite` deps are the primary drivers of compilation-cost spillover, not just module count. The post-RFC measurement (`#TBD-captain-cli-extract`) should specifically measure `cargo build -p coder-precommit` before/after extracting Group F (captain CLI + reqwest).

**Runtime-to-dashboard boundary:** `monitoring.md`'s RFC edit cites `orchestrator-dashboard/` as a conformist consumer. The discovery doc confirms `bin/orchestrator.rs` imports `orchestrator_infra` directly (zero `orchestrator_runtime::` imports). No layer leak across the runtime-dashboard boundary from the orchestrator binary's perspective. PASS.

**Runtime-to-role-runtime boundary:** `agentry-role-runtime` depends on `orchestrator-runtime` per the compilation-cost data. The discovery does not enumerate which `orchestrator-runtime` symbols `agentry-role-runtime` imports. If it only needs `lifecycle_ports` traits, a future extraction of `lifecycle_ports` into its own micro-crate would decouple the role-runtime from the 15K-LOC monolith. Not a blocker for this RFC.

---

## Deferred items

**`#TBD-captain-cli-extract`:** Deferral leaves Group F (captain CLI + reqwest dependency) in the crate. Acceptable — the RFC's cleavage is a prerequisite, not a substitute.

**`#TBD-captain-cli-spec`:** `bin/captain.rs::main` is spec-orphan. The RFC's BriefSequencer carve-out correctly excludes it. Layer concern: `bin/captain.rs` directly imports `daemon`, `intake_validation`, `materialization`, `memory_init` from `orchestrator-runtime`. This is the binary-as-partial-composition-root pattern — partially correct (it constructs its own Redis connections) but the captain binary does NOT inject adapters into `daemon`; it calls `daemon::run` which still calls `daemon::boot` which constructs adapters. After step 3, `daemon::boot` becomes adapter-free; the captain binary's `daemon::run` call will require passing adapters. The RFC does not address this path — `bin/captain.rs:42` calls `daemon::run` with only factories, not the new adapter parameters from step 3. Step 3's brief verbs must enumerate `bin/captain.rs` as a consumer of the new `run` signature.

**Raw-redis-cmd violators (18+ sites):** The live layer violation is inherited and acknowledged. The `#TBD-raw-redis-cmd-fence` issue must enumerate `daemon.rs:669`, `daemon.rs:2815`, `lifecycle_driver.rs:398,647,667`, and the 13+ other sites. Acceptable as deferred.

**`spawner::preflight` projector construction (`spawner.rs:309-310`):** Tracked by `#TBD-spawner-preflight-projector`. Clean-arch note: `spawner.rs` is a leaf module (zero `use crate::X` internal deps per discovery). If `preflight` constructs a `StateProjector` directly, it is an application-layer function constructing its own adapter — the same violation step 3 fixes for `daemon::boot`. The RFC correctly defers this as requiring `RunAgentCtx` changes.

---

## Council contested points

1. **`validate_intake` port-purity gap in step 8.** The RFC widens `validate_intake` to `pub` while its signature remains `&mut ConnectionManager`. This creates a `pub` application-layer function with an infra type signature anchored to a bounded-context spec H2. The correct fix is either: (a) wrap the `ConnectionManager` usage inside a new `IntakePort` trait before widening, or (b) keep `validate_intake` as `pub(crate)` and make `validate_intake_full` (the new `pub` function) accept a port. The RFC's current plan does neither. I would require this to be resolved in step 8's brief verbs, not deferred.

2. **DolPort placement in `lifecycle_ports.rs`.** The RFC co-locates the `DolPort` with brief-lifecycle FSM ports under the `brief_state_stream.md ## EventSource` ownership. `DolPort` is post-terminal orchestration, not a FSM I/O abstraction. I would place it in a new `orchestration_ports.rs` file alongside the new `specs/concepts/orchestration.md` to make the screaming-architecture signal clear. The RFC's placement is tolerable but architecturally imprecise.

3. **`compose_meta_verdict` public signature with `ConnectionManager` before extraction.** The RFC expects step 7 to extract and replace the function, but the current `pub compose_meta_verdict` at `daemon.rs:2766` already exposes `ConnectionManager` to callers. The RFC does not address whether the integration test at `tests/daemon_test.rs` (which "drives the gate directly with a real Redis connection") will be updated to use `DolPort` after extraction, or will continue to drive a `ConnectionManager`-typed adapter. The test must be updated in step 7 to use `RedisDolAdapter`, or the `ConnectionManager` leak persists in the test surface.

---

## Citations

Files opened:
- `/var/mnt/workspaces/agentry/docs/rfc/RFC-orchestrator-runtime-cleavage.md`
- `/var/mnt/workspaces/agentry/docs/2026-05-24-orchestrator-runtime-cleavage-discovery.md`
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/lifecycle_ports.rs`
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/reaper_ports.rs`
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/bin/orchestratord.rs`
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/lib.rs`
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/daemon.rs` (lines 1-50, 121-260, 486-530, 610-670, 990-1020, 1976-2010, 2360-2410, 2505-2545, 2760-2835)
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/lifecycle_driver.rs` (lines 1-50, 370-530)
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/intake_validation.rs` (lines 1-50, 220-270)
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/Cargo.toml`
- `/var/mnt/workspaces/agentry/scripts/arch-check.sh` (lines 80-130)
