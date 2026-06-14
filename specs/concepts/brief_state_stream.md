# Brief state stream

> Status: **ratified**. Code landing PR: L.2 (EPIC #246). The port
> traits and Redis adapters live in
> `crates/orchestrator-runtime/src/lifecycle_redis.rs`. Daemon wiring
> lands in L.3a (#300).

The bounded context that owns *the durable storage substrate behind the
brief lifecycle FSM*. The lifecycle concept (`brief_lifecycle.md`)
specifies the pure transition table; this concept specifies the two
ports the daemon calls between events (an `EventSource` for inputs, a
`StateProjector` for outputs) and the Redis layout the production
adapters write to.

Three Redis-side surfaces back one brief:

* `agentry:brief:{id}:state_log` — append-only stream of every FSM
  transition, one entry per `handle` call. Granular history.
* `agentry:brief:{id}:state` — single key holding the latest
  `BriefStateRecord`. Fast current-state read for dashboards.
* `agentry:brief:{id}:state_projector_cursor` — a synthetic `step-N`
  counter incremented once per committed FSM transition, NOT a
  trace-stream entry ID. It records how many transitions the projector
  has committed, but is not a redis stream id and so cannot be fed to
  `XREAD` to resume the loop (`brief_lifecycle.md` documents the same
  truth for the reattach path).

All three are written atomically via a single Lua script (the
`LUA_PROJECTOR_WRITE` constant). Redis Lua aborts cleanly on OOM, so
the only failure mode is "this transition is not committed and will be
re-attempted on the next event" — never a partial write that leaves
the three keys inconsistent.

The trace stream (`agentry:brief:{id}:trace`) is the **authoritative**
event log; the state stream is a derived projection that can be
rebuilt from `(trace + cursor)` on projector restart. The trace
stream's authority is what makes the state stream cheap to evict on
brief retention boundaries: re-running the FSM from `0-0` produces the
same record sequence.

**Brief-key accessors — the namespace's single resolver.** The
`agentry:brief:{id}:*` namespace has exactly one resolver: accessor
methods on `BriefId` (`orchestrator-types`), one per suffix, plus the
existing `STREAM_BRIEFS` constant (`orchestrator-infra`) for the
`agentry:briefs` submit stream. Hand-built `format!("agentry:brief:…")`
literals outside the accessors' defining module are forbidden in `src/`
— scattered construction is how a key rename becomes a multi-crate
shotgun edit, and a reader's key that drifts from its writer's is a
split-brain. The accessor set covers the suffixes this concept documents
(`state`, `state_log`, `state_projector_cursor`, `trace`,
`verdict_emitted`) and the suffixes owned by sibling contexts sharing
the namespace — `body` (`brief_lifecycle.md`), `children_pending` /
`children_verdicts` / `verifier_pending` / `verifier_verdict`
(`orchestration.md`), `audit` (the per-brief permit-violation audit
stream the spawner writes on a refused tool call; distinct from
`agentry:watchdog:audit`, which `monitoring.md` owns) — plus the
namespace's scan patterns: `agentry:brief:*:state` (the daemon resume
path and the dashboard reattach), `agentry:brief:*:body` (the reaper's
orphan-body sweep), and the per-brief `agentry:brief:{id}:*` sibling
pattern (the terminal-TTL retention sweep — #### Retention bounds). Sibling contexts keep OWNING their suffixes'
semantics; this concept owns the namespace's **shape** and its single
resolver — the same split as the keys themselves. The accessors are
pure string formatters (zero I/O); they live on `BriefId` because every
key in the namespace embeds one — the same single-location-of-the-
literal rationale as the canonical `auto/<brief_id>` branch constructor
that already lives beside `BriefId`. Enforcement is structural: the
`arch-ban-brief-key-literal` cfdb fence lands with the final migration
slice (one rule per PR, zero violations at landing).

## EventSource

Port that yields `BriefEvent`s for a single brief. The daemon's
per-brief lifecycle loop pulls one event at a time and feeds it to
`handle()`. Implementations are responsible for blocking the caller
until an event arrives — production blocks on `XREAD`, tests pop a
fixture queue. Returning `None` signals "no further events will
arrive" (the test adapter's empty queue, or a production adapter
hitting a non-blocking timeout when the brief is terminal).

The contract is a single async method, requiring `Send + Sync` so the
daemon can drive it across its async loop:

- **`next`** — pulls the next `BriefEvent` for the brief, blocking the
  caller until one arrives. Returns the next event when one is
  available, `None` when no further events will ever arrive (terminal),
  or an `EventSourceError` on a backend or parse failure.

## EventSourceError

Error surface returned by `EventSource::next`. Two variants today:
`Backend` for connection or read failures bubbled up from the
underlying `redis` client, and `Parse` for trace-stream entries
whose shape does not deserialise into the canonical `Event` form
(missing `agent` or `event` field, malformed JSON). The daemon caller
treats `Parse` errors as poison-pill events and is expected to log +
advance past them rather than abort the brief.

## ShipperMsg

Translator memo for the last `shipper-agentry` `Message` payload seen
on a single brief's trace stream. The shipper emits
`{ pr_number, pr_url, head_sha }` to the ci-watcher just before its own
`Done`; the translator stashes the PR identifiers here (`pr_number`,
`head_sha`) so the subsequent shipper `RoleDone` can carry
`RunData::PrTracking` and the ci-watcher `CiResult` can carry the real
`head_sha` rather than an empty string. Exactly one shipper run per
brief — on a rework cycle the latest `Message` overwrites the memo,
which is the correct last-writer-wins semantics. `Message` events
themselves never surface to the FSM; the memo is the only side effect.

## StateProjector

Port that writes one `BriefStateRecord` plus the cursor that produced
it, in a single atomic step. Production runs the embedded Lua script
via `EVALSHA` and gets all-three-keys-or-none atomicity from Redis.
The trait does not describe error-recovery policy: callers re-attempt
the same write on the next event when the previous one failed, since
the trace stream is authoritative and the FSM is deterministic.

#### Operational invariants

These are prose-only contracts the production adapters and their
daemon callers must uphold. They are not validated by graph-specs
(which only checks heading-to-pub-type equivalence) and so live under
a non-concept heading.

* INV-brief_state_stream-xread-from-zero: `RedisEventSource` MUST start `XREAD` from `"0-0"`, never from
  `"$"`. Starting at `"$"` would miss events emitted between the
  brief's dispatch and the daemon's first `XREAD` call — the trace
  stream is empty at dispatch and every entry arrives after, so the
  `"0-0"` start is race-free by construction.
  [enforced-by: .cfdb/queries/arch-ban-dollar-literal-in-lifecycle-redis.cypher; retire-when: graph-specs-verb-anchoring-lands (B2 #1145) — when graph-specs can fence literal-arg equivalence on XREAD call sites, this cypher converts/retires]
* INV-brief_state_stream-atomic-cursor-persist: The cursor MUST be persisted by the projector on every successful
  write, in the same Lua script as the state-log XADD and state SET.
  Persisting the cursor in a separate round-trip would re-introduce
  the partial-write hole that the Lua atomic guard exists to close.
  [prose-only: Lua-script atomicity — the projector's cursor SET, state-log XADD, and state-key SET all live inside one Lua atomic script (see lifecycle_driver::projector_task); behavioural coverage in `crates/orchestrator-runtime/tests/groups/lifecycle_fsm/lifecycle_observability.rs`; retire-when: cfdb-lua-boundary-tracking — when cfdb can express "this redis call belongs to a Lua script atomic boundary", promote to a cypher rule banning state-key SET outside Lua]
* INV-brief_state_stream-derived-projection: The state-stream is a **derived** projection — `(trace stream +
  cursor)` is sufficient to rebuild it. The trace stream is the
  authoritative event log; the state stream may be evicted at
  retention boundaries without losing brief history.
  [prose-only: permanent — design property of the projector (no machine fence applicable; the spec prose IS the contract — readers verify by inspection that no consumer relies on the state-stream as authoritative)]
* INV-brief_state_stream-crash-recovery-from-cursor: Crash recovery rebuilds adapter state from the cursor key:
  `RedisEventSource::resume_from` seeds the `XREAD` cursor; the
  projector replays from there to overwrite the state key with the
  current record before yielding control to the next event.
  [prose-only: behaviour on `RedisEventSource::resume_from` — seeds the XREAD cursor from the persisted state-key cursor on adapter construction; behavioural coverage in `crates/orchestrator-runtime/tests/groups/misc_domain/lifecycle.rs`; retire-when: B2-verb-anchoring (#1145) — when graph-specs can anchor `## RedisEventSource` (already an H2) to its `resume_from` verb with the spec's behavioural contract, the L2-verb equivalence becomes the permanent fence]
* INV-brief_state_stream-stream-not-callback: `EventSource::next` is a stream, not a callback — backpressure flows
  naturally from the daemon's loop pacing. No batching, no internal
  queue, no fan-out: one call returns one event (or `None` when
  terminal).
  [enforced-by: graph-specs L1 (## EventSource ↔ pub trait EventSource in crates/orchestrator-runtime/src/lifecycle_ports.rs:67); retire-when: never — the EventSource concept ⟷ `pub trait` equivalence is the permanent fence]
* INV-brief_state_stream-active-briefs-deprecated: The legacy `agentry:active_briefs` set is **deprecated** by the
  FSM: consumers that previously polled it for "is this brief still
  running?" must instead read the state key and inspect the
  `BriefState` discriminator (`Shipped` and `Failed` are the only
  terminals).
  [enforced-by: .cfdb/queries/arch-ban-active-briefs-legacy.cypher; retire-when: deprecation-permanent — the legacy key is gone forever; no future state where this rule should retire]
* INV-brief_state_stream-projector-streams-set-bounded: The projector stream-discovery set
  `agentry:projector:streams` (distinct from the deprecated `active_briefs`)
  MUST stay bounded by ACTIVE briefs — it MUST NOT grow to
  O(all-briefs-ever). The spawner `sadd`s a brief on first spawn-event
  (`spawner::announce_spawn`); the FSM `srem`s it on the brief's terminal
  `:state` write (`RedisStateProjector::write`, symmetric to the spawn
  `sadd`); and `projector::prune_terminal_streams` runs ONCE at projector
  startup to shed any pre-fix terminal backlog. The per-tick
  `projector::tick` reads the set via `smembers` + a single-field cursor
  `hget`; that hot path MUST NOT scan all `:state` keys (the #1340
  regression that made the tick O(all-briefs-ever) and stalled dispatch at
  SCARD 1215). A brief absent from `:state` (just-spawned, before its first
  state write) is KEPT, never evicted.
  [prose-only: control-flow + redis SET membership; the sadd/srem symmetry plus the one-time startup prune keep the set bounded; behavioural coverage in `crates/orchestrator-runtime/tests/groups/projector_watchdog/projector_streams_prune.rs`; retire-when: cfdb-set-lifecycle-tracking — when cfdb can assert "every sadd to a redis key has a paired srem on the terminal path", promote to a cypher rule; #1393]
* INV-brief_state_stream-repo-inflight-index: The per-repo in-flight index set
  `agentry:repo:{slug}:inflight` (keyed by `TargetRepo::slug()`, e.g.
  `yg/agentry` → `agentry:repo:yg_agentry:inflight`) mirrors the
  `projector:streams` sadd/srem discipline: `announce_spawn` sadds the
  brief id when the brief carries a `target_repo`, and
  `RedisStateProjector::write` srems it on the terminal `:state` write
  (body re-read via `agentry:brief:{id}:body` GET to recover the slug).
  Both sides are **best-effort** (a srem miss — including a GET/parse miss
  at the body key — leaves a stale entry; the S2b `MissionState.in_flight`
  reader tolerates slightly-stale membership). Carries **NO schema change**
  to `BriefStateRecord`; startup prune of stale entries is out of scope for
  S2a. The key-derivation function (`projector::repo_inflight_key`) is the
  single resolver for the key string (`RFC-captain-mission-and-valuation-seam` §4).
  [prose-only: control-flow + redis SET membership; sadd-on-spawn in `spawner::announce_spawn`, srem-on-terminal in `RedisStateProjector::srem_repo_inflight` (body re-read design per RFC §4 — slug NOT threaded through RedisStateProjector's 6 construction sites); behavioural coverage in `crates/orchestrator-runtime/tests/groups/projector_watchdog/repo_inflight_index.rs`; retire-when: S2b MissionState fold lands and the reader is wired]
* INV-brief_state_stream-terminal-only-verdict-emit: Verdict-stream emission lands ONLY on a transition into a terminal
  state (`Shipped` or `Failed`), gated on the FSM result rather than
  on the agent's `Done` verdict alone. This subsumes the
  premature-shipped bug class where a coder's `Done(Shipped)` raced
  the reviewer's verdict.

  Emission is invoked from two sites: `projector_task` on
  FSM-observed terminal transitions, and `daemon::handle_brief` on
  team-orchestration terminal disposition that bypasses the FSM. Both
  share the `emit_terminal_verdict` helper. The helper SETNX-gates
  emission via `agentry:brief:{id}:verdict_emitted` (24 h TTL) so the
  two writers cannot double-emit. Both writers exist because the
  team-aggregate failure decision is owned by `daemon.rs` (not by the
  pure FSM), so a team-orchestration Failed disposition must emit
  directly rather than wait for a per-role `RoleDone` trace event
  that may never come.
  [prose-only: control-flow + SETNX-gating via `agentry:brief:{id}:verdict_emitted` 24h TTL key; the two-writer design (`projector_task` + `daemon::handle_brief` both via `emit_terminal_verdict`) is fenced at runtime by the SETNX semantics; behavioural coverage in lifecycle terminal-verdict integration tests; retire-when: cfdb-literal-method-copresence — when cfdb can assert "this fn call site invokes SETNX with this literal key prefix", promote to a cypher rule asserting the SETNX presence at both emit sites]
* INV-brief_state_stream-hard-cutover-deploy: Hard cutover at deploy time: drain the previous daemon, deploy the
  L.3a-wired daemon, restart cold. There is no rolling upgrade —
  in-flight briefs are re-projected from their trace streams on the
  fresh daemon's first read.
  [prose-only: permanent — operational deployment invariant (no machine fence possible; enforced by the deploy script `just redeploy` per CLAUDE.md project rules ## Redeploy after merge and `docs/captain-doctrine.md`)]
* INV-brief_state_stream-reaper-direct-terminal-write: The wall-clock reaper's orphan-detection path writes the terminal
  `Failed { BudgetExhausted }` record directly through the `StateProjector`
  port, independent of `projector_task` liveness. The trace-stream XADD
  (`agent="wall-clock-reaper"`, `event=BudgetExhausted`) is retained for
  audit and for the live projector path's idempotent re-derivation, but
  the `:state` becoming terminal does NOT depend on a running
  `projector_task` consuming that trace event. The two writers
  (reaper + projector) are reconciled by the Lua `TERMINAL_GUARD` —
  whichever lands first wins; the second is rejected with
  `TerminalGuardRejected`. The guard rejects ANY write to an
  already-terminal `:state`, including a write whose incoming record is
  itself terminal (e.g. `AcceptanceFailed` arriving after `AbortRequested`
  or `BudgetExhausted`) — first-terminal-wins is absolute, not limited to
  terminal→non-terminal. Neither writer can overwrite a terminal record
  set by the other, regardless of whether the incoming record is itself
  terminal. The `BriefExecutionDriver::write_team_terminal_state` team-
  orchestration writer checks `:state` before writing and skips the
  `AcceptanceFailed` write when `:state` is already terminal `Failed`,
  preserving the prior reason (operator `AbortRequested` or reaper
  `BudgetExhausted`). Same `SETNX` idempotency gate as the
  team-orchestration direct-write site
  (`brief_execution_driver::write_team_terminal_state` +
  `emit_terminal_verdict`) so the wall-clock-orphan path cannot
  double-emit `agentry:verdicts`. Closes #1261 (root cause:
  `projector_task` death silently stalls FSM advancement on every
  trace-stream-only signaling path) and the #1313 live repro
  (orphan brief stuck `Walking` past wall-clock budget, holding a
  project semaphore permit and cascading to intake stall #1298).
  Fixes #1587 (root cause: `BriefExecutionDriver::finalize` wrote
  `AcceptanceFailed` 180ms after the FSM already projected `AbortRequested`,
  clobbering the abort reason — the Lua guard now rejects any
  terminal→terminal write, not only terminal→non-terminal).
  [prose-only: control-flow + Lua TERMINAL_GUARD enforces absolute first-terminal-wins — rejects any write (including terminal→terminal) to an already-terminal :state; neither writer can overwrite a terminal record set by the other whether or not the incoming record is itself terminal; behavioural coverage in `crates/orchestrator-runtime/tests/groups/reaper/reaper_writes_terminal_state_real_redis.rs`; retire-when: never — the direct-write path is the permanent decoupling between reaper and projector_task]

#### Retention bounds

Submit-time MAXLEN: `agentry:briefs` is trimmed to ~10000 entries via
`XADD MAXLEN ~ N` at submit time. Approximate trim is ~5x cheaper than
exact, and the consumer-side projector doesn't need historical entries
— the trace stream and the per-brief state key are the authoritative
substrate for any post-hoc reconstruction.

Terminal TTL: when `cleanup_failed_brief` or
`cleanup_shipped_no_op_brief` runs, every `agentry:brief:{id}:*`
sibling key gets a 30-day TTL. Operator forensics window preserved;
long-tail leak prevented. Tunable via constant in
`lifecycle_driver.rs` (no env var, no allowlist — single source of
truth per `CLAUDE.md`'s "no metric ratchets" rule generalised to
retention).

**Failure-motive durability (#1970).** A terminal-failed brief's deep
motive — the reviewer findings, blocker payload, or failure cause
chain explaining WHY it failed — historically lived only on volatile
surfaces (the trace stream, deleted by terminal cleanup; the daemon
log, which rotates), so every post-hoc harvest was a race against
deletion (43% of ledger failures unattributable, 2026-06-12, the
dominant failure class). The contract is an **outcome invariant with
write-at-data-availability** — NOT a write-at-verdict: none of the
terminal-Failed writers (the FSM projector, the reaper's direct
write, the execution driver's finalize) holds the deep blocker in
hand at verdict time, and the reaper path never runs the cleanup
step at all, so a verdict-time write has nothing to persist. Instead,
whenever the daemon PROCESSES a failure-bearing payload — a rework
round's blocker findings, an acceptance failure's diagnostics, an
abort or infra cause — it upserts the deep motive to the durable
sibling key `agentry:brief:{id}:motive` (latest round wins; the
record is the round's `review.md ## ReviewFinding` Blockers plus the
cause classification and the verdict timestamp, serialized behind a
private wire payload — no dedicated `pub` type, the lightest shape
that carries the deepest blocker). Terminal writers append only their shallow reason
as the closing entry, best-effort. The outcome invariant: **after a
daemon-verdicted terminal Failed, whichever writer won the
first-terminal-wins race and whether or not cleanup ran, the motive
key is present and carries the deepest blocker data the daemon ever
processed for that brief, and it outlives the trace.** A brief killed
before any failure payload existed (e.g. a reaper budget kill mid
first coder leg) legitimately carries only the shallow reason — that
class is attributable by its reason alone and is not the `unknown`
defect. The key carries the same 30-day TTL as its terminal siblings,
stamped at write time so reaper-verdicted briefs (which skip the
cleanup TTL pass) are still bounded. Writes are best-effort (a failed
write logs and never blocks any step), but a motive-less
daemon-verdicted failure that HAD processed failure payloads is a
defect — the regression fence drives a brief through a failing review
round to terminal Failed, observes the trace gone, and asserts the
motive key is present and carries that round's blocker. The failure
ledger harvests from this durable surface; `class=unknown` becomes
structurally impossible for daemon-verdicted failures.

The contract is a single async method, requiring `Send + Sync` so the
daemon can drive it across its async loop:

- **`write`** — commits one `BriefStateRecord` together with the trace
  id that produced it, in a single atomic step (all three Redis keys or
  none). Returns success once the write commits, or a
  `StateProjectorError` distinguishing transient backend failures, Lua
  engine failures (e.g. OOM abort, where the keys are guaranteed
  unchanged), and the benign terminal-guard rejection.

## StateProjectorError

Error surface returned by `StateProjector::write`. `Backend` covers
transport-level failures (connection drop, server unreachable);
`LuaFailed` covers the Lua engine's own error replies — most commonly
an OOM abort, where Redis refuses the script outright and the three
keys are guaranteed unchanged. `TerminalGuardRejected` covers the
`TERMINAL_GUARD` branch of `LUA_PROJECTOR_WRITE` refusing a
non-terminal write over an already-terminal record (the single-writer
terminal reconciliation of `INV-brief_state_stream-reaper-direct-terminal-write`):
it is NOT a failure but an expected idempotent no-op — the existing
terminal record stands and the caller does not retry. The discriminator
is structural so the daemon can treat OOM-aborts as transient ("retry
on next event"), `TerminalGuardRejected` as a benign already-settled
signal, and transport-level failures as session-fatal ("reconnect,
re-load script, re-attempt") without parsing the embedded message.

## RedisEventSource

Production `EventSource` adapter. Subscribes to
`agentry:brief:{id}:trace` via blocking `XREAD` and translates each
`EventKind`+role-name pair into the matching `BriefEvent`. Holds an
internal `agent_id → role_name` map populated from `spawned`
agent-events so that subsequent `Done` events can route to the
correct `BriefEvent` variant — the generic `RoleDone` for most roles,
plus `CoderDisagreed`, `CoderDoneNoOp`, and `CiResult` for the
special-cased coder and ci-watcher causes — without a second Redis
lookup.

The cursor begins at `"0-0"` rather than the customary `"$"` — at
brief dispatch the trace stream is empty and every event arrives
strictly after the `XREAD` is issued, so starting from the beginning
of the stream is race-free. Crash recovery is supported via the
`resume_from` constructor, which seeds the cursor from the persisted
projector cursor key.

## RedisStateProjector

Production `StateProjector` adapter. Lazy-loads `LUA_PROJECTOR_WRITE`
into Redis on the first `write` call (one `SCRIPT LOAD` round-trip
per projector instance), caches the returned SHA, and dispatches every
subsequent write via `EVALSHA`. The atomic three-key write order is:
state-log XADD, state-key SET, cursor-key SET — invariant order so
operators reading the script body can reason about partial-execution
states even though Redis Lua never produces them.

## TraceWriter

The write-side port for the brief's trace stream
(`agentry:brief:{id}:trace`). Every event the daemon, the spawner, and
the lifecycle driver write to a brief's trace flows through this port —
no caller invokes `orchestrator_infra::redis_io::append_trace` directly.

**Compound side-effect (load-bearing).** A call to `append` fires TWO
writes together: (1) the trace-stream XADD via `append_trace`, and
(2) the delivery-projection write via `delivery::record`
(`agentry:delivery:{id}` hash + `agentry:delivery:{id}:attempts` list).
The trace write is the **authoritative** event log and is load-bearing
for the FSM — its failure short-circuits via `?`. The delivery write
is a **projection** (it only mutates state for a handful of payload
shapes like `"merged"` / `"PR opened"` / `"polling CI"`; every other
event is a no-op) and is **best-effort**: its error is logged and
swallowed so a transient projection failure can never crash a brief in
flight.

The two writes are intentionally fused at this port so callers cannot
drift to writing the trace without the delivery projection — the
invariant moves from prose to a structural single-call boundary.

The contract is a single async method, requiring `Send + Sync` so the
daemon can drive it across its async loop:

- **`append`** — writes one event (identified by its emitting agent) to
  the given brief's trace stream, firing the compound trace + delivery
  write described above. Returns success once the authoritative trace
  write commits (the best-effort delivery projection cannot fail the
  call), or an error on a trace-write failure.

## RedisTraceWriter

Production `TraceWriter` adapter. Wraps a Redis `ConnectionManager` and
fires the compound trace + delivery write on every call.

`#[derive(Clone)]` is the load-bearing shape per RFC v4 council CP-8:
`ConnectionManager` is itself `Clone` (its internals are
`Arc`-multiplexed), so a per-call clone is cheap and removes the need
for `Arc<Mutex<TraceWriter>>` anywhere in the codebase. The
`Arc<Mutex<>>` shape is explicitly forbidden — brief acceptance
verifies zero such usage workspace-wide.

## TraceReader

The read-side port for a brief's trace stream
(`agentry:brief:{id}:trace`). Symmetric to `TraceWriter` — downstream
consumers that reconstruct per-brief inboxes from the authoritative
trace stream (e.g. `lifecycle_driver::messages_by_role_from_trace`) go
through this port instead of calling
`orchestrator_infra::redis_io::read_trace_range` directly.

Returns already-decoded `(agent_id, Event)` pairs so the
`redis::streams::StreamRangeReply` shape never crosses the port
boundary — same discipline as `read_trace_range` itself. Malformed
entries are silently skipped (poison-pill discipline — a malformed
trace entry is non-fatal to a brief in flight).

The contract is a single async method, requiring `Send + Sync` so the
daemon can drive it across its async loop:

- **`read_range`** — reads up to `count` entries from the given brief's
  trace stream, returning them as already-decoded `(agent_id, event)`
  pairs so the raw Redis stream-reply shape never crosses the port
  boundary. Malformed entries are silently skipped (poison-pill
  discipline); a backend failure surfaces as an error.

## RedisTraceReader

Production `TraceReader` adapter. Wraps a Redis `ConnectionManager` and
delegates each `read_range` call to
`orchestrator_infra::redis_io::read_trace_range`.

`#[derive(Clone)]` mirrors `RedisTraceWriter`: per-call clone of the
Arc-multiplexed `ConnectionManager` is cheap and removes any need for
`Arc<Mutex<TraceReader>>` workspace-wide.

## StreamEntry

Domain-shaped wrapper for one Redis stream entry. Carries the entry
id (`<ms>-<seq>`) and the field map. Lives in
`orchestrator_infra::redis_io` as the single anti-corruption shape
that lets application-layer modules consume XRANGE / XREVRANGE /
XREAD results without importing `redis::streams::*` types directly.
Per the `arch-ban-redis-streams-in-application` cfdb fence (#1036),
only adapter files (`*_redis.rs`, `redis_io.rs`) may touch the raw
redis stream-reply types — every other call site receives
`StreamEntry` rows from one of the `xrange` / `xrange_count` /
`xrevrange_count` / `xread_block` helpers.

The `fields` map preserves `redis::Value` rather than collapsing to
`String` so callers retain the option to decode binary or
non-string-typed fields. The `redis_value_as_str` helper covers the
common string-typed-field path used by `agent` / `event` / `verdict`
/ `trigger` / `brief` fields throughout the workspace.

## StreamRead

Per-stream group of `StreamEntry` rows returned by
`orchestrator_infra::redis_io::xread_block`. Carries the stream key
the entries came from plus the entries in arrival order. The
multi-stream `XREAD` shape (`STREAMS k1 k2 … cursor1 cursor2 …`)
returns one `StreamRead` per requested stream — callers that issue
single-stream XREADs pop the head; multi-stream callers iterate.
Companion to `## StreamEntry`; same #1036 fence motivation (keep
`redis::streams::*` behind one adapter file).

