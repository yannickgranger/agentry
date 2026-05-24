# SOLID r1 — orchestrator-runtime cleavage RFC

## Verdict: RATIFY WITH REVISIONS

The RFC correctly identifies bounded-context misalignment as the root cause of
complexity. The port abstractions are architecturally sound. Two revisions are
required before merge: (1) `DolPort` must be split per ISP (see below); (2)
the `TraceWriter` LSP contract is ambiguous — the trait's apparent contract
("append a trace event") conceals a mandatory second side-effect that callers
cannot observe or test. One additional unnamed violation (SRP in `setup_brief`)
is flagged below.

---

## SRP analysis — 3 MIXED offenders

### `daemon.rs::run` (line 643)

**Current responsibilities (reasons to change):**

1. XREAD cursor management — reads from `agentry:briefs`, persists cursor to
   `STREAM_INTAKE_CURSOR_KEY` (`daemon.rs:661-673`). Changes if Redis stream
   key naming or persistence semantics change.
2. Intake validation coordination — invokes `validate_intake` gate chain AND
   the post-Accept anchor-validation block (`daemon.rs:701-784`) inline.
   Changes when gate rules change (same reason intake_validation changes).
3. Dashboard body backfill — calls `backfill_body_key` at `daemon.rs:792`.
   Changes when the dashboard's body-key contract changes.
4. Permit acquisition and task spawn — `acquire_project_permit` +
   `tokio::spawn(dispatch_brief(...))` at `daemon.rs:796-813`. Changes when
   concurrency policy changes.
5. Adapter construction (pre-RFC) — `LocalPodmanExecutor::new` at
   `daemon.rs:234` (inside `boot`), reaper construction at
   `daemon.rs:196-199`. Changes when infra adapter signatures change.

**Post-RFC responsibilities (after step 3 moves construction, step 8 moves
anchor-validation):**

1. XREAD cursor management (unchanged).
2. Intake gate chain delegation — single call to `validate_intake_full`.
3. Permit acquisition and task spawn (unchanged).

**SRP violation reduced?** YES — from 5 reasons to 3. Responsibility 2 shrinks
from "validate + anchor-validate inline" to "delegate to validate_intake_full".
Responsibility 5 (construction) moves to `bin/orchestratord.rs`. The residual
is still ~3 reasons, which is an improvement but not pure. The architectural win
is correct.

---

### `daemon.rs::handle_brief` (line 1976, RFC references line 1852 — the
function body starts at line 1976 post-#968)

**Current responsibilities:**

1. Brief setup — calls `setup_brief` (team topology, role list, team
   validation). Changes when topology-fetch semantics change.
2. DAG walk orchestration — `compute_ready`, `prepare_runs`, `fan_out_runs`,
   `process_outcomes`, `dispatch_reworks`, `await_fsm_settled`. Changes when
   the DAG execution model changes.
3. Raw trace reconstruction — `messages_by_role_from_trace` at
   `daemon.rs:2089` calls `conn.xrange_count` at `daemon.rs:998` (raw Redis
   stream access). Changes when the trace stream format or key naming changes.
4. Terminal state writes — `write_team_terminal_state` +
   `emit_terminal_verdict` calls at `daemon.rs:2103, 2120-2128, 2148`.
   Changes when the verdict/state write protocol changes.
5. Workspace teardown routing — workspace destroy/keep logic after verdict
   (`daemon.rs:2415-2445`). Changes when workspace lifecycle policy changes.

**Post-RFC responsibilities:**

1. Brief setup delegation (unchanged — still calls `setup_brief`).
2. DAG walk orchestration (unchanged core loop).
3. Trace reconstruction — delegated to `lifecycle_driver.rs::messages_by_role_from_trace`
   via `TraceReader` port (step 6).
4. Terminal state writes — collapsed into `lifecycle_driver::close_team_brief`
   (step 8).
5. Workspace teardown routing (NOT addressed in this RFC — deferred).

**SRP violation reduced?** PARTIAL. Responsibilities 3 and 4 leave. But
responsibility 1 (setup_brief), 5 (workspace teardown), and 2 (DAG walk) all
remain. The workspace teardown responsibility (#5) is not even deferred — it
simply stays. That means `handle_brief` post-RFC still has 3 reasons to change:
topology-fetch semantics, DAG execution model, and workspace lifecycle policy.

---

### `spawner.rs::pump_events` (line 476)

**Current responsibilities:**

1. stdout line reading via `BufReader::lines()` with wall-clock timeout.
   Changes when the I/O buffering or timeout policy changes.
2. Permit enforcement — `check_tool_call` per `ToolCall` event, container kill
   on violation (`spawner.rs:506-527`). Changes when permit policy changes.
3. Outbox and findings accumulation (`spawner.rs:531-542`). Changes when
   routing/finding structures change.
4. Terminal detection (`ev.is_terminal()`). Changes when the terminal-event
   protocol changes.
5. Redis trace write — `redis_io::append_trace` at `:521, :543`.
   Changes when Redis stream format/key changes.
6. Delivery record — `delivery::record` at `:522, :544`. Changes when the
   delivery ledger contract changes.

**Post-RFC responsibilities:**

1. stdout reading + timeout (unchanged).
2. Permit enforcement (unchanged, with `Executor::stop` for container kill).
3. Outbox and findings accumulation (unchanged).
4. Terminal detection (unchanged).
5+6. Trace + delivery write — delegated to `&mut impl TraceWriter` (step 5).

**SRP violation reduced?** YES — from 6 reasons to 4. The infra-dependency
responsibilities (5 and 6) leave behind the port. The permit kill path changes
from a raw `podman` call to `Executor::stop`, which is the correct DIP inversion.
Residual: 4 reasons is still multi-responsibility but the TCP-flush of infra
coupling is the architecturally correct first cut.

---

## ISP analysis — 3 new ports

### `TraceWriter`

**Methods (from RFC §New ports):**
```rust
async fn append(&mut self, brief_id: &BriefId, agent_id: &str, event: &Event)
    -> Result<(), EventSourceError>;
```

**ISP fit:** Single-method trait — ISP cannot be violated by a one-method
trait. Every caller (`spawner.rs:386`, `:521`, `:543`, `:699`, `:759`,
`daemon.rs:616`, `:1682`, `:1819`, `:2394`, `lifecycle_driver.rs:584`) calls
`append`. ISP is satisfied.

**One concern that is NOT ISP but is LSP (addressed below):** the `append`
method signature says "append a trace event", but the production impl
`RedisTraceWriter` fires BOTH `redis_io::append_trace` AND `delivery::record`
internally. This is a hidden responsibility leaking through an apparently
minimal interface — addressed in the LSP section.

### `TraceReader`

**Methods:**
```rust
async fn read_range(&mut self, brief_id: &BriefId, start: &str, end: &str)
    -> Result<Vec<(String, Event)>, EventSourceError>;
```

**ISP fit:** Single-method trait. The sole caller is `messages_by_role_from_trace`
(after move to `lifecycle_driver.rs`). ISP is satisfied.

**Observation:** `start`/`end` are stringly-typed Redis stream IDs. A more
expressive type (e.g. `StreamId`) would improve the interface, but ISP does
not mandate this — it is a type-fidelity concern for the Rust Systems lens.

### `DolPort`

**Methods:**
```rust
async fn try_emit_meta_verdict(&mut self, meta_brief_id, verdict, idempotency_ttl_seconds)
    -> Result<bool, EventSourceError>;
async fn record_child_landed(&mut self, parent_brief_id, child_brief_id)
    -> Result<(), EventSourceError>;
```

**ISP violation — CONFIRMED.** The two methods are consumed by DIFFERENT
callers:

- `try_emit_meta_verdict` is called from `compose_meta_verdict`
  (`daemon.rs:2766`) — the meta-verdict composition path.
- `record_child_landed` is called from `dol_on_brief_terminal`
  (`daemon.rs:2607`) — the per-child landing path.

No single caller of `DolPort` calls both methods in the same code path. The
two methods serve different reasons to change:
- `try_emit_meta_verdict` changes when the idempotency guard (SETNX) or the
  verdict stream key changes.
- `record_child_landed` changes when the children_pending set or
  children_verdicts list key schema changes.

**ISP prescription:** split into `DolEmitPort` (one method:
`try_emit_meta_verdict`) and `DolRecordPort` (one method: `record_child_landed`).
`compose_meta_verdict` takes `&mut impl DolEmitPort`. `dol_on_brief_terminal`
takes `&mut impl DolRecordPort`. `RedisDolAdapter` may implement both. No caller
depends on traits it doesn't use.

**This is a revision requirement — not a blocking rejection.**

---

## DIP analysis

### `daemon.rs` direct `ConnectionManager` borrow

`daemon.rs:643` `run` takes no infra dependencies; it constructs them via
`boot` which calls `redis_io::connect` at `daemon.rs:128`, `154`, `161`, and
constructs `LocalPodmanExecutor` at `daemon.rs:234`. Post-step-3, construction
moves to `bin/orchestratord.rs` — correct DIP direction: `run` will depend on
`impl Executor` (abstraction), not `LocalPodmanExecutor` (infra).

However, `run` still receives and passes `&mut ConnectionManager` internally.
The RFC does NOT port-abstract the Redis connection itself; every function
in `daemon.rs` at `handle_brief`, `setup_brief`, `dol_on_brief_terminal`, etc.
takes `conn: &mut ConnectionManager` directly. This is a residual DIP violation
the RFC acknowledges but does not address. The three new ports abstract specific
READ/WRITE paths but the connection itself remains a direct infra dependency
flowing through every call frame. The RFC's non-goal ("no new traits beyond the
three ports declared below") accepts this deliberately — naming it here so the
council record is complete.

### `messages_by_role_from_trace` (`daemon.rs:992`)

This function takes `conn: &mut ConnectionManager` and calls
`conn.xrange_count` returning `redis::streams::StreamRangeReply` — a Redis
type leaking into application logic at `daemon.rs:997`. Post-step-4/6, the
raw call extracts to `redis_io::read_trace_range` and then the whole function
moves behind `TraceReader`. This is the most concrete DIP inversion in the
RFC and it is correctly sequenced.

### `spawner.rs` direct infra calls

`spawner.rs:13` imports `redis_io` and `delivery` directly. The five
`redis_io::append_trace` + two `delivery::record` paired calls at
`:386/:521/:543/:699/:759` are all direct infra dependencies in application
code. Step 5's `TraceWriter` port routes all ten workspace callers. This is
the correct inversion. The concern is that `delivery::record` is absorbed
INSIDE the adapter (`RedisTraceWriter`) rather than exposed as a separate port
— which means `delivery` becomes a `TraceWriter`-private infra dependency.
This is acceptable if `delivery::record`'s contract is documented in the
adapter (RFC step 5 adds `outcome.md` declaration), but it creates a hidden
reason to change `RedisTraceWriter` that is invisible to its port interface.

---

## OCP analysis

### Adding a new substrate (Nomad, Docker)

The `Executor` trait (`executor.rs:21`) is already the correct extension point
— `dispatch`, `events`, `signal`, `await_outcome`. Post-RFC step 3 moves
`LocalPodmanExecutor::new` to `bin/orchestratord.rs` and `daemon::boot` gains
`impl Executor + 'static` as a parameter. New substrates add a new impl of
`Executor`; no modification of `daemon.rs` or `spawner.rs` is required. OCP
is satisfied for this dimension.

The concern is `pump_events` in `spawner.rs`: it still takes
`conn: &mut ConnectionManager` directly (post-RFC it gains `&mut impl TraceWriter`
but the permit-kill path calls `Executor::stop` — this replaces the raw
`podman stop` call at `spawner.rs:523-526`, which is the correct extension
point). OCP is satisfied post-RFC for new substrates.

### Adding a new dreaming-crew member

`DolPort::try_emit_meta_verdict` has an `idempotency_ttl_seconds: u64`
parameter. This parameter passes through to the SETNX EX guard. If a new
dreaming-crew member needs a different idempotency window, this is a parameter
change (OCP-friendly — caller passes a different value). No modification of
the trait or adapter is required. OCP is satisfied.

However, `on_all_children_resolved` (`daemon.rs:2659`) has a hardcoded
`DOL_VERIFIER_TOPOLOGY: &str = "agentry-verify-v0"` at `daemon.rs:2601`.
Adding a new verification topology requires modifying `on_all_children_resolved`
or the RFC-proposed `dispatch_on_landing.rs`. This is an OCP violation the RFC
does not name.

**Unnamed OCP violation:** `on_all_children_resolved` closes over a hardcoded
topology string. Extension (new verifier topology) requires modification. The
RFC should note this or defer a typed `VerifierTopology` port.

---

## LSP analysis

### `RedisTraceWriter` impl of `TraceWriter`

The `TraceWriter` trait contract (from RFC §New ports) reads:
```rust
async fn append(..., event: &Event) -> Result<(), EventSourceError>;
```

The RFC states: "Production `RedisTraceWriter` fires both `redis_io::append_trace`
AND `delivery::record` in one call."

This is a LSP contract ambiguity: a caller reading the trait method name
`append` and its return type cannot know that calling `append` also writes
to the delivery ledger. If a test double implements `TraceWriter` and only
stubs `append_trace` behaviour (not `delivery::record`), tests will pass but
production behaviour differs. This is not a full LSP violation (the contract
is not contradicted — it is merely silent about the second side-effect), but
it is a contract comprehension hazard.

**Prescription:** the `TraceWriter` trait doc-comment MUST state the compound
contract verbatim: "Implementations MUST record the event in the delivery
ledger in the same call." Any test double that implements `TraceWriter` without
implementing the delivery side is then an unfaithful double detectable by
reading the contract. The RFC does add `outcome.md` declaration (step 5), but
the compound contract must also appear in the trait's Rust doc-comment, not
only in the spec file.

### `RedisDolAdapter` impl of `DolPort::try_emit_meta_verdict`

The RFC states the trait "claims atomic emission" but the impl "inherits the
SETNX-then-XADD race." This IS an LSP violation: the method name
`try_emit_meta_verdict` with return type `Result<bool, ...>` implies that a
`Ok(true)` result means "emission was claimed and will complete." If the
process crashes between SETNX and XADD, `Ok(true)` was returned but the
verdict never appeared. The trait's observable contract is violated by the
production impl under crash conditions.

The RFC acknowledges this as an inherited bug. The LSP lens adds: the trait
doc-comment MUST state the exact invariant the impl provides, which is
"SETNX-claim is atomic; XADD is not guaranteed if process crashes between the
two commands." Without this, any future re-impl that tries to satisfy the
stronger contract will diverge on the re-entry behavior (the existing 24h TTL
idempotency guard uses the SETNX key to block re-entry — a re-impl that
makes the XADD atomic via Lua would still set the same key, preserving the
guard, but the contract the trait claims needs to be written down).

---

## Component-principles analysis

### CCP (Common Closure) per affected module

**`daemon.rs` (3207 LOC today):**

Does NOT close over a single reason to change. Current domain import signature
spans: `reaper_ports`, `reaper_redis`, `redis_io`, `state`, `permit`,
`delivery`, `workspace`, `lifecycle_driver`, `lifecycle_ports`, `lifecycle_redis`,
`projector`, `intake_validation`, `materialization`, `auth_probe`, `team_validator`
(all visible from `daemon.rs:1-120` use block). This is 15+ distinct domain
dependencies — each is a separate reason to change.

Post-RFC: `daemon.rs` loses `reaper_redis` (step 3), `redis_io::append_trace`
at 4 sites (step 5), raw `xrange_count` (step 6), DOL functions (step 7),
anchor-validation block (step 8). The import signature shrinks. CCP improves
but does not close to single-closure — `daemon.rs` will still import
`intake_validation`, `lifecycle_driver`, `permit`, `redis_io`, `workspace`.

**`lifecycle_ports.rs` (14.9 KB, two existing traits + 3 proposed):**

Today: closes over "port traits for brief lifecycle state stream." Adding
`TraceWriter`, `TraceReader`, `DolPort` as the RFC proposes adds three new
reasons to change to a file that currently has two. The file's closure shape
is "all lifecycle/state-stream port traits" — this is still ONE reason to
change IF AND ONLY IF we define "brief lifecycle ports" as the single domain.

However, `DolPort` is an orchestration port, not a state-stream port. Its
owning spec H2 is `orchestration.md ## DispatchOnLanding`, not
`brief_state_stream.md`. Adding it to `lifecycle_ports.rs` means the file's
domain closure spans two bounded contexts: `brief_state_stream` AND
`orchestration`. This is a CCP violation.

**CCP prescription:** `DolPort` should land in a new `orchestration_ports.rs`
file (analogous to `reaper_ports.rs`), anchored by `orchestration.md ##
DispatchOnLanding`. `lifecycle_ports.rs` remains the `brief_state_stream`
port file. `TraceWriter` and `TraceReader` belong in `lifecycle_ports.rs`
(they are state-stream ports). `DolPort` does not.

---

### SDP (Stable Dependencies) per affected dependency edge

**`orchestrator-runtime → orchestrator-infra` (today):**

`lib.rs:47-48` re-exports `orchestrator_infra::redis_io` and config types.
This makes `orchestrator-runtime` depend on `orchestrator-infra` at the
crate level. Instability of `orchestrator-runtime` (I = high — it changes
constantly with new briefs/features) depending on `orchestrator-infra`
(I = moderate — changes when Redis API changes) is directionally acceptable
(unstable depends on more-stable). Step 2 removes the re-exports but does
NOT remove the Cargo.toml dependency — the crate-level dep remains. SDP
direction is already acceptable; step 2 is hygiene, not an SDP fix.

**New edges from this RFC:**

- `dispatch_on_landing.rs → lifecycle_ports.rs` (via `DolPort`) — `dispatch_on_landing` is volatile (new module, actively evolving); `lifecycle_ports` is more stable (port-only file, changes rarely). SDP direction: unstable → stable. CORRECT.
- `spawner.rs → lifecycle_ports.rs` (via `TraceWriter`) — `spawner` is volatile; `lifecycle_ports` is stable. CORRECT.
- `daemon.rs → intake_validation.rs` (via `validate_intake_full`) — both volatile. SDP concern: two volatile components depending on each other. The dep direction is `daemon → intake_validation`, which is acceptable if `intake_validation` is treated as a stable contract module. The RFC implicitly stabilises it by adding a named function `validate_intake_full`. No SDP violation but watch for bidirectional coupling.

### SAP (Stable Abstractions) Main Sequence distance estimate

For the 3 new port traits + 2 new bounded context H2s, estimating from static
structure:

**`TraceWriter` (in `lifecycle_ports.rs`):**
- A = 1/1 (one pub type, it is a trait = abstract). A = 1.0.
- Ce (efferent from `lifecycle_ports`) ≈ 3 (depends on `EventSourceError`,
  `BriefId`, `Event` from `orchestrator_types`).
- Ca (afferent into `lifecycle_ports`) ≈ 10 callers (5 spawner + 4 daemon + 1
  lifecycle_driver). I = Ce/(Ca+Ce) ≈ 3/13 ≈ 0.23.
- D = |A + I - 1| = |1.0 + 0.23 - 1| = 0.23. Within the Main Sequence
  corridor (D < 0.3). HEALTHY.

**`DolPort` (in `lifecycle_ports.rs` as proposed, or new
`orchestration_ports.rs`):**
- A = 1/1. A = 1.0.
- Ce ≈ 3 (same orchestrator_types deps).
- Ca ≈ 2 (`compose_meta_verdict`, `dol_on_brief_terminal`). I = 3/5 = 0.6.
- D = |1.0 + 0.6 - 1| = 0.6. ZONE OF USELESSNESS (too abstract for its
  number of callers). This reinforces the ISP split prescription — splitting
  into `DolEmitPort` + `DolRecordPort` doubles the afferent coupling per trait
  while keeping the same Ce, reducing D toward 0 per trait.

**`dispatch_on_landing.rs` (new module, post-RFC):**
- A ≈ 0.17 (1 abstract type `DolPort` out of 6 pub items — mostly pub fns).
- Ce ≈ 5 (imports `lifecycle_ports`, `redis_io`, `orchestrator_types`, `outcome`,
  `briefing`). Ca ≈ 1 (`daemon::dispatch_brief` calls `dol_on_brief_terminal`).
- I = 5/6 ≈ 0.83.
- D = |0.17 + 0.83 - 1| = 0.0. On the Main Sequence. HEALTHY.

---

## Anti-dead-artifact invariants (9 invariants)

1. **No stub functions left behind by MOVE.** SOLID defence: SRP. If a forwarding
   stub remains, the old module retains a reason to change (it still has the
   function's maintenance surface). Defence is complete — `cargo clippy -D
   dead_code` catches forwarding stubs that have no callers after the MOVE.

2. **No orphan spec H2s after MOVE.** SOLID defence: SRP. An H2 anchoring a
   non-existent qname means the spec still claims ownership of something the
   code no longer has — two modules with one reason to change. Defence
   complete via `graph-specs check`.

3. **No orphan `pub use` re-exports.** SOLID defence: DIP. A `pub use` that
   re-exports an infra type is a DIP leak sustained in the API surface.
   Defence complete — `cargo machete` catches unused re-exports.

4. **Every new pub item has a same-PR caller.** SOLID defence: SRP + dead-code
   fence. Without a caller, a new `pub trait` is not yet a contract — it is
   a phantom interface. Dead_code lint enforces. Defence complete.

5. **Every new spec H2 has a same-PR anchor.** SOLID defence: REP. An H2
   without a backing item cannot be released as a component — it anchors
   nothing. Defence complete via `graph-specs check`.

6. **Every CREATE verb cites the spec section.** SOLID defence: OCP. A CREATE
   without spec citation may duplicate an existing concept (split-brain). OCP
   says extend, not create. Defence: citation forces the author to look for
   the existing extension point. Adequate.

7. **Every removed concept is removed everywhere.** SOLID defence: SRP. A
   stale "(was at daemon.rs:N)" comment is a second responsibility for the
   file — it carries archaeological history. Defence: reviewer + clippy.
   Adequate.

8. **No alive-but-deferred cfdb violators in touched files.** SOLID defence:
   CCP. If step 5 touches `spawner.rs` and leaves 2 of 5 `append_trace`
   callers unported, the file has a partial fence — two closure shapes
   coexist. Defence: invariant 8 mandates full cleanup per touched file.
   The enforcement (cfdb rule + clippy) is adequate.

9. **Deferred items track to filed issues, not "follow-up RFCs."** SOLID
   defence: REP. An unfiled deferral cannot be released as a component. The
   issue number is the release anchor. Defence adequate.

---

## Landing sequence (9 steps) — SOLID coverage

**Step 1 (Spec scaffolding):** REP. Creates the release unit
(`orchestration.md`) without backing code yet. Acceptable because the H1 alone
is a valid partial spec; no H2 lands until step 5+.

**Step 2 (Remove lib.rs re-exports):** DIP. Removes infra types from the
runtime crate's public API. SDP corollary: reduces the coupling surface of
`orchestrator-runtime → orchestrator-infra` at the public boundary.

**Step 3 (Move adapter construction to bin/orchestratord.rs):** DIP. The
application layer (daemon) stops constructing infra adapters. The binary
(composition root) takes responsibility. This is the canonical DIP pattern.
SRP benefit: `daemon::boot` loses the construction responsibility.

**Step 4 (Extract raw xrange to redis_io):** DIP preparation step. Does not
introduce a port yet; `messages_by_role_from_trace` still takes
`&mut ConnectionManager`. Step 6 completes the inversion. Step 4 alone is
incomplete DIP but is sequenced correctly to avoid a dead-code violation.

**Step 5 (TraceWriter port):** SRP for `pump_events` (loses infra write
responsibilities 5+6). ISP satisfied (one-method trait). DIP: spawner depends
on `TraceWriter` abstraction, not `redis_io`. **Also affects `daemon.rs`
SRP:** 4 direct `redis_io::append_trace` sites at `daemon.rs:616/1682/
1819/2394` move behind the port, reducing daemon's infra dependency surface.

**Step 6 (TraceReader port):** SRP for `handle_brief` (loses raw trace
reconstruction). DIP: `handle_brief` will depend on `impl TraceReader`, not
`redis::streams::StreamRangeReply`. ISP: one-method trait.

**Step 7 (DolPort + dispatch_on_landing extraction):** SRP for `daemon.rs`
(loses 300 LOC DOL block). REP: `dispatch_on_landing.rs` becomes a releasable
component with its own spec H2. ISP concern: `DolPort` bundles two independent
responsibilities (see ISP section above).

**Step 8 (Intake relocation):** SRP for `daemon::run` (anchor-validation block
leaves). OCP: `validate_intake_full` is the new extension point for intake
gates — adding gate 7 means extending `validate_intake_full`, not modifying
`daemon::run`. SRP also for `handle_brief` (`## TeamOrchestrationLoop` H2
anchors its new focused purpose).

**Step 9 (cfdb rules):** ADP. Rules prevent new cycles from forming between
bounded contexts. 9a (`arch-ban-connectionmanager-in-ports`) enforces DIP in
port files. 9b (`arch-ban-adapter-construction-in-lib`) enforces DIP at the
composition root boundary. 9c (`arch-ban-dol-callers`) enforces SRP for
`dispatch_on_landing` (only it and its test may call DOL functions).

---

## Deferred items

**`#TBD-borderline-decompose` (BORDERLINE offenders `bin/captain.rs::main`
c18, `agentry-role-runtime/claude.rs::stream_claude_inner` c17):**

SRP-honest? NO for `bin/captain.rs::main`. Deferring it means the binary
continues to have multiple reasons to change (CLI parsing, sub-command
dispatch, session management) without a spec home. The RFC's carve-out clause
("bin/captain.rs::main is NOT a BriefSequencer") is SRP-correct (it is not
a BriefSequencer), but it does not name what it IS. Deferral is architecturally
incomplete — the function is spec-orphan and will accrete responsibilities in
future sessions.

**`#TBD-spawner-preflight-projector`:**

`spawner.rs:309-310` constructs a `StateProjector` (infra adapter) directly.
Deferring this means `pump_events` will have a clean `TraceWriter` injection
via step 5, but `preflight` (called before `pump_events`) still has a direct
infra construction. The SRP/DIP inconsistency within `spawner.rs` will
persist: same file, different injection disciplines. This is not a blocker for
this RFC, but the deferred issue should record the specific DIP violation
(construction at `spawner.rs:309-310`) so it can be resolved consistently.

---

## Council contested points (SOLID lens dissents)

**Dissent 1 — `DolPort` ISP violation is not deferred, it is a pre-merge
revision.**

The RFC places `DolPort` in `lifecycle_ports.rs` as a two-method trait. The
two methods are consumed by disjoint callers. Per ISP, this is a required split
before merge. Splitting into `DolEmitPort` + `DolRecordPort` has zero runtime
cost, avoids the SAP Zone of Uselessness metric (D=0.6), and prevents future
callers from depending on both methods when they only need one. This is a
structural correctness issue, not a preference.

**Dissent 2 — `DolPort` belongs in a new `orchestration_ports.rs`, not
`lifecycle_ports.rs`.**

`lifecycle_ports.rs` is anchored by `brief_state_stream.md`. `DolPort` is
anchored by `orchestration.md ## DispatchOnLanding`. Placing it in
`lifecycle_ports.rs` violates CCP (the file closes over two bounded contexts
post-merge) and makes `brief_state_stream.md`'s H2s implicitly depend on
`orchestration.md` semantics. A new `orchestration_ports.rs` file collocated
with `dispatch_on_landing.rs` satisfies CCP and makes the bounded-context
ownership visible at file granularity.

**Dissent 3 — `TraceWriter` LSP contract underspecification is a merge
blocker (minor).**

The compound side-effect (`delivery::record` inside the adapter) MUST appear
in the `TraceWriter` trait's doc-comment as a contract clause, not only in
`outcome.md`. A test double that passes `TraceWriter` acceptance tests without
implementing the delivery side is an unfaithful double per §6 of the project's
double-faithfulness rules. This is a one-line doc addition, but it must happen
in step 5's PR.

**Unnamed violation 1 — `setup_brief` is an SRP violation the RFC does not
address.**

`daemon.rs:1907` `setup_brief` has two responsibilities:
1. Topology fetch and profile resolution (domain orchestration concern).
2. Team validation via `team_validator::validate` + trace-event emission on
   failure (`daemon.rs:1926-1950`).

The trace-event emission inside `setup_brief` (`redis_io::append_trace` at
`daemon.rs:1943`) is a direct infra call in a function that is supposed to be
setup-only. Post-RFC this call is not behind `TraceWriter` because step 5
only routes the 10 named callers. `daemon.rs:1943` is not in the RFC's
10-caller list. After step 5 lands, `setup_brief` will be the only remaining
direct `redis_io::append_trace` caller in `daemon.rs`, invisible to the
`brief_state_stream.md ## TraceWriter` fence. The cfdb rule
`arch-ban-connectionmanager-in-ports` does not catch this because `setup_brief`
is not in a `_ports.rs` file.

**Prescription:** step 5's 10-caller list must be extended to 11, including
`daemon.rs:1943`. Otherwise `setup_brief` becomes a spec-fence bypass the day
step 5 merges.

**Unnamed violation 2 — `on_all_children_resolved` OCP violation (hardcoded
topology string).**

`daemon.rs:2601` declares `const DOL_VERIFIER_TOPOLOGY: &str = "agentry-verify-v0"`.
This constant is consumed by `on_all_children_resolved` at `daemon.rs:2714`.
When this code moves to `dispatch_on_landing.rs` via step 7, the constant
moves with it — but it remains hardcoded. Extension to a new verifier topology
requires modifying `dispatch_on_landing.rs`. No port or config injection point
is proposed. This is a named OCP violation.

---

## Citations

Files opened:
- `/var/mnt/workspaces/agentry/docs/rfc/RFC-orchestrator-runtime-cleavage.md`
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/daemon.rs` (lines 121-260, 489-824, 988-1030, 1848-1962, 1976-2160, 2433-2445, 2580-2850)
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/spawner.rs` (lines 1-30, 380-570)
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/lifecycle_ports.rs` (full)
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/executor.rs` (full)
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/lib.rs` (full)
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/src/reaper_ports.rs` (lines 100-200)
- `/var/mnt/workspaces/agentry/crates/orchestrator-runtime/Cargo.toml`
- `/var/mnt/workspaces/agentry/crates/orchestrator-infra/Cargo.toml`

Key line citations:
- `daemon.rs:128,154,161,196-199,234` — adapter construction in `boot`
- `daemon.rs:643` — `run` function start
- `daemon.rs:661-673` — XREAD + cursor persistence
- `daemon.rs:701-784` — anchor-validation inline block
- `daemon.rs:796-813` — permit acquire + tokio::spawn
- `daemon.rs:992-1008` — `messages_by_role_from_trace` raw xrange_count
- `daemon.rs:1907` — `setup_brief` start
- `daemon.rs:1943` — `redis_io::append_trace` inside `setup_brief` (UNNAMED VIOLATION)
- `daemon.rs:1976` — `handle_brief` start
- `daemon.rs:2089` — `messages_by_role_from_trace` call in DAG loop
- `daemon.rs:2601` — `DOL_VERIFIER_TOPOLOGY` const (OCP violation)
- `daemon.rs:2607` — `dol_on_brief_terminal` start
- `daemon.rs:2766` — `compose_meta_verdict` start
- `spawner.rs:386,521,522,543,544,699,759` — `append_trace` + `delivery::record` sites
- `lifecycle_ports.rs:67,80` — `EventSource`, `StateProjector` trait definitions
- `lib.rs:47-48` — `pub use orchestrator_infra` re-exports
