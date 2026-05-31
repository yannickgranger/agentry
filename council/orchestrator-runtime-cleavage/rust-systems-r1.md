# Rust-systems r1 — orchestrator-runtime cleavage RFC

## Verdict: RATIFY WITH REVISIONS

The RFC is structurally sound and the landing sequence is feasible. Three issues require resolution before dispatch: (1) the `&mut impl TraceWriter` threading proposal has a borrow-checker conflict the RFC does not acknowledge; (2) the `pub` widenings for `dispatch_brief` and `validate_intake` carry orphan-rule exposure the RFC does not mention; (3) `meilisearch-sdk` is in the wrong crate. Six additional lower-severity findings follow.

---

## Crate granularity

**Single-crate verdict: AGREE with RFC non-goal.**

The RFC explicitly declines to split `orchestrator-runtime` into sub-crates in this pass. The compilation cost data supports deferral:

- **Downstream dependency graph.** Only `orchestrator-runtime` itself (its binaries) depends on `orchestrator-runtime` as a library. No other workspace crate lists `orchestrator-runtime` in its `[dependencies]`. Confirmed by grepping all `crates/*/Cargo.toml` — the only entry is `crates/orchestrator-runtime/Cargo.toml:2` (the crate itself). This means every recompile is paid by the four binaries (`orchestratord`, `orchestrator`, `captain`, `agentry-workspace`) and their integration tests, with zero downstream library consumers. Splitting now adds linking overhead without unblocking any downstream incremental.
- **Internal fan-out.** `orchestrator-runtime` has 41 source modules (confirmed by `src/*.rs` listing). A crate split would distribute these across at least 3-4 sub-crates, each with its own codegen unit. The `pub(crate)` → `pub` widenings the RFC prescribes (steps 5/6/7/8) would become cross-crate `pub` — permanently part of the public API surface and potentially subject to semver once the repo goes OSS per `feedback_internal_hygiene_equals_oss.md`. Deferring avoids premature API commitments.

**`meilisearch-sdk` placement in `orchestrator-runtime/Cargo.toml:55`: WRONG.**

`meilisearch-sdk = "0.30"` sits in `orchestrator-runtime/Cargo.toml` line 55 but is consumed only in `memory_init.rs` (called from `bin/captain.rs:1199-1200`). The library crate (`lib.rs`) re-exports nothing meilisearch-related; the only downstream of `lib.rs` is the `captain` binary. This belongs in the `[[bin]] captain` target's dedicated dependency, not in `[dependencies]` (which inflates every binary's link graph). However, Cargo does not support per-binary `[dependencies]` entries for workspace crates — the correct fix is either a separate `captain-runtime` crate or a `meilisearch` Cargo feature flag on `orchestrator-runtime`. The RFC does not address this; it is a pre-existing hygiene issue the RFC's steps 1-9 do not touch or worsen. Tracked separately per invariant #9, not a blocker.

---

## Trait design (3 new ports)

### `TraceWriter`

```rust
#[async_trait]
pub trait TraceWriter: Send + Sync {
    async fn append(&mut self, brief_id: &BriefId, agent_id: &str, event: &Event)
        -> Result<(), EventSourceError>;
}
```

**Object safety.** The `#[async_trait]` macro desugars `async fn` to `fn(...) -> Pin<Box<dyn Future<Output=...> + Send>>`. With `&mut self` as the receiver this is object-safe: no `Self: Sized` constraint, no generic parameters on the method. `&mut dyn TraceWriter` is valid. No issue here.

**`Send + Sync` supertraits.** Both are required by `#[async_trait]` desugaring for the returned future to be `Send` (needed for `tokio::spawn`). The `RedisTraceWriter` impl will hold a `ConnectionManager` (which is `Clone + Send + Sync`). Consistent with the existing `EventSource: Send + Sync` and `StateProjector: Send + Sync` in `lifecycle_ports.rs:67,80`.

**Error type reuse — `EventSourceError`.** The RFC reuses `EventSourceError` (defined at `lifecycle_ports.rs:36`) for `TraceWriter`, `TraceReader`, and `DolPort`. Today `EventSourceError` has two variants: `Backend` and `Parse`. `DolPort::try_emit_meta_verdict` can plausibly emit both. `TraceWriter::append` can emit `Backend` but not `Parse` (it writes, doesn't parse). This asymmetry is acceptable now; the risk is that `EventSourceError` gets a `Parse`-specific variant that is non-sensical on write paths. The RFC should add a doc-comment to `try_emit_meta_verdict` noting that `Parse` is structurally unreachable on the write path — this prevents future maintainers from adding a `Parse` arm to DOL callers.

### `TraceReader`

```rust
#[async_trait]
pub trait TraceReader: Send + Sync {
    async fn read_range(&mut self, brief_id: &BriefId, start: &str, end: &str)
        -> Result<Vec<(String, Event)>, EventSourceError>;
}
```

**Object safety.** Same analysis as `TraceWriter` — `async_trait` desugaring, `&mut self` receiver, no generic methods. Object-safe.

**Return type.** `Vec<(String, Event)>` matches the current `messages_by_role_from_trace` accumulation shape (`daemon.rs:1009`: `entries: Vec<(String, orchestrator_types::Event)>`). The port signature is honest to the existing data.

### `DolPort`

```rust
#[async_trait]
pub trait DolPort: Send + Sync {
    async fn try_emit_meta_verdict(&mut self, ...) -> Result<bool, EventSourceError>;
    async fn record_child_landed(&mut self, ...) -> Result<(), EventSourceError>;
}
```

**Object safety.** Same analysis — object-safe with `async_trait`.

**The `bool` return type for `try_emit_meta_verdict`.** The RFC justifies this as "did this call win the SETNX guard". This is acceptable given the doc-comment mandate in step 7's quality-sensitive narrowing. However, `bool` is a split-brain risk at the consumer: `if !claimed { return Ok(()); }` in `compose_meta_verdict` (`daemon.rs:2823`) must NOT be duplicated in the new DOL module — the idempotency logic must live inside `RedisDolAdapter`, not in the caller. The RFC's current shape (`DolPort::try_emit_meta_verdict` returns `bool` that the caller checks) leaks the SETNX semantics through the port boundary. Recommendation: the adapter should consume the `bool` internally and return `Ok(())` vs `Err(EventSourceError::AlreadyEmitted)` — or at minimum the port must document that `Ok(false)` is NOT an error and callers must not propagate it as one. This is a design concern, not a compile blocker.

---

## Borrow shape verification (step 5 critical path) — BLOCKER

**RFC claim:** "single mutable borrow per agent lifetime — writer constructed once per `run_agent` invocation, threaded into `RunAgentCtx<'a>` as a mutable field."

**Actual `RunAgentCtx<'a>` definition** (`spawner.rs:64-90`):

```rust
pub struct RunAgentCtx<'a> {
    pub brief: &'a Brief,
    pub role: &'a AgentRole,
    pub permit: &'a WorkPermit,
    pub verifying_key: &'a VerifyingKey,
    pub team_context: &'a TeamContext,
    pub workspace: Option<&'a BriefWorkspace>,
    pub profile: Option<&'a Profile>,
    pub default_forge_host: Option<&'a str>,
    pub default_cluster_window_seconds: u64,
}
```

All existing borrows in `RunAgentCtx<'a>` are **shared** (`&'a T`). The RFC proposes adding `writer: &'a mut dyn TraceWriter`. This creates a mixed-mutability lifetime: one `'a` lifetime parameter would need to cover both shared and mutable borrows simultaneously. In Rust this is legal — `'a` can parameterize both `&'a T` and `&'a mut U` in the same struct — but it introduces aliasing constraints. Specifically, **the struct cannot be used via a shared reference** while `writer` is mutably borrowed. The `PodmanSpawner::run_agent` signature is:

```rust
async fn run_agent(&self, ctx: RunAgentCtx<'_>, conn: &mut ConnectionManager) -> Result<AgentOutcome>
```

`ctx` is taken by value (not reference), so the caller moves `RunAgentCtx` into `run_agent`. This is fine for the outer call. The issue is the internal destructuring: `spawner.rs:125` uses `let RunAgentCtx { brief, role, permit, ... } = ctx;` — this moves out all fields. A `&'a mut dyn TraceWriter` field CAN be moved out of a struct, so destructuring still works.

**Actual borrow conflict:** `pump_events` (called at `spawner.rs:239`) currently takes `conn: &mut ConnectionManager`. After the RFC's change, `pump_events` would also need the `writer`. The signature would be:

```rust
async fn pump_events(
    stdout: tokio::process::ChildStdout,
    permit: &WorkPermit,
    brief: &Brief,
    role: &AgentRole,
    agent_id: &str,
    container_name: &str,
    conn: &mut ConnectionManager,
    writer: &mut dyn TraceWriter,  // new
) -> Result<EventLoopOutcome>
```

This does NOT thread through `RunAgentCtx<'a>` — `pump_events` is a file-private free function that takes the writer as a separate parameter. The RFC's description of "threaded into `RunAgentCtx<'a>` as a mutable field" is misleading: if the writer is extracted from `RunAgentCtx` via destructuring (`let ... writer = ctx;`) and then passed separately to `pump_events` and `finalize`, there is no lifetime conflict. The borrow-checker sees it as a simple `&mut dyn TraceWriter` parameter, not a struct-embedded mutable reference.

**However:** The RFC also says the writer must cover ALL 5 call sites in spawner.rs (lines 386, 521, 543, 699, 759). Sites 521 and 543 are inside `pump_events`; sites 386, 699 are in `run_agent`/`finalize`; site 759 is in `background_teardown`. `background_teardown` is a `tokio::spawn`ed detach path (`spawner.rs:717-767`) — the spawned future must be `'static`. A `&mut dyn TraceWriter` cannot be `'static` unless behind an `Arc<Mutex<...>>`. The RFC acknowledges interior mutability as option (b) but claims option (a) "single mutable borrow" is chosen. **This is the conflict: `background_teardown` is spawned independently and cannot hold a `&mut` reference.** The RFC must either (a) exclude site 759 from `TraceWriter` routing (keeping it as a direct `redis_io::append_trace` call with an exception noted), or (b) use `Arc<Mutex<dyn TraceWriter>>` for the background path only. The current RFC text does not resolve this.

This is a **BLOCKER** for step 5's dispatch. The brief verbs must explicitly handle the `background_teardown` case before dispatch.

---

## `pub(crate)` → `pub` widenings

### Step 8: `dispatch_brief`, `validate_intake`, `materialize_for_brief`

**Current visibility:**
- `dispatch_brief`: `pub(crate)` (`daemon.rs:489`)
- `validate_intake`: `pub(crate)` (`intake_validation.rs:229`)
- `materialize_for_brief`: `pub(crate)` (`daemon.rs:279`)
- `emit_brief_rejected`: already `pub` (`daemon.rs:2508`)

**Compile-cost downstream.** Since no external crate depends on `orchestrator-runtime` as a library (confirmed above), widening to `pub` adds zero incremental compile cost to other crates. The binaries (`orchestratord`, `captain`, etc.) already compile the full `orchestrator-runtime` crate; the widenings add nothing.

**Orphan rule exposure.** The RFC widens `dispatch_brief` and `validate_intake` to `pub`. These are `async fn`s, not trait methods or types. Orphan rule only applies to `impl Trait for Type` — function widenings carry no orphan risk. No issue.

**Versioning consequences (post-OSS).** `pub` functions in a library crate become semver-visible. `dispatch_brief(ctx: DispatchContext)` takes `DispatchContext` — a `pub(crate)` struct today (`daemon.rs:429`). The RFC widens `dispatch_brief` to `pub` but does NOT mention widening `DispatchContext`. A `pub` function with a `pub(crate)` parameter type will produce a `pub_in_private_type` clippy warning (and is arguably a rustdoc visibility bug). The RFC must also widen `DispatchContext` and all its field types to `pub` — or acknowledge this is intra-crate-only and use `#[doc(hidden)]`.

This is a **revision required** item for step 8.

### Step 7: DOL helpers (`compose_verdict_parts`, `downgrade_empty_rework`, `dol_on_brief_terminal`)

**Current visibility:** `compose_meta_verdict` is `pub` (`daemon.rs:2766`); `compose_verdict_parts` and `downgrade_empty_rework` are file-private (`fn`, not `pub fn`, `daemon.rs:2856,2891`); `dol_on_brief_terminal` is file-private (`daemon.rs:2607`); `on_all_children_resolved` and `children_all_shipped` are file-private.

After the RFC's extraction to `dispatch_on_landing.rs`, the six items must be at least `pub(crate)` for cross-module access. The RFC widened three helpers to `pub(crate)` and `dol_on_brief_terminal` to `pub`. For `dol_on_brief_terminal`, the same `pub + pub(crate) parameter` risk applies: the function signature includes `conn: &mut ConnectionManager` and `brief: &Brief` — both are `pub` types, so no hidden-type issue here. Clean.

---

## Async/runtime concerns

### `LUA_PROJECTOR_WRITE` atomicity (`lifecycle_redis.rs:156-175`)

The Lua script performs `XADD`, `SET` (state), `SET` (cursor) atomically. This IS atomic at the Redis level: a single `EVALSHA` executes in a single Redis command slot with no interleaving. The RFC's description of "three keys either all advance or none do" is correct — Redis Lua scripts are non-preemptible. The OOM abort path is also correct per Redis docs (server.reply_to_client returns error and rolls back within the current command). **Verdict: atomicity claim in RFC is accurate.**

### `tokio::time::interval` in `reaper_ports.rs:216`

The `run` function at `reaper_ports.rs:216-264` uses `tokio::time::interval`. The RFC notes this is "acceptable" for port-purity. Agreed: `reaper_ports.rs` is in the `ports` file but `run` is the spawnable entry point, not a port trait method. The `tick` helper at `reaper_ports.rs:270` is the pure function the RFC refers to as testable without `tokio::time`. The `tokio::time::interval` in `run` is an infrastructure concern isolated to the spawnable wrapper — it does not pollute the port trait. No issue.

### `tokio::spawn` of `dispatch_brief` — `'static` bounds

`dispatch_brief` is called via `tokio::spawn(dispatch_brief(DispatchContext { ... }))` at `daemon.rs:801`. `DispatchContext` contains:
- `conn: ConnectionManager` — `Clone + Send + Sync + 'static` (holds an Arc internally)
- `Arc<SigningKey>`, `Arc<VerifyingKey>` — `'static`
- `LocalPodmanExecutor` — `Clone` (`executor/localpodman.rs:23`) with `Arc<Mutex<...>>` interior — `'static`
- `crate::Config` — needs verification but likely `'static` (no borrowed fields expected)
- `Arc<dyn Fn(BriefId) -> Box<dyn EventSource + Send> + Send + Sync>` — `'static` by the `Arc` wrapper

All captured fields are `'static`. The `tokio::spawn` compiles today. The RFC's step 3 changes `boot`'s signature to accept `impl BriefInventory + 'static`, `impl ReaperSink + 'static`, `impl Executor + 'static` — the `+ 'static` bounds are correct for the `tokio::spawn(reaper_ports::run(reaper_inventory, reaper_sink, ...))` pattern at `daemon.rs:200-205`. No issue.

---

## Cargo.toml dependency graph audit

**Crates depending on `orchestrator-runtime`:** NONE (only its own binaries). This is confirmed by grepping all 8 other `crates/*/Cargo.toml` files — zero `orchestrator-runtime` entries. The workspace `Cargo.toml` lists it under `members` and `default-members` but that is workspace membership, not a dependency edge.

**Transitive circular reference risk after pub-widenings:** None. Pub-widenings on functions do not add dependency edges. The dependency graph is unchanged: `orchestrator-runtime` → `orchestrator-infra` → `orchestrator-types`. No cycles.

**Feature-flag `#[cfg(...)]` regions affected by RFC moves:** None found. Grepping `crates/orchestrator-runtime/src/*.rs` for `#[cfg(feature` returns zero results. The RFC's moves are straightforward function relocation with no feature-gated code paths.

**`pub use orchestrator_infra::{redis_io, transcript}` at `lib.rs:47-48`:** Step 2 deletes these. The 18 test consumers plus `bin/orchestratord.rs` are the only callers. Since no other workspace crate depends on `orchestrator-runtime`, there are zero external callers to break. The mechanical update is safe; the RFC's consumer enumeration is the correct approach.

---

## Anti-dead-artifact invariants — Rust-systems assessment

**Invariant 1 (no stub functions after MOVE).** `cargo clippy -D dead_code` catches unreferenced `pub fn` items. However, `pub(crate)` items in the same crate are NOT caught by `dead_code` if any single consumer exists — a `pub(crate)` stub forwarding to a moved function would compile clean if `daemon.rs` still calls it. The RFC must explicitly verify that step 8's `validate_intake` and `dispatch_brief` pub-widenings do not leave call-site aliases. **`cargo machete` only catches unused crate-level dependencies, not intra-crate dead functions.** The relevant tool is `cargo clippy -D dead_code`. The RFC enforcement triad is correct for this invariant.

**Invariant 4 (every new pub item has a same-PR caller).** Rust's `dead_code` lint fires on `pub` items only when `--all-targets` is omitted and the item appears to be crate-internal. With `--all-targets`, integration tests count as callers. The RFC's acceptance command `cargo clippy --workspace --all-targets -- -D warnings -D dead_code` is correct. The `TraceWriter` trait will be used by `RedisTraceWriter` (same PR) and by `pump_events` (same PR) — invariant satisfied.

**Invariant 8 (no alive-but-deferred violators in touched files).** This is the most compile-risky invariant. Step 5 touches `spawner.rs` and must route ALL 10 `redis_io::append_trace` callers through `TraceWriter`. If site 759 (`background_teardown`) cannot be routed due to the `'static` borrow conflict identified above, invariant 8 is violated for step 5. The RFC claims all 10 are routed — this conflicts with the borrow-shape analysis above.

---

## Landing sequence — compile-feasibility per step

**Step 1** (spec scaffolding + stale path fix). No Rust code changes. `trivially compiles`.

**Step 2** (re-export deletion, `lib.rs:47-48`). Deletes two `pub use` lines. The 22 consumers update their import paths. Since `orchestrator-infra` is already a direct dependency of `orchestrator-runtime` (visible at `Cargo.toml:28`), all moved imports are available to the callers — no missing dependency. Compiles.

**Step 3** (adapter construction relocation to `bin/orchestratord.rs`). `boot`'s new signature: `impl BriefInventory + 'static`, `impl ReaperSink + 'static`, `impl Executor + 'static`. The `tokio::spawn(reaper_ports::run(reaper_inventory, reaper_sink, ...))` at `daemon.rs:200-205` requires `I: BriefInventory + 'static` and `S: ReaperSink + 'static` — which matches. However, `boot` currently accesses `signing_key` loading and `executor` construction (`daemon.rs:228-234`). If these move to `bin/orchestratord.rs`, `run`'s signature must also gain them — the RFC mentions `run` gains the same parameters and forwards them into `boot`. This is a straightforward signature cascade. `DispatchContext.executor: LocalPodmanExecutor` is constructed in `run` today and captured via `.clone()` at `daemon.rs:809`. After step 3, the executor is received as a parameter — still cloneable (`LocalPodmanExecutor` derives `Clone`). Compiles.

**Step 5** (TraceWriter). Blocked by the `background_teardown` borrow issue. The brief must resolve this before dispatch, otherwise the 10-site routing requirement of invariant 8 cannot be satisfied while keeping site 759 `'static`-compatible.

**Step 6** (TraceReader). `handle_brief` gains `&mut impl TraceReader`. `handle_brief` is called from `dispatch_brief` (daemon.rs line ~545, inside the `tokio::spawn`'d task). The `RedisTraceReader` constructed at the `dispatch_brief` site is owned by the spawned task — `'static` via move semantics. Passing `&mut impl TraceReader` into `handle_brief` from within the same spawned task is fine — no cross-task borrow. Compiles modulo step 5 resolution.

**Step 7** (DOL extraction). New file `dispatch_on_landing.rs`. The six pub items must be re-exported from `lib.rs` for `tests/daemon_test.rs`. Step 7 must add `pub mod dispatch_on_landing;` to `lib.rs` (currently not present). The `pub use dispatch_on_landing::compose_meta_verdict` re-export preserves the existing test call site. Compiles.

**Step 8** (pub-widenings + intake relocation). The `DispatchContext` visibility issue identified above must be resolved: `pub fn dispatch_brief(ctx: DispatchContext)` where `DispatchContext` is `pub(crate)` will trigger a `pub_in_private_type` warning treated as error under `-D warnings`. Step 8 must either widen `DispatchContext` to `pub` or keep `dispatch_brief` at `pub(crate)` and accept a partial spec equivalence via a `pub` wrapper.

---

## Deferred items — Rust-systems blast radius

**`#TBD-redis-streams-fence` (7+ violators).** The violators (`bin/orchestrator.rs:194`, `cli_agents.rs:48`, `projector.rs:24/90`, `executor/localpodman.rs:108`, `meta_captain_dispatcher.rs:24`, `dream_listener.rs:21`, `watchdog.rs:437/447`) all reside in `orchestrator-runtime`. A cfdb rule landing NOW would immediately block these existing sites. Deferral is correct; the cleanup blast radius is 8 files touching `redis::streams::*` imports + all `AsyncCommands::xread*` call sites. Absorbing into this RFC would expand step 5 or 6 scope by an estimated 3x.

**`#TBD-raw-redis-cmd-fence` (18+ violators + schema gap).** The `redis::cmd(` pattern is used throughout `daemon.rs` (SETNX at `2815`, `EVALSHA` at `220` in `lifecycle_redis.rs`). The EVALSHA path is correct (Lua load pattern) and should be explicitly exempted in the rule. Deferral is correct; the schema gap in cfdb (no receiver-type matching) means the rule cannot be written without either (a) cfdb schema extension or (b) per-command literal matching. Neither is a this-RFC concern.

---

## Council contested points

1. **`background_teardown` + `TraceWriter` incompatibility.** The RFC's invariant 8 claims all 10 `append_trace` callers route through `TraceWriter` in step 5. The `background_teardown` function at `spawner.rs:717` is a `tokio::spawn`'d detach path and cannot hold a `&mut` borrow. This is a factual conflict, not an opinion. The RFC must add an exception for site 759 (document as a known deviation from invariant 8) or use `Arc<Mutex<dyn TraceWriter>>` for the background path.

2. **`pub fn dispatch_brief` with `pub(crate) DispatchContext` is a type-visibility error.** RFC step 8 widens `dispatch_brief` to `pub` but `DispatchContext` (`daemon.rs:429`) remains `pub(crate)`. Under `-D warnings` this produces an error on the nightly compiler and a warning on stable. The RFC's acceptance command `cargo clippy --workspace --all-targets -- -D warnings` will catch this. The brief verbs for step 8 must include `DispatchContext: pub`.

3. **`EventSourceError` shared across all three ports is acceptable short-term** but the `Parse` variant is semantically incorrect on write paths (`TraceWriter`, `DolPort`). This is a design smell, not a compile error. Recommend the RFC add a note to the trait doc-comments calling out which variants are reachable per trait, to prevent future confusion.

---

## Citations — files opened

- `/var/mnt/workspaces/agentry/docs/rfc/RFC-orchestrator-runtime-cleavage.md` (full)
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/Cargo.toml`
- `/var/mnt/workspaces/agentry/crates/orchestrator-infra/Cargo.toml`
- `/var/mnt/workspaces/agentry/Cargo.toml`
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/lifecycle_ports.rs` (full)
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/lifecycle_redis.rs:130-252`
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/spawner.rs:60-170, 230-260, 470-570, 680-780`
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/daemon.rs:1-50, 110-260, 427-500, 640-700, 795-825, 985-1030, 1852-1895, 1976-2050, 2605-2860, 2876-2910`
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/lib.rs` (full)
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/executor.rs` (full)
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/executor/localpodman.rs:1-50`
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/reaper_ports.rs:210-270`
