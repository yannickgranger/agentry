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
sub-command sequencer owned by `captain_cli.md`. The captain CLI's
`main` reads sub-commands from argv (`dispatch`, `ground`, `freshness`,
`new-brief`, etc.) and routes each to its handler. That loop has the
same shape (read input, route, observe), but the inputs, the routing
semantics, and the failure modes are CLI-command-specific and do not
belong in this bounded context.

The H2 concepts that back `orchestration` — `BriefSequencer`,
`BriefExecutionDriver`, `DispatchOnLanding` — land WITH their
backing code in RFC v4 steps 5-8, not in this scaffold. The H1 prose
declares the bounded context boundary; the H2s land in the same PR as
the pub items they describe so graph-specs equivalence is satisfied at
every merge.

`IntakeValidation` is owned by its own bounded context (see
`intake_validation.md`); per council CP-5 the unified gate entry
point ([`validate_intake_full`](intake_validation.md#validateintakefull))
is BEHAVIOR-anchored prose in that spec, NOT a top-level H2 here.

## InstanceLock

The RAII guard realizing `INV-orchestration-single-daemon-instance`.
Acquiring it takes the daemon's exclusive instance claim; holding it IS the
right to be the engagement's single orchestratord. Release is tied to
process lifetime — the operating system drops the underlying exclusive
claim when the holding process exits, cleanly or not — never to clean
shutdown alone, so a crashed daemon cannot brick the next boot. Acquisition
failure distinguishes "already held" (a live daemon owns the engagement —
the caller aborts startup with a configuration error naming the holder)
from environmental failure (state directory missing or unwritable).
Constructed in the composition root (`bin/orchestratord.rs`) BEFORE the
daemon's first side effect (the Redis connection and the
`build_provenance` marker write — a doomed second daemon must not
overwrite the live daemon's marker); the daemon library never constructs
it (the `DaemonAdapters` cleavage: process- and filesystem-level concerns
belong to the composition root).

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
- `forge_port: Box<dyn ForgePort + Send + Sync + 'static>` — `Box<dyn>`
  because moved exactly once at boot into an `Arc` for per-brief
  cloning (see [`## ForgePort`](#forgeport)).
- `signing_key`, `verifying_key`: `Arc` — fan out to per-brief
  permits and the executor.

Trait-objects (not concrete types) is the load-bearing shape: it lets
`tests/groups/daemon_intake/daemon.rs` (and future doubles) substitute fake impls
without touching the production wiring. The lib never names a
concrete adapter type; the binary instantiates and boxes/arcs them
into the bundle. The forwarding `impl BriefInventory for Box<dyn
BriefInventory + Send + Sync>` (and same for `ReaperSink`) in
`reaper_ports.rs` is the glue that lets `Box<dyn>` satisfy
`reaper_ports::run`'s `I: BriefInventory + 'static` bound.

## ForgePort

The forge read port the brief-execution driver depends on, carried as a
trait-object on the `DaemonAdapters` bundle so the daemon library never names
a concrete HTTP transport. Today its one operation is the brief-profile fetch:
given a brief and the loaded `Config`, resolve the brief's `target_repo` and
fetch that repo's `.agentry/profile.toml`, returning the parsed `Profile` (or
the absence signal when the repo declares none / the target is unresolved) —
the operation `repo_resolution::fetch_brief_profile` performs today directly
against a `reqwest::Client`.

The orphan-sweep open-PR guard
(`brief_workspace.md` INV-brief_workspace-orphan-sweep-open-pr-guard)
adds the port's second read: given a candidate branch, report whether
an open PR heads it — tri-state (open PR / none / UNKNOWN on query
failure), never collapsed to a bool, because the guard's
fail-safe-on-unknown semantics hinge on distinguishing "no PR" from
"could not determine".

`ForgePort` is the missing sibling of the bundle's other injected ports
(`Executor`, `BriefInventory`, `ReaperSink`): each is a trait-object
specifically so the composition root (`bin/orchestratord.rs`) owns adapter
construction and the daemon library stays free of concrete adapter types. The
`forge_client: reqwest::Client` field on `DaemonAdapters` was the one field
that broke that invariant. Lifting the profile-fetch behind `ForgePort` and
injecting `Box<dyn ForgePort + Send + Sync + 'static>` closes it; the field is
moved once at boot and wrapped into an `Arc` for per-brief cloning, mirroring
`executor`.

**Distinct from the concrete transport.** `ForgePort` is the *port* (what the
driver needs); the `reqwest`-backed `ReqwestForgeAdapter` is the *adapter*,
owned by the composition root and boxed into the bundle. Test doubles substitute
a fake `ForgePort` without touching production wiring — the same substitution
property the other trait-object fields already provide
(`tests/groups/daemon_intake/`). The trait abstracts forge *reads* the driver
needs; it is not the shipper's forge *write* surface (PR creation,
push), which lives on its own path and is out of scope here.

**Threading.** `setup_brief` (and its `handle_brief` caller) take the
trait-object reference rather than `&reqwest::Client`, so the concrete
transport type disappears from the driver's signatures as well as from the
bundle. This is the Regime-A port-extraction the safe-split council recorded;
landing it before #1218's `handle_brief` decomposition keeps the concrete
client from being threaded deeper into the extracted phase methods.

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

**Pending-redeploy admission hold (#1834, v0 notify-only).** When a
pending-redeploy marker exists in state redis (type drafted in
`specs/drafts/pending_redeploy.md`; promoted here by its realizing
slice), the sequencer **holds admission**: it stops consuming
`agentry:briefs` and admits no new brief into the intake chain.
Submissions are never rejected and never lost — the stream is the
parking lot; publishers (captain CLI, dashboard, dreaming listener)
keep appending, and the persisted intake cursor guarantees every
parked brief is admitted in order once the hold clears. The hold
exists so the fleet can **drain**: with no new admissions, in-flight
briefs run to terminal and the quiescent window (the
`redeploy_preflight::scan_inflight` classification owned by
`brief_lifecycle.md`, surfaced as `orchestrator inflight` exit 0 —
REUSED, never re-derived) actually arrives instead of being raced by
new dispatches. On observing quiescence while a marker is pending, the
daemon **notifies** (trace event + log): v0 is notify-only — execution
stays the sanctioned `just redeploy`, and the daemon never restarts
itself; the self-restart handoff is the explicitly deferred hard part
of #1834. The marker clears on redeploy completion or explicit captain
cancel; either way admission resumes from the cursor.

**Per-project topology-apply hold (`## PendingTopologyApply`).** Distinct from
the fleet-wide pending-redeploy hold above: this one is **per-brief**, not a
stream-wide stop. For each brief read from intake, if the brief names a project
with a `PendingTopologyApply` marker set, the sequencer **parks** it —
appends it to that project's `topology_parked_key` list rather than admitting
it into the gate chain — and continues; briefs for other projects (and
project-less briefs) are admitted normally, so the fleet keeps flowing while
one project quiesces. The check is fail-open: a marker-read or park-write error
logs and admits the brief, because a redis blip must never wedge intake. On
hold release the parked list is drained back into intake in FIFO order.

**Shipped-PR merge sweep (#1956 D2).** A shipped brief can be left with an open,
unmerged PR: when the ci-watcher leg ends with CI still pending and the brief
verdicts shipped, the brief is terminal and no role owns the merge — so a PR that
goes green *after* the verdict is never merged (the #1943a scar). The boot pass
therefore spawns a low-frequency background sweep, a sibling to the captain-direct
blesser (`fsm_merge_status::run_captain_direct_blesser`): each pass, for every
`auto/*` branch that heads an open PR whose required statuses (the Arch and CI
checks plus the `brief-fsm-shipped` context) are all green AND whose brief is in
terminal `Shipped` state, it merges the PR and records a `merged` delivery event.
This **complements** the D1 orphan-sweep open-PR guard (`brief_workspace.md`
INV-brief_workspace-orphan-sweep-open-pr-guard): D1 stops the sweep *deleting* an
open-PR branch; this sweep *merges* the shipped one.

The terminal-`Shipped` brief-state read is the **race guard** and is load-bearing:
a brief still `Walking` is owned by its live ci-watcher leg, which merges it on
its own CI-green signal, so the merge sweep MUST skip non-terminal briefs — the
two never double-merge (a second POST to an already-merged PR is a benign 405, but
the guard makes the non-race the common path). The merge is a forge **write**, so
it does NOT route through the reads-only `ForgePort` port (whose spec marks the
PR-write surface out of scope) — it runs on the same daemon-side forge-write path
the blesser already uses: a thin merge POST resident in `fsm_merge_status`,
sibling to the blesser's status POST. The ci-watcher leg's own merge primitive
lives in the role-runner crate, which the daemon does not depend on, so the sweep
cannot call it — the two are deliberately **separate** thin forge-writes, each in
its own bounded context (daemon hygiene vs the ci-watcher role), not a shared
primitive; that crate boundary, not a duplicated resolver in one context, is why
they differ.

`bin/captain.rs::main` is **NOT** a `BriefSequencer` — it is the
CLI's sub-command sequencer owned by `captain_cli.md` (`dispatch`,
`ground`, `freshness`, `new-brief`, etc.). The captain CLI publishes
a brief to `agentry:briefs` and exits; the `BriefSequencer` in the
daemon picks it up. Two distinct loops with two distinct ingresses,
intentionally separated.

**Connection-ownership.** The blocking `XREAD BLOCK` that reads
`agentry:briefs` runs on its own dedicated connection (`IntakeConn`),
never the dispatch connection that is cloned into each
`BriefExecutionDriver` task. Sharing one connection serialized every
per-step dispatch read behind the 5-second intake block (the
2026-05-29 ~5 s/step latency). The connection-ownership invariant —
blocking readers do not co-tenant a connection with non-blocking
sweepers and gates — is owned by [`monitoring.md`](monitoring.md); this
loop is one of its enforcers, not a second definition of it. The read
cursor (`STREAM_INTAKE_CURSOR_KEY`) is persisted after each accepted
brief so a daemon restart resumes after the last brief rather than from
`$` (#712); the persist is best-effort — a failed `SET` is logged and
never drops the brief.

The pub marker type `crate::brief_sequencer::BriefSequencer` anchors this
H2 against the codebase for graph-specs equivalence. The actual loop
body lives in `crate::brief_sequencer::run` (a `pub async fn`); a future PR
may refactor `run`'s body into an `impl BriefSequencer` block.

**Liveness surface (#1968).** The intake loop has three legitimate
infinite-silence states — idle blocking read on an empty stream, the
pending-redeploy admission hold, and the inline per-project permit
wait — and a silent state is indistinguishable from a wedged process
from outside (futex-parked workers are the normal resting shape of the
async runtime; log mtime is not a liveness signal because the healthy
quiet baseline exceeds any reasonable watcher threshold). The sequencer
therefore writes a periodic **liveness record** to state redis
(`agentry:daemon:liveness`) carrying the loop's current state, the
intake cursor, and a timestamp (type drafted in
`specs/drafts/daemon_liveness.md`; promoted here by its realizing
slice). Watchers and operators poll the key — never log silence — to
distinguish idle / held / permit-waiting / dispatching from wedged.
Entering the hold state and entering a permit wait are additionally
**loud at entry** (one INFO log line each, not deduped across
restarts). The record is best-effort: a failed write is logged and
never blocks intake. Cost of the gap, 2026-06-12: two healthy daemons
killed by a silence-watcher, one unnecessary fleet rollback, five
briefs destroyed by the stranding + reaping cascade.

#### Operational invariants

* INV-orchestration-single-daemon-instance: At most ONE orchestratord
  process serves an engagement's Redis state at any time. Every stream
  the daemon consumes (`agentry:briefs` intake, per-brief trace streams,
  `agentry:dreaming:triggers`) is read with a plain `XREAD` against a
  shared persisted cursor — there is no consumer group and no delivery
  exclusivity, so a second concurrent daemon double-consumes every
  envelope: one CaptainTick mints two mission briefs, both sequencers
  run the same brief, each daemon's `RoleStarted` is a phantom event to
  the other's FSM (rejected from `Walking` → `daemon_error`), and one
  daemon's terminal workspace cleanup deletes the directory the other
  is mounting into a container (the #1866 incident, 2026-06-11). The
  daemon therefore acquires an exclusive instance lock at boot, BEFORE
  its first side effect (the Redis connection and the
  `build_provenance` marker write — a doomed second daemon must not
  overwrite the live daemon's marker), and aborts startup with a
  configuration error naming the holder when the lock is already held.
  Lock release is tied to process lifetime (crash-safe), never to clean
  shutdown alone — a crashed daemon must not brick the next boot.
  [implemented: `InstanceLock` in `src/instance_lock.rs`, acquired in
  `bin/orchestratord.rs` before the first Redis connection;
  regression tests in `tests/groups/instance_lock/guard.rs`
  (crash-safe-release, already-held-abort, missing-dir);
  retire-when: never — "the daemon is the single ingress" is this
  file's H1 doctrine and the lock is its process-level enforcement;
  #1862 / #1866]

* INV-orchestration-liveness-in-every-silent-state: Every state in
  which the intake loop can be silent indefinitely (idle stream read,
  pending-redeploy hold, per-project permit wait) refreshes the
  liveness record; there is no reachable loop state that is both
  long-lived and liveness-mute. Hold entry and permit-wait entry emit
  one non-deduped INFO line each. Regression tests assert the record
  is written in each of the three silent states. [#1968 — two healthy
  daemons were killed on 2026-06-12 because silence was the only
  observable; retire-when: never — the daemon is long-running by
  design and "observable without killing the process" is a standing
  operational requirement]

## PendingTopologyApply

The per-project quiescence hold the Captain raises while applying a new
topology to a project. A value object: immutable data, equality-by-value,
persisted at a per-project state-redis key via the canonical
`pending_topology_apply_key(project)` accessor (the project slug is appended
so each project carries an independent hold; no hand-formatted key literals
outside the accessor). It carries the held `project`, the opaque
`requesting_session` that raised it, the `requested_at` stamp, and an
optional `quiesced_at` — the restart-safe mark of when the daemon first
observed that project reaching quiescence (its in-flight briefs all
terminal), omitted from the wire form until the drain completes.

Raised by `captain quiesce request --project P --session S`; released by
`captain quiesce release --project P` (which clears the marker and then drains
the parked briefs back into intake). The command lives in the **captain CLI**,
not under `provisioning`: the marker is brief-intake state in the daemon's
state redis and its release re-admits briefs to `agentry:briefs` — both of
which the provisioning bounded context cannot reach (`provisioning*` may depend
on `orchestrator-types` only, never `orchestrator-infra`, per the
`INV-provisioning-no-runtime-dep` fence). It is the sibling of
`briefing.md ## PendingRedeploy`'s `captain pending-redeploy` command.
While present, the `## BriefSequencer` holds
admission for project `P` only: as each of `P`'s briefs is read from the
intake stream the sequencer **parks** it — RPUSHes it onto the per-project
list at `topology_parked_key(P)` instead of admitting it — so it survives the
intake cursor advance; other projects' briefs are admitted normally and keep
flowing. On release the parked briefs are drained back into intake in FIFO
order. (Separately, `P`'s already-in-flight briefs run to terminal during the
hold, so the Captain applies the topology against a quiescent project.) A hold
older than its suspect-stale threshold is flagged at daemon boot (an operator
likely forgot to release); the marker is NEVER auto-deleted — the operator
owns the hold lifecycle, and surfacing the suspicion is the action.

**Distinct from `briefing.md ## PendingRedeploy`.** `PendingRedeploy` is a
single fleet-wide marker that holds *all* admission to drain the whole fleet
for a `just redeploy`; `PendingTopologyApply` is per-project and parks one
project's intake so its topology can be re-applied in isolation. Siblings
consumed by the same sequencer hold loop, not one generalized over the other.

## DaemonLiveness

The liveness record serialized to `agentry:daemon:liveness`: the loop's
current `LivenessState`, the intake cursor position, and the write
timestamp. Best-effort — a failed write is logged and never blocks intake.
Refreshed on every idle-read iteration, on every hold-loop tick, and on
every permit-wait tick; consumers treat a stale timestamp (beyond a small
multiple of the refresh cadence) as the wedged signal.

Distinct from `monitoring.md`'s agent heartbeat (`## AgentRow`, "update on
heartbeat") — that tracks per-AGENT liveness inside a brief's execution;
this record tracks the DAEMON PROCESS's intake loop itself, which is silent
precisely when no agent is running. Distinct from `build_provenance.md`'s
boot marker — that records WHICH build is serving (written once at boot);
this record proves the loop is still TURNING (refreshed continuously).

## LivenessState

Rich enum naming the loop state the record was written from: idle (blocking
stream read, nothing newer than the cursor), redeploy-hold (pending-redeploy
admission hold active), awaiting-permit (inline per-project semaphore wait),
dispatching (a brief is being admitted / driven). Never a bare bool or
string — the state names are the operator's diagnosis vocabulary.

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

**Load-bearing invariants of `handle_brief`.** Contracts the loop
enforces that are invisible from its signature. They live here because
`## BriefExecutionDriver` owns the team-orchestration walk
(RFC-orchestrator-runtime-cleavage, council CP-3); the underlying
substrates are owned by the specs cited inline and are referenced, not
re-defined, here.

- **The FSM is the sole shipped/retry authority.** Shipped-status and
  the rework counter are read only from the FSM `Walking.evidence` /
  `Walking.retry.attempt`; no in-process accumulator mirrors them
  (#539). The FSM-state semantics are owned by
  [`brief_lifecycle.md ## BriefState`](brief_lifecycle.md#briefstate)
  and [`## WalkConfig`](brief_lifecycle.md#walkconfig) — this loop reads
  that authority and is never a second source. Routed-message state is
  likewise reconstructed from the trace stream each iteration
  ([`brief_state_stream.md`](brief_state_stream.md)), not held in
  process.

- **The settle barrier is mandatory between iterations.** After each
  dispatched batch the loop blocks on `await_fsm_settled` until the FSM
  driver has folded that batch into `Walking.evidence`, before the next
  iteration's `compute_ready` read. Skipping it reads stale evidence,
  respawns an already-shipped role whose second coder run emits
  `no_changes` and fails the team — discarding the first run's valid
  commit (the root cause of every trivial-doc-brief failure on
  `agentry-self-host-v0` between #559 and its fix). On barrier timeout
  the brief MUST fail; it cannot proceed on stale state.

- **Terminal disposition is written to `:state` before return.** Both
  the `Failed` and `Shipped` exits write the terminal
  [`BriefState`](brief_lifecycle.md#briefstate) to the brief's `:state`
  record (substrate owned by
  [`brief_state_stream.md`](brief_state_stream.md)) before
  `handle_brief` returns and the workspace is torn down. Otherwise a
  brief whose container is already gone keeps a non-terminal `:state`,
  and the reaper
  ([`brief_lifecycle.md ## ReaperSink`](brief_lifecycle.md#reapersink))
  fires `BudgetExhausted` against it indefinitely (the "zombie
  `:state`" failure). Verdict-stream emission on the same paths is
  best-effort — a Redis error is logged, never propagated: the `:state`
  record is the authority, the verdict stream is downstream
  observation.

- **Chain-trigger runs before workspace destruction.** On the `Shipped`
  exit the loop runs `finalize_shipped_team` (the role-outbox
  chain-trigger, see [`## OutboxChainTrigger`](#outboxchaintrigger))
  while the workspace still exists, because chain paths (e.g. a
  planner's `next_brief_refs`) live inside the per-brief workspace
  ([`brief_workspace.md`](brief_workspace.md)) and must be read before
  teardown. Workspace cleanup on the `Failed` exit is NOT done here — it
  is handed to `lifecycle_driver::cleanup_failed_brief` on the FSM's
  terminal-Failed transition (EPIC #246).

- **Precondition-elided roles are synthesized, never silently
  dropped.** A ready role whose optional `precondition` is unsatisfied
  against `brief.payload` is partitioned out
  (`precondition::partition_by_precondition`), has a synthetic
  `RoleDone(Shipped)` pushed to the trace so the FSM folds it into
  `Walking.evidence` (`precondition::synthesize_precondition_skip`), and
  is added to the settle barrier's `expect_shipped` set so the next
  `compute_ready` observes the elision (#1000). The elision avoids the
  ~25 s container-start cost (e.g. an `ac-verifier-*` role when
  `acceptance_criteria` is absent); the runtime degrade-to-shipped path
  inside the role binary remains the architectural backstop.

`crate::brief_execution_driver::BriefExecutionDriver` is the per-brief
orchestration context that anchors this H2 against the codebase for
graph-specs equivalence. `handle_brief` (a `pub async fn`) constructs it
from the brief-scoped inputs and delegates the team walk to its private
phase methods; the per-iteration loop control flows through the
`IterationOutcome` each iteration phase returns.

## DispatchOnLanding

The reducer the daemon invokes once per brief at the moment that brief
reaches a terminal verdict. Wires the brief into its meta-brief's
lifecycle when applicable: a brief whose payload carries
`verifies_brief_id` is recorded as the verifier verdict for that meta;
a brief whose `parent_brief` is set is recorded as a child verdict and
triggers the meta-compose path when the last sibling resolves.

**`parent_brief` lineage is NOT meta membership (#1852).** Chained
briefs reuse `parent_brief` as a provenance pointer — the PR-rebaser
child a ci-watcher chain-triggers points at the WORK brief that spawned
it, and that work brief is an ordinary FSM brief with its own verdict
authority, never a DOL meta. A child terminal participates in meta
composition ONLY when the child was actually registered pending on the
meta at dispatch time: the membership signal is the child's removal
from the meta's `children_pending` set (a removal that removed nothing
means the brief was never a registered child — record nothing, compose
nothing). Without this discrimination, an unregistered child's terminal
finds an absent pending set, reads it as "last sibling resolved", and
composes a contradictory second verdict for a parent that already
emitted its own (the brf_work_1787b2 incident: parent shipped 17:48:41,
rebaser child failed 17:48:48, DOL emitted a second meta verdict
`Failed` for the shipped parent).

**The meta emit guard defers to the canonical terminal flag.** The
brief's `verdict_emitted` flag (`brief_lifecycle.md`) is the single
resolver for "this brief's terminal verdict has been emitted".
`try_emit_meta_verdict`'s claim marker is the DOL-internal idempotency
for the compose path; it MUST NOT be the only barrier between a meta
compose and a brief whose lifecycle already emitted a verdict — the
emit is refused when the canonical flag is already set. Two
disagreeing emitters gated on two separate keys is the split-brain
that produced the double verdict above.

Distinct from the per-brief FSM (`brief_lifecycle.md` owns single-brief
state transitions) and from the [`BriefSequencer`](#briefsequencer) /
[`BriefExecutionDriver`](#briefexecutiondriver) (intake + per-brief
team orchestration). DispatchOnLanding owns ONLY the meta-brief-aware
terminal hook.

Implemented in `crates/orchestrator-runtime/src/dispatch_on_landing.rs`
(RFC v4 step 7 extracted it from `daemon.rs`). The pub surface
enumerated by RFC v4 §178-183 for graph-specs anchoring:

- `dol_on_brief_terminal` — the terminal-handler entry point; called
  exactly once per brief from `daemon::dispatch_brief`.
- `on_all_children_resolved` — the meta-fanout helper invoked when the
  last child of a meta-brief lands (success-criteria branch =
  synthesize + dispatch a verifier; no-criteria branch = compose
  directly).
- `compose_meta_verdict` — reads accumulated state, picks the final
  meta verdict via [`DolEmitPort`](#dolemitport), emits + cleans up.
- `compose_verdict_parts` — pure compose: `(children, verifier) →
  (VerdictKind, reason)`.
- `downgrade_empty_rework` — daemon-side last-line-of-defense (#311
  fence) that flips a `ReworkNeeded` with all-empty findings down to
  `Shipped`.
- `children_all_shipped` — short-circuit predicate for the verifier-
  dispatch branch.

The write-side port surfaces ([`DolEmitPort`](#dolemitport) +
[`DolRecordPort`](#dolrecordport)) are described in the H2s below; the
[`RedisDolAdapter`](#redisdoladapter) is the production wiring.

## DolEmitPort

Port for the emit-side of `DispatchOnLanding`: owns the atomic
claim+XADD that emits the meta verdict + the cleanup of helper keys.
Per ISP this is split from `DolRecordPort` (the record-side); a
single production adapter satisfies both, but future test doubles
can target only the interface they need.

Method `try_emit_meta_verdict(meta_id, verdict)` runs the SETNX-style
claim AND the XADD on `agentry:verdicts` inside a single Redis EVAL
invocation — either both land or neither does. Returns the typed
`EmitGuardOutcome` (NOT a `bool`); the discriminant
`FirstClaim { verdict_stream_id }` / `AlreadyClaimed` carries the
ubiquitous-language meaning operators rely on when debugging
double-emit incidents and the XADD entry id back to the caller for
trace correlation.

Method `cleanup_meta_keys` runs after a successful `FirstClaim` and
deletes the per-meta helper keys (`children_verdicts`,
`children_pending`, `verifier_pending`, `verifier_verdict`). The
claim marker is NOT cleaned up — its 24h TTL is its retention.

Atomicity history: pre-#1038 the trait shape was a 3-method split
(`try_claim_emit` + `emit_meta_verdict` + `cleanup_meta_keys`) where
the first two ran as distinct round-trips, leaving a SETNX-then-XADD
race window where a daemon crash between the two could persist the
claim marker without ever emitting the verdict. #1038 collapses the
two write-side methods into one EVAL-backed atomic call; the cleanup
separation from RFC v4 post-review P1a (cleanup-ambiguity rationale)
is preserved.

## DolRecordPort

Port for the record-side of `DispatchOnLanding`: owns the writes into
the meta-brief's accumulated state (children_verdicts list,
verifier_verdict key, children_pending set, verifier_pending key).
Method `record_child_verdict` returns `Option<i64>`: `None` when the
SREM removal count is zero (the brief was not in `children_pending` —
it was never a registered child; record nothing, compose nothing);
`Some(pending)` when removal succeeded, where `pending` is the
post-SREM SCARD so the caller can decide whether to advance to
`on_all_children_resolved`. The removal-count discrimination is atomic
by construction — SREM reports its own count with no separate
pre-check needed.

## EmitGuardOutcome

The return type of `DolEmitPort::try_emit_meta_verdict`. A closed
discriminated union with two variants:

- `FirstClaim { verdict_stream_id }` — this caller atomically won the
  SETNX-style claim AND the verdict XADD landed in the same EVAL
  invocation. `verdict_stream_id` is the XADD entry id (`<ms>-<seq>`)
  for trace correlation and audit.
- `AlreadyClaimed` — a sibling caller already won the claim and
  emitted the verdict; this caller MUST treat the meta verdict as
  already emitted and skip onward to cleanup decisions.

Replaces the pre-RFC-v4 inline `bool` return at the SETNX site in
`compose_meta_verdict`. The bool form lost the "which arm did what"
distinction; the typed enum preserves it.

**Atomicity history.** Pre-#1038, `FirstClaim` was a unit variant
returned by a `try_claim_emit(meta_id) -> EmitGuardOutcome` round
trip; the verdict XADD ran as a separate `emit_meta_verdict(verdict)
-> String` round trip immediately after. A daemon crash between the
two left the SETNX marker set for 24h without ever emitting the
verdict — losing the meta verdict silently. #1038 collapsed the two
round trips into a single EVAL-backed atomic call; `FirstClaim`
gained the `verdict_stream_id` payload to surface the XADD id that
the post-claim round trip used to return separately. `Copy` was
dropped from the enum because the variant now carries a `String`.

## DolError

Error surface returned by the [`DolEmitPort`](#dolemitport) and
[`DolRecordPort`](#dolrecordport) trait methods. Two variants today:
`Backend` for connection, EVAL, or command failures bubbled up from
the underlying `redis` client, and `Encode` for `Verdict` JSON
serialisation failures (the emit path serialises the verdict body
into the EVAL `ARGV[1]`; the record path serialises into the
`children_verdicts` RPUSH and the `verifier_verdict` SET).

Collocated with the port traits in `orchestration_ports.rs` per CCP
(the error type and the trait surface change together). Mirrors the
workspace pattern set by `brief_state_stream.md ## EventSourceError`
and `## StateProjectorError` — context-local error enum on the spec of
the owning bounded context, so port-trait signatures never import an
infrastructure-layer error alias to satisfy their return type.

The caller in [`DispatchOnLanding`](#dispatchonlanding) converts
`DolError` back to `orchestrator_infra::Error` at the call boundary
via a local `pub(crate) fn dol_to_infra` helper (the Rust orphan rule
forbids a direct `impl From<DolError> for orchestrator_infra::Error`
in either crate without inducing a circular dependency). The helper
maps every variant to `orchestrator_infra::Error::Config(format!("{e}"))`,
preserving the display message; structured variant matching stays on
the DOL-internal side where it is load-bearing.

Ratified by RFC v4 post-review-post-review pass P4a-redux (council 3-1
RATIFY, 2026-05-25). The prior shape returned `orchestrator_infra::Result<T>`
from the port methods, which was a Dependency Rule violation flagged
CRITICAL by the post-review adversarial sub-agent sweep.

## RedisDolAdapter

Production adapter that satisfies both `DolEmitPort` and
`DolRecordPort` over a single Redis `ConnectionManager`. Lives in
`crates/orchestrator-runtime/src/lifecycle_redis.rs`. RFC v4 step 7 +
post-review P13a ratification — both DOL surfaces back onto the same
Redis instance, so one adapter type implementing both traits avoids
two connections / two clones for a pair that always runs together.
`#[derive(Clone)]` mirrors `RedisTraceWriter` so per-brief callers can
hold a cheap refcount-bump clone.

`daemon::dispatch_brief` constructs one `RedisDolAdapter` per brief
and threads it through `dispatch_on_landing::dol_on_brief_terminal`
(both arms of the terminal `match`). The DOL reducer's write-side
state mutations — verifier verdict SET+DEL, child SREM+RPUSH+SCARD,
meta verdict claim+XADD+helper-key cleanup — route through the port
methods; the adapter is the only path. Read-side queries (lrange
children_verdicts, get verifier_verdict, fetch_brief_body) stay on the
raw `ConnectionManager` because the DOL ports do not cover read-side
substrate access.

## IntentIndexerChainTrigger

Reducer the daemon fires once per brief at terminal verdict, alongside
(NOT inside) [`DispatchOnLanding`](#dispatchonlanding). DOL owns
meta-brief lifecycle; this reducer owns memory-substrate trigger.

The pub marker type `crates/orchestrator-runtime/src/dispatch_on_landing.rs ::
IntentIndexerChainTrigger` anchors this H2 for graph-specs equivalence.

On terminal verdict, the reducer synthesizes ONE Brief targeting topology
`agentry-sleeptime-v0:1` whose `payload.source_brief_id` is the terminal
brief's id and whose `payload.target_repo` mirrors the terminal brief's
`target_repo`, then calls `orchestrator_infra::redis_io::submit_brief` to
publish it. If the terminal brief carries no `target_repo`, the reducer
returns `Ok(())` immediately (INFO-logged, non-error). Failure to submit is
a Redis-write error logged at WARN by the caller; the terminal verdict path
continues unaffected (indexing is a downstream observation, not a verdict
dependency).

Exactly-once delivery is enforced by a `SET NX EX 86400` sentinel on
`agentry:iit:{source_brief_id}:emitted` evaluated before the synthesize-
and-submit step: a second invocation for the same source brief id within
the 24-hour TTL window finds the sentinel set and returns `Ok(())` without
emitting. The 24-hour TTL is the operational ceiling on memory-substrate
re-ingest after a daemon restart that replays the terminal verdict from the
trace stream; longer windows would mask genuine re-indexing needs.

Self-recursion guard (#1082): the reducer SKIPS emission when the source
brief's topology is itself `agentry-sleeptime-v0` (the indexer's own
topology). Each synthesized indexer brief has its own id and its own
idempotency sentinel, so the per-source-brief exactly-once sentinel does NOT
prevent recursion across distinct synthesized descendants — without the
topology check, every indexer brief's terminal verdict re-triggers the
reducer and the cascade is unbounded (observed live 2026-05-25, depth 4
before manual abort). The guard runs BEFORE the idempotency sentinel so a
no-op skip does not consume the source-brief sentinel slot.

Semantic owner: `lessons.md ## IntentIndexer` (Slice C mandate).

Distinct from the role-outbox `_chain_trigger` flow at
`brief_execution_driver::finalize_shipped_team` which calls
`chain_trigger::collect_chain_paths`, `chain_trigger::next_brief_paths`,
and `chain_trigger::load_next_brief`.

## OutboxChainTrigger

The role-outbox `_chain_trigger` mechanism: when a planner /
ci_watcher / auditor role ships, the daemon's `finalize_shipped_team`
reducer scans the brief payload + every role's trace messages for
`next_brief_refs` outbox keys and emits chain-trigger briefs from
those references. Distinct from `## IntentIndexerChainTrigger` (which
is a daemon-direct emission on terminal verdict, no outbox involvement)
and from `## ChainTriggerEmission` (which governs the static
invariants of every chain-trigger emitter).

The pub marker type `crate::chain_trigger::OutboxChainTrigger`
anchors this H2 for graph-specs equivalence. The behavior is
implemented by three free functions in the same module:
`chain_trigger::collect_chain_paths` (gathers the chain paths from
brief payload + trace messages), `chain_trigger::next_brief_paths`
(extracts the path list from a single payload — private intra-module
helper), and `chain_trigger::load_next_brief` (loads a brief from a
chain-trigger path).

## ChainTriggerEmission

Governs the `emit_intent_indexer_chain_trigger` entry point and the
`INTENT_INDEXER_TOPOLOGY` const that lives alongside it in
`dispatch_on_landing.rs`. Where
[`IntentIndexerChainTrigger`](#intentindexerchaintegertrigger) documents
the reducer's behavioral contract (idempotency sentinel, exactly-once
delivery), `ChainTriggerEmission` documents the static invariants that
apply to every chain-trigger emitter that shares this module.

The pub marker type
`crates/orchestrator-runtime/src/dispatch_on_landing.rs :: ChainTriggerEmission`
anchors this H2 for graph-specs equivalence.

**Pure-emit contract.** `emit_intent_indexer_chain_trigger` is a
stateless emit: input is the terminal-brief metadata (`&Brief`) and a
live `ConnectionManager`; output is a synthesized brief addressed at
`INTENT_INDEXER_TOPOLOGY` with `payload.source_brief_id = brief.id`
and `payload.target_repo = brief.target_repo()`. No state on the source
brief is mutated; the only side effect is a Redis XADD onto
`agentry:briefs`. The `Err` path surfaces a Redis write failure; the
caller logs at WARN and lets the terminal verdict path continue —
indexing is a downstream observation, not a verdict dependency.

**`INTENT_INDEXER_TOPOLOGY` const ownership.** The const is declared
in `dispatch_on_landing.rs`, not in a shared topology registry. The
invariant is structural: the self-recursion guard (`if
brief.topology.name == INTENT_INDEXER_TOPOLOGY { return Ok(()) }`)
reads the same literal that `VersionedRef::new(INTENT_INDEXER_TOPOLOGY,
1)` uses to address the synthesized brief. Both are in the same file,
so a rename — or drift between the guard literal and the address
literal — is visible in one diff review. A topology-registry
indirection would place the guard and the address literal in separate
files and make the co-location invariant invisible to reviewers.

**Recursion guard cross-reference (#1082).** The guard precedes the
idempotency sentinel so a no-op skip does not consume the source-brief
sentinel slot. Without the guard, every indexer brief's terminal verdict
re-triggers the emitter — each synthesized descendant has its own `id`
and its own `agentry:iit:{id}:emitted` sentinel, so the per-source
idempotency gate does NOT prevent cross-descendant recursion. The
cascade was observed live (2026-05-25, depth 4 before manual abort).
The topology check is the structural fix; the idempotency sentinel
guards against daemon-restart replay, not against self-recursion.

**Pattern for new chain-trigger emitters.** Future emitters (composer
chain, dreaming chain, lessons-indexer chain) MUST follow this pattern:

1. Declare `pub const <CHAIN>_TOPOLOGY: &str = "<topology-name>"` in
   `dispatch_on_landing.rs` alongside `INTENT_INDEXER_TOPOLOGY`.
2. Implement `pub async fn emit_<chain>_chain_trigger` in the same file
   with `if brief.topology.name == <CHAIN>_TOPOLOGY { return Ok(()) }`
   as the FIRST statement (before the idempotency sentinel).
3. Call the new emitter from `daemon::dispatch_brief` alongside the
   existing `emit_intent_indexer_chain_trigger` invocation.
4. Add a new H2 in this spec that cites the topology const, the guard,
   and the pure-emit contract.

The const-co-location rule (guard literal and address literal in the
same file as the emitter function) is the load-bearing invariant.
Moving either literal to a separate registry invalidates co-location.
