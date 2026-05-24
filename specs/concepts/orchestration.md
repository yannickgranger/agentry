# Orchestration

The bounded context that owns *brief sequencing across the running
fleet*. Where `brief_lifecycle` specifies the pure per-brief FSM and
`brief_state_stream` specifies the durable substrate behind one brief's
state, `orchestration` specifies what happens **between** briefs: how
the daemon reads `agentry:briefs` via `XREAD`, runs the intake gate
chain, acquires per-project permits, dispatches via `tokio::spawn`,
and composes meta-verdicts on terminal landing.

The daemon is the single ingress: it owns the read cursor on
`agentry:briefs`, the intake validation chain, the project-permit
allocator, the spawn loop, and the dispatch-on-landing reducer. Every
other component (the captain CLI, the dashboard, the dreaming
listener) consumes the daemon's effects through Redis streams; none of
them mints a brief or runs the intake chain.

`bin/captain.rs::main` is **NOT** a `BriefSequencer`; it is a CLI
sub-command sequencer pending its own spec (issue #1033). The captain
CLI's `main` reads sub-commands from argv (`dispatch`, `ground`,
`freshness`, `new-brief`, etc.) and routes each to its handler. That
loop has the same shape (read input, route, observe), but the inputs,
the routing semantics, and the failure modes are CLI-command-specific
and do not belong in this bounded context.

The H2 concepts that back `orchestration` — `BriefSequencer`,
`BriefExecutionDriver`, `DispatchOnLanding`, `IntakeValidation` —
land WITH their backing code in RFC v4 steps 5-8, not in this
scaffold. The H1 prose declares the bounded context boundary; the H2s
land in the same PR as the pub items they describe so graph-specs
equivalence is satisfied at every merge.

## DaemonAdapters

The bundle of pre-constructed infra adapters that the composition root
(`bin/orchestratord.rs`) hands to `daemon::run` and `daemon::boot`.
Carries the signing and verifying keys, the `Executor` adapter (today
`LocalPodmanExecutor`), and the reaper inventory + sink adapters.

The bundle is the structural enforcement of one half of the cleavage:
the daemon library never constructs concrete infra adapters and never
loads keys from the filesystem; both are responsibilities of the
composition root. `daemon::run` and `daemon::boot` consume this bundle
once at boot and destructure it; the bundle has no lifetime past boot.

Field shapes (RFC v4 step 3 trait-generification):

- `executor: Arc<dyn Executor + Send + Sync + 'static>` — `Arc`
  because the executor fans out per-brief (each `DispatchContext`
  holds an `Arc::clone()`).
- `reaper_inventory: Box<dyn BriefInventory + Send + Sync + 'static>` —
  `Box<dyn>` because moved exactly once into the
  `tokio::spawn(reaper_ports::run)` closure at boot.
- `reaper_sink: Box<dyn ReaperSink + Send + Sync + 'static>` — same
  pattern as reaper_inventory.
- `signing_key`, `verifying_key`: `Arc` — fan out to per-brief
  permits and the executor.

Trait-objects (not concrete types) is the load-bearing shape: it lets
`tests/daemon_test.rs` (and future doubles) substitute fake impls
without touching the production wiring. The lib never names a
concrete adapter type; the binary instantiates and boxes/arcs them
into the bundle. The forwarding `impl BriefInventory for Box<dyn
BriefInventory + Send + Sync>` (and same for `ReaperSink`) in
`reaper_ports.rs` is the glue that lets `Box<dyn>` satisfy
`reaper_ports::run`'s `I: BriefInventory + 'static` bound.

## BriefSequencer

The daemon's brief-intake loop. Owns the read-cursor on
`agentry:briefs` (`STREAM_INTAKE_CURSOR_KEY`-backed), runs the
intake-validation gate chain
(`intake_validation::validate_intake_full`), acquires the per-project
semaphore permit, and dispatches via `tokio::spawn` into the
per-brief `BriefExecutionDriver` task.

The sequencer is the **single ingress** for new briefs. The captain
CLI, the dashboard, and the dreaming listener all consume the
sequencer's effects through Redis streams; none of them runs the
intake chain or mints a brief id of their own. This is the
structural enforcement of the "one composition root for brief
intake" invariant.

`bin/captain.rs::main` is **NOT** a `BriefSequencer` — it is the
CLI's sub-command sequencer (`dispatch`, `ground`, `freshness`,
`new-brief`, etc.). The captain CLI publishes a brief to
`agentry:briefs` and exits; the `BriefSequencer` in the daemon picks
it up. Two distinct loops with two distinct ingresses, intentionally
separated.

The pub marker type `crate::daemon::BriefSequencer` anchors this
H2 against the codebase for graph-specs equivalence. The actual loop
body lives in `crate::daemon::run` (a `pub async fn`); a future PR
may refactor `run`'s body into an `impl BriefSequencer` block.

## BriefExecutionDriver

The per-brief team-orchestration loop. Spawned once per Accepted
brief by the `BriefSequencer`. Walks the team's role graph from
entry node to terminal verdict by: spawning each role's container via
the executor, routing outbox messages between roles per the
topology's `message_graph`, observing per-role verdicts, applying the
rework loop on `ReworkNeeded` outcomes, and composing the team's
final verdict from the per-role verdicts on terminal disposition.

The driver does NOT compose meta-verdicts (that is the
dispatch-on-landing sub-concept's responsibility) and does NOT manage
the intake gate chain (that is
`intake_validation::validate_intake_full`'s responsibility). It owns
the team-internal walk only.

The pub marker type `crate::daemon::BriefExecutionDriver` anchors
this H2 against the codebase for graph-specs equivalence. The actual
loop body lives in `crate::daemon::handle_brief` (a `pub async fn`);
a future PR may refactor it into an `impl BriefExecutionDriver`
block.

**Dispatch-on-landing (sub-concept).** The reducer the daemon invokes
once per brief at the moment that brief reaches a terminal verdict.
Wires the brief into its meta-brief's lifecycle when applicable: a
brief whose payload carries `verifies_brief_id` is recorded as the
verifier verdict for that meta; a brief whose `parent_brief` is set
is recorded as a child verdict and triggers the meta-compose path
when the last sibling resolves. Distinct from the per-brief FSM
(`brief_lifecycle.md` owns single-brief state transitions) and from
the brief sequencer (reserved as a future H2 in this spec). The
dispatch-on-landing sub-concept owns ONLY the meta-brief-aware
terminal hook. Implemented in
`crates/orchestrator-runtime/src/dispatch_on_landing.rs` (RFC v4
step 7 extracted it from `daemon.rs`). The pub surface is described
by the H2s below — `DolEmitPort`, `DolRecordPort`, `EmitGuardOutcome`.

## DolEmitPort

Port for the emit-side of `DispatchOnLanding`: owns the meta verdict's
atomic claim + XADD + the cleanup of helper keys. Per ISP this is
split from `DolRecordPort` (the record-side); a single production
adapter satisfies both, but future test doubles can target only the
interface they need.

Method `try_claim_emit` returns the typed `EmitGuardOutcome` (NOT a
`bool`); the discriminant `FirstClaim` / `AlreadyClaimed` carries the
ubiquitous-language meaning operators rely on when debugging
double-emit incidents.

## DolRecordPort

Port for the record-side of `DispatchOnLanding`: owns the writes into
the meta-brief's accumulated state (children_verdicts list,
verifier_verdict key, children_pending set, verifier_pending key).
Method `record_child_verdict` returns the post-SREM `pending` count so
the caller can decide whether to advance to `on_all_children_resolved`.

## EmitGuardOutcome

The return type of `DolEmitPort::try_claim_emit`. A closed
discriminated union with two variants:

- `FirstClaim` — this caller atomically won the SETNX-style claim and
  is the authoritative emitter of the meta verdict for this `meta_id`.
- `AlreadyClaimed` — a sibling caller already won the claim; the meta
  verdict has been (or is being) emitted by another path. The caller
  MUST skip the XADD.

Replaces the pre-RFC-v4 inline `bool` return at the SETNX site in
`compose_meta_verdict`. The bool form lost the "which arm did what"
distinction; the typed enum preserves it. **Inherited bug
(acknowledged, not fixed here):** there remains a SETNX-then-XADD race
window where a daemon crash between the two operations can leave the
guard marker set without the verdict emitted. The enum does not paper
over this; closing it is out of scope per RFC v4 §Inherited bugs.

## RedisDolAdapter

Production adapter that satisfies both `DolEmitPort` and
`DolRecordPort` over a single Redis `ConnectionManager`. Lives in
`crates/orchestrator-runtime/src/lifecycle_redis.rs`. RFC v4 step 7 —
both DOL surfaces back onto the same Redis instance, so one adapter
type implementing both traits avoids two connections / two clones for
a pair that always runs together. `#[derive(Clone)]` mirrors
`RedisTraceWriter` so per-brief callers can hold a cheap refcount-
bump clone.

The adapter's method bodies replicate the inline SETNX + XADD + helper-
key cleanup that today's `dispatch_on_landing::compose_meta_verdict`
performs directly. Production wiring through the trait surface
(replacing the direct calls in `dispatch_on_landing.rs`) is a
follow-up; today the adapter provides the test-double substitution
point that the RFC v4 step 7 council called out.
