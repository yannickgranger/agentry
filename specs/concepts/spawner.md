# Spawner

> Renamed from `execution.md` in the post-#666 council-synthesized
> split. Filesystem concepts (BriefWorkspace, TerminationDisposition,
> WorkspaceEntry, GcTarget) extracted to `brief_workspace.md`;
> DAG-execution prose relocated to `registry.md` under the
> `message_graph` mechanics subsection. See
> `council/execution-scope/synthesis.md` for the deliberation record.

The bounded context that owns *running a single role inside a
container substrate* — spawn, stdin bundle, event stream, permit
enforcement, inter-role message delivery, and outcome collection.
Consumes `BriefWorkspace` from `brief_workspace.md` as a bind-mount
source threaded through `RunAgentCtx.workspace`; produces verdicts
consumed by `outcome.md`.

Customer of `briefing` + `registry` + `permits`; supplier of
`outcome`. When the team's terminal role is a ci-watcher (as in
`agentry-self-host-v0`), the daemon keeps the workspace alive
through the ci-watcher run — though ci-watcher itself does not bind
the workspace, the shipper's preceding push may still be referenced
by the running ci-watcher process. Workspace teardown happens only
after the terminal role's verdict lands; the spawner observes that
verdict via `AgentOutcome` and surfaces it to the daemon, which in
turn drives `brief_workspace`'s `TerminationDisposition`.

Distinct from `brief_workspace`, which owns the host filesystem
substrate the spawner mounts in (workspace is allocated and torn
down by the daemon, not the spawner); from `agentry-role-runtime`,
which is the **inside-the-container** runtime executed by each role
(the binary the spawner invokes); and from `permits`, which is the
capability envelope the spawner *enforces* via stdin/env at spawn
time but does not own.

## AgentStartup

The JSON bundle written to the spawned container's stdin: brief, role,
permit, team context. Published Language between `execution` and the agent's
entrypoint script.

## TeamContext

Per-role, per-brief context handed to the container: messages routed to
this role from upstream roles in the same team.

## RoutedMessage

One inter-role message: sender role name, target role name, payload JSON,
timestamp. Accumulated by the daemon as upstream roles ship and filtered
into each downstream role's `TeamContext` at dispatch time. The ci-watcher
in `agentry-self-host-v0` reads its inputs (`pr_number`, `pr_url`,
`head_sha`) entirely from `TeamContext.messages`; the shipper emits a
Message addressed to the ci-watcher immediately before `emit_done "shipped"`.

## AgentHandle

The teardown-facing reference to a spawned container: agent id and
container name. Returned by the `Spawner` so the daemon can reference the
container post-run.

## ContainerHandle

The dashboard-facing reference to a *running* role container, held in a
process-wide `BriefId`-keyed registry inside the spawner. Carries the
container name and the host workspace path (when the role declares a
`WorkspaceMount`). Inserted on `cmd.spawn()` via an RAII
`RegistrationGuard` whose `Drop` removes the entry on every exit path —
including any `?`-bubbled error before `child.wait()` returns — so the
registry never leaks. Read by the dashboard's `kill` and `workspace_path`
helpers to address a brief's running container without grepping podman
state.

## AgentOutcome

The full post-run record for one role: the handle, the verdict, and the
outbox (messages the role emitted that may feed downstream roles).

## AgentExitAttribution

Kill-cause attribution for a container that exited carrying **no terminal
`done` event**. Decodes the podman/OS exit code into a named cause so the
outcome seam emits an explicit, operator-legible data point instead of the
opaque `agent exited without done event (code=137)` that collapsed OOM /
reaper-kill / dev-down sweep / manual stop / genuine crash into one
indistinguishable string (the 2026-05-27..29 "random instability").

- `Signalled { signal }` — exit code `128 + N` (the Unix signalled-exit
  range `129..=192`); `137 → signal 9 = SIGKILL`. `compute_verdict` only
  reaches the no-`done` branch when the spawner did NOT initiate the stop
  (no wall-clock timeout, no permit violation), so a signalled death here is
  **by definition external**: the reaper, a `dev-down`/redeploy sweep, the
  OOM-killer, or a manual `podman stop/kill`. `reason()` names this.
- `SelfExit { code }` — a non-signal exit code; the agent exited on its own.
- `Unknown` — no exit code was captured.

The seam itself emits a structured `tracing` event (`target: "outcome_seam"`)
at each verdict decision recording what crossed the seam — terminal event
present, exit code, attribution, resulting verdict. The level split is
load-bearing: the non-detach (sync) path logs at **INFO** (no clean `done`
event arrived — always operator-worthy), the clean detach path at **DEBUG**
(visible in debug mode without flooding default logs). `attribution` is
populated ONLY on the genuine no-`done` branch; on the timed-out /
permit-violation paths the spawner itself initiated the stop, so no
external-kill cause is attributed there. Distinct from `AgentOutcome` (the
post-run record) and from `Verdict` (the team-level disposition): this type
only classifies *why a no-`done` exit happened*.

## Spawner

The abstract container-lifecycle trait. Substrate-specific
implementations (e.g. `PodmanSpawner`) specialise it. The contract:

- **`run_agent`** — take a borrowed `RunAgentCtx` bundle and a Redis
  connection; run the agent to completion against the container
  substrate; yield the role's `AgentOutcome` (fallible against the
  runtime error type). The single lifecycle method — keeping the input
  surface in `RunAgentCtx` lets the implementation see however many
  inputs it needs without widening the method signature.

#### Operational invariants

These are prose-only contracts the spawner substrate must uphold —
graph-specs validates concept-to-type equivalence, not call-graph or
literal-shape invariants. Each bullet names the contract, why it
exists, and where it currently leaks (when applicable).
Each anchor's `[enforced-by: ...; retire-when: ...]` annotation names the enforcement layer.

- INV-spawner-canonical-container-name: **Canonical container name `agentry-{agent_id}`.** Every production
  container is named via `spawner::container_name`
  (the `orchestrator_runtime::spawner` module). The helper is
  the single source of truth for the prefix and shape.
  **WHY:** if the prefix or shape ever changed (e.g., to add a forge
  discriminator), every consumer must observe the change atomically —
  the reaper's `podman kill {name}`, the probe's
  `podman ps --filter name={name}`, the abort path's stop-then-kill.
  Inline reconstruction at multiple callsites would drift silently.
  Verified zero inline reconstructions on develop tip post-merge: every consumer routes through the helper. The arch-ban-inline-container-name.cypher fence rule queued in the Fence-rule roadmap below prevents regression.
  [enforced-by: cfdb rule (.cfdb/queries/arch-ban-inline-container-name.cypher); retire-when: never]

- INV-spawner-canonical-container-labels: **Canonical container labels.** Every production container carries
  three labels written at spawn-time
  (the `orchestrator_runtime::spawner` module’s single podman-run site):
  `agentry.brief={brief_id}`, `agentry.role={role_name}`,
  `agentry.agent={agent_id}`. The reaper filters by `agentry.brief`
  to locate a brief's containers; the dashboard's CLI inspection
  paths (`bin/orchestrator.rs:193`) and the `reaper_redis` filter-
  side construction (`reaper_redis.rs:316`) use the same label
  vocabulary.
  **WHY:** the label is the only structural anchor that survives a
  daemon crash before a `:state_log` entry lands — the container
  exists and is labelled even if Redis never saw the transition.
  Losing the label would orphan the container without a recovery
  path.
  [prose-only: every podman run invocation in the spawner module writes the three labels (agentry.brief, agentry.role, agentry.agent); behavioural coverage in spawn integration tests; retire-when: arch-ban-podman-run-without-canonical-labels]

- INV-spawner-kill-best-effort: **Best-effort kill semantics.** A missing container on kill is NOT
  a failure; stop-then-kill is the operator-friendly pattern; errors
  are logged at warn and never abort the caller (see
  `cli_abort.rs:211-245` and the reaper's invocations via
  `runtime_registry::kill`).
  **WHY:** the kill paths are best-effort cleanup, not correctness-
  critical writes. Bubbling a "container already gone" error would
  convert an intended no-op into a brief failure. The FSM's
  universal-aborts arm handles the resulting `BudgetExhausted` event
  independently.
  [prose-only: cli_abort.rs + reaper kill paths log-at-warn on missing container, never abort caller; retire-when: never — operator-friendly semantics by design]

- INV-spawner-liveness-probe-non-blocking: **Non-blocking liveness probe.**
  `daemon_resume::container_alive(agent_id)`
  (`crates/orchestrator-runtime/src/daemon_resume.rs:363-…`) MUST
  NOT block the daemon event loop. Bounded by the `podman ps`
  round-trip (typically <100ms); never `podman wait` or any other
  blocking primitive.
  **WHY:** `daemon_resume` runs once per boot scan over every
  `agentry:brief:*:state` key; a blocking probe over a populated
  production Redis would stall startup. SCAN-based iteration over
  the state-key namespace is paired with non-blocking probes per
  record.
  [prose-only: daemon_resume::container_alive uses non-blocking podman ps round-trip; retire-when: arch-ban-blocking-podman-primitive]

- INV-spawner-spawn-name-label-atomic: **Spawn → label/name binding is atomic.** Every spawned container
  carries BOTH the agent_id-derived name AND the brief-id-derived
  label as part of the SAME `podman run` invocation. There is no
  "create then label" two-step.
  **WHY:** if the spawn succeeded but labelling failed
  (hypothetical two-step path), the reaper could not locate the
  container by brief, leaving it to leak until the wall-clock
  timeout fired without a kill target. The single-invocation
  binding closes this hole structurally.
  [prose-only: single podman run invocation binds both name and labels (spawner module); retire-when: never — atomic by construction]

- INV-spawner-cleanup-independent-of-fsm: **Cleanup independence from FSM state.** The container kill path
  (reaper, `cli_abort`) does NOT consult the brief's FSM state before
  killing; it acts on the label filter alone. The FSM observes the
  kill via the resulting `BudgetExhausted` or agent-side terminal
  event, NOT via a synchronous callback from the spawner.
  **WHY:** decoupling lets the reaper run on its own 30s cadence
  without taking a write lock on the brief's state key. The FSM
  remains the sole authority over state transitions; the spawner is
  the substrate the FSM observes through events.
  [prose-only: reaper + cli_abort act on label filter only, do not read brief FSM state; retire-when: never — decoupling is intentional]

- INV-spawner-network-membership: **Network membership.** Every spawned container joins `agentry-net`
  (the `orchestrator_runtime::spawner` module’s single podman-run site). The network is
  created out-of-band by the provisioning layer — a declared network reconciled at
  provision time (`provisioning.md ## Provisioner`), not a spawn-time recipe; spawn
  fails loudly if it doesn't exist.
  **WHY:** roles need to reach the sccache Redis and future
  per-brief services by container name; the shared network is the
  substrate. Failing loudly on a missing network beats silently
  spawning isolated containers that can't reach dependencies.
  [prose-only: the spawner module’s podman run joins agentry-net; the network is provisioned out-of-band; spawn fails loudly without it; retire-when: arch-ban-podman-run-without-agentry-net]

## RunAgentCtx

Borrowed bundle of inputs to `Spawner::run_agent` — brief, role, permit,
verifying key, team context, optional brief workspace, optional resolved
`Profile` (slice I/2c — the `.agentry/profile.toml` for the brief's
`target_repo`), and optional default forge host (substrate gap #588
fence: when the brief omits `forge_host`, the spawner writes
`cfg.forge.default_host` into the startup bundle so every role-runner
observes one resolved value). Keeps the trait method signature narrow
(two arguments) regardless of how many inputs the implementation needs
to see. Parallel to the forge_host cascade, the spawner also injects the
brief's host workspace path into the startup bundle's
`/brief/payload/host_workspace` (sourced from `RunAgentCtx.workspace`'s
`BriefWorkspace.host_path`) when a workspace is allocated, so a
chain-triggering role-runner (ci-watcher) emits a host-resolvable
`next_brief_ref` instead of a hardcoded prefix (#761). It also carries
`suppress_fsm_events`: when `true` this is the non-canonical recon pass of
the coder two-pass recon lifecycle, so the spawner skips the spawn +
terminal trace appends (and the projector `sadd`) and the brief records
exactly one `CoderStarted` + one `RoleDone` for the canonical write pass.

Because the recon pass suppresses the `:state` projection, a brief mid-recon
has a `:body` and a `walker_claim` (the sequencer acquires it before
dispatch) but no `:state` yet — invisible to the dashboard's active-brief
derivation, or surfaced as a false ORPHANED badge. The dashboard makes the
recon pass observable WITHOUT any spawner-side write: it derives a `recon`
display status from the existing keys — claimed (`walker_claim` present) but
not state-minted (`:state` absent) — per `monitoring.md ## DashboardStore`
("Recon visibility", #1968). The spawner emits no recon marker; the
derivation is display-layer only.

## TraceWriterFactory

The injected, per-use constructor of a [`TraceWriter`](brief_state_stream.md ## TraceWriter)
that the spawner and `LocalPodmanExecutor` use to mirror each agent event onto the
brief's trace stream. It is a backend-neutral function value — given a connection
handle, it yields a boxed trace writer — held as a shared, cloneable factory: the
detach-path teardown moves an owned clone into its background task, while the
synchronous event-loop and finalize paths borrow it.

It exists so the Execution context's spawn/teardown machinery never NAMES the
concrete redis trace adapter (`RedisTraceWriter`, owned by the lifecycle/observe
context). Only the daemon composition root constructs the factory over that
adapter and injects it through [`## RunAgentCtx`](#runagentctx) and the executor
constructor; the spawner depends only on the kernel `TraceWriter` port. This is
the dependency inversion that lets the Execution adapter home in its own crate
without a back-dependency on the daemon crate (RFC-orchestration-substrate §10).

Distinct from `TraceWriter` itself (the port, owned by `brief_state_stream.md`):
this is the Execution-context *injection seam* for that port, not the port.

## Executor

The backend-neutral PORT for running one role end-to-end AND operating its
in-flight run (RFC #722 R2/R4; widened per `RFC-orchestration-substrate §10`
R9): an async trait whose realisation is the Execution context's one podman
adapter (`## LocalPodmanExecutor`, homing in `execution-podman`). Distinct
from `Spawner`, the legacy single-method lifecycle trait the port
supersedes. Every method is keyed by the brief-scoped `RunHandle` — the
Execution context's own addressing — so a consumer reaches every per-brief
operation through the injected `Arc<dyn Executor>`, never the concrete
adapter crate.

The four lifecycle methods:

- **`dispatch`** — given a `RoleSpec` (the image-free domain-intent
  dispatch unit) AND the pre-resolved `AgentRole` record the composition
  root already fetched, launch the run and yield a `RunHandle` (the
  serializable, backend-reconstructible reattach key). The resolved role is
  supplied alongside the spec — never folded into it — so the adapter
  consumes the record the composition root fetched instead of re-reading the
  role from its backend (RFC-declarative-workloads §6/§16: resolution happens
  once at the composition root, the engine never fetches its own inputs).
  `RoleSpec` stays image-free (R4); `AgentRole` carries the image and lives in
  the same kernel crate as the port, so the parameter adds no crate coupling.
  Fallible, surfacing `ExecutorError::Dispatch`.
- **`events`** — given a `RunHandle`, return the run's live
  `EventStream` (the backend-neutral pinned, boxed, `Send` stream of
  `Event`s). Synchronous — it hands back the stream, not an awaited
  result — so `daemon_resume` can reattach to an already-running role's
  event flow.
- **`signal`** — given a `RunHandle` and a `RunSignal` (`Abort | Retire`,
  see `## RunSignal`), deliver the out-of-band operator / abort / retire
  signal to the run. Fallible, surfacing `ExecutorError::Signal`.
- **`await_outcome`** — given a `RunHandle`, await and yield the run's
  terminal `RunOutcome`. Fallible, surfacing `ExecutorError::AwaitOutcome`.

The per-brief OPERATIONAL verbs (`RFC-orchestration-substrate §10` R9 — the
seam the daemon, the reaper, and the dashboard reach through the injected
`Arc<dyn Executor>` instead of naming the concrete adapter crate; today's
crate-named operational free functions become these port methods):

- **`observe`** — given a `RunHandle`, return the raw running-set
  observation for that run (the `## RunningCheck` signals), **NOT** a
  classified liveness verdict: the adapter reports the raw `(spawned,
  exit_success, listed)` reading and the daemon keeps the fail-safe POLICY
  (`brief_lifecycle.md ## ContainerLiveness`, #1559 — the reaper fails
  CLOSED, the boot-reattach scan fails open-to-dead; two consumers with
  opposite fail-safe directions must not share one classified verdict). The
  port form of the adapter's `check_container_running`, and the **canonical**
  per-brief container-liveness read: it subsumes the draft
  `reconciler.md ## SubstrateProbe` (which existed only because the #722 port
  "had no read method" — §10-R9 added it), so the brief-FSM reconciler and the
  `daemon_resume` boot-classification consume `observe`, never a separate probe.
- **`list_runs`** — given a scope (one brief's `agentry.brief` label, or
  "all"), enumerate the matching running set as `Vec<RunHandle>` — the
  reaper's per-brief reap (one brief's N members) and the operator
  `abort --all`. Stays `RunHandle`-keyed: the `agentry.brief` / `agentry.agent`
  labels reconstruct the handle even for daemon-untracked containers
  (`INV-spawner-cleanup-independent-of-fsm`), so no brief-free reference is
  needed here.

**Homonym callout (load-bearing — NOT a reversal of
`topology_reconciler.md`).** These per-brief operational verbs are
**distinct from** the topology-reconciler's fleet-set observe
(`topology_reconciler.md ## ActualTopology` / `## FleetObserve`), which
reads the standing-fleet running SET keyed by `agentry.fleet` / `agentry.role`
(headcount-out, **no brief**, `## RunRef`-keyed). Same verb ("observe a
running thing"), two oracles over two bounded contexts: a *brief* versus
*the fleet*. A future slice MUST NOT fold the per-brief reap onto the
reconciler's fleet port — it would invert ownership (Execution depending on
the reconciler) and conflate the two label vocabularies. Both ports' podman
realisation lands in `execution-podman` off one shared `podman ps` helper;
the reconciler crate stays backend-neutral.

## ExecutorError

The error surface of the `Executor` port — one variant per fallible method
(`Dispatch`, `Signal`, `AwaitOutcome`), each carrying a `String` detail.
Infra-free by construction: the port lives in the shared kernel
(`orchestrator-types`), which cannot depend on `orchestrator-infra`, so the
port's error cannot be the infra error type. The podman adapter maps its
backend failures into the matching variant; `orchestrator-infra` bridges
`ExecutorError` into its own `Error` via `From`, so the runtime driver still
propagates a port failure with `?` and only ever reads the message — the
relocation is behaviour-neutral.

## EventStream

The backend-neutral live event stream for a run: a pinned, boxed,
`Send` stream of `Event`s returned by `Executor::events`. Lets
`daemon_resume` reattach to an already-running role's event flow
without knowing which substrate produced it.

## RoleSpec

The domain-INTENT dispatch unit handed across the executor port: the
brief, the role KIND (`RoleName`), the minted `WorkPermit`, and the
placement / resource intent enums. Image-free by construction (R4) — it
carries no image, digest, version, host path, cpu/memory number, or
node name; the backend resolves those from `role_kind` when the port is
wired (B2).

## RunHandle

The SERIALIZABLE, backend-reconstructible reattach key for a run (RFC
R2) — not an in-process child handle. Carries the agent id and
container name so `daemon_resume` can reconstruct the backend reference
and reattach `events()` / `signal()` / `await_outcome()` to an
already-running role after a daemon restart.

## RunOutcome

The terminal record of one role-run: the `RunHandle` plus the
`Verdict`. Role-emitted messages flow via the event stream, not this
record; downstream message routing is reconciled when the port is wired
(B2).

## RunSignal

The out-of-band operator signal delivered to a run via `Executor::signal`.
RFC R1 moved permit kill-on-violation INTO the sandbox, so this is reduced
to the latency-tolerant operator path. Two variants (`RFC-orchestration-substrate
§10` R9):

- **`Abort`** — the operator / budget kill of a run (the existing variant;
  the dashboard `kill` and the reaper's teardown of an orphaned brief's
  containers).
- **`Retire`** — graceful retire of a run, distinct from an abort: the
  topology-reconciler's surplus-retire of an over-count standing instance
  (`topology_reconciler.md ## TopologyDiff` "surplus"). NOT the reaper's
  orphan teardown — that is a forceful `Abort` (above); `Retire` is the
  reconciler-surplus path only.

Extensible as new operator signals surface. The per-brief Execution path
(`## Executor`) delivers the signal keyed by the brief-scoped `RunHandle`;
the fleet path (`topology_reconciler.md`) addresses a standing instance by
the brief-free `## RunRef` and delivers `Retire`.

## RunningCheck

The raw, backend-neutral signals of one "is this container in the running
set?" probe — the observation the daemon CLASSIFIES into a liveness verdict —
returned across the `Executor` port by `observe` (the port form of
`check_container_running`). It
carries `spawned` (the probe process launched), `exit_success` (it exited
cleanly — authoritative only when `spawned`), and `listed` (the running set
named the container). The daemon keeps the POLICY: the reaper fails CLOSED
(`brief_lifecycle.md ## ContainerLiveness`, #1559 — a spawn error or non-zero
exit is `Uncertain`, never `Gone`), the boot reattach scan fails open-to-dead.
The adapter owns the `podman ps --filter name=… --format {{.Names}}` invocation
and the `{{.Names}}` template; the daemon names only the container through the
`RunHandle`, so a future non-podman `Executor` realises the same probe behind
the same value (RFC-orchestration-substrate §5/§6/§10: execution detail lives
only in the adapter).

**Distinct from** `provisioning.md ## ContainerProbe` (the DECLARED
container-readiness check, a member of the declared `Workload`) and from
`brief_lifecycle.md ## ContainerLiveness` (the daemon's CLASSIFIED verdict this
observation feeds): `RunningCheck` is the backend's raw running-set reading,
before any fail-safe policy. A **value object of the `Executor` port**
(`orchestrator-types`, sited alongside `## RunHandle` / `## RunSignal` — a kernel
type, so the kernel port can RETURN it without importing an adapter, exactly as
`## ExecutorError` is kernel-owned and the adapter merely MAPS into it); the
`execution-podman` adapter **PRODUCES** it from its `podman ps` read, it does not
OWN it. The per-brief agent-container operational surface it serves (liveness
`observe`; reap / abort-all via `list_runs` + `signal`; the SPAWN-argv realisation
the spawner drives) realises in `execution-podman` — **distinct from** the
substrate-SERVICE surface that STAYS in `provisioning-podman` (`provisioning.md`):
two contexts, two adapter crates, split by reason-to-change, not by the shared
`podman` mechanism.

## Locality

Placement INTENT for a run — `Bulk`, `PublicIp`, or `Trusted` — NOT a
node name. The backend maps each variant to a concrete node / substrate
when the port is wired (B2).

## ResourceClass

Resource INTENT for a run — `Bulk` or `Realtime` — NOT cpu / memory
numbers. The backend maps each variant to concrete resource limits when
the port is wired (B2).

## PodmanSpawner

The concrete spawner backed by rootless Podman. It realises the **primary
member** of the per-brief `Batch` (`provisioning::render` → `Batch.container`):
the declared facts — image identity, the passthru env keys, the workspace volume
mount — are read off that declared `ContainerSpec` (the same render seam the
co-scheduled members use), never re-read off the role and never discarded. The
primary is not a separate concept from a co-scheduled member; it differs only in
*interaction* — the daemon pipes the startup bundle to its stdin and reads its
NDJSON events. The realisation the declared model leaves to the backend (sccache
/ TLS / redis-loopback rewrite / brief env, role mounts, MCP config, the `/recon`
and bare-clone `.clones` binds, the entrypoint + prebaked-aware bootstrap) is
layered on top. So it assembles the `podman run` command (env passthrough, bind
mounts, inline script bootstrap), pipes the startup bundle to stdin, reads NDJSON
events from stdout, enforces the permit's `ToolAllowlist` and `PermitScope` on
every `ToolCall` event, accumulates the outbox, builds a verdict. When a role declares
`exitpoint_script`, the `PodmanSpawner` bootstrap chains it after the
entrypoint: it runs `bash -c "$AGENTRY_SCRIPT"`, captures the
entrypoint exit code (`_rc=$?`), and `exec`s `bash -c
"$AGENTRY_EXITPOINT"` ONLY when `_rc` equals `0` and `AGENTRY_EXITPOINT`
is non-empty; otherwise it `exit`s with `_rc`. The entrypoint's
early-error paths short-circuit via `exit 0` after emitting `done`, so a
clean (zero) entrypoint exit — including those early-error paths — runs
the exitpoint, whose output is safely discarded post-terminal; a
non-zero entrypoint exit skips the exitpoint and propagates the code.
This gives every role a substrate-agnostic place for post-worker gates
without forking the script surface.

The inline bootstrap's package install is **transitional**. By default it
installs a baseline package set plus the role's declared `binaries` (and
`sccache` when the role opts in) at spawn via the role's package manager. When
the role is `prebaked` — it references a baked image-class that already carries
those tools (`registry.md ## AgentRole`, `provisioning.md ## ImageManifest`) —
the spawn-time install is **omitted**. This is the bridge toward RFC §5's
end-state, where spawn-time package installation is eliminated entirely (every
role runs a baked image, customised with code only) and the inline-install path
retires. At that point the primary container is realised through the one generic
declarative container path (`RFC-declarative-workloads` §4/§8), with `podman` as
one `Executor` adapter selected from `substrate_class` — never a special spawn
mechanism.

Spawned containers are named `agentry-{agent_id}` (via the
`spawner::container_name` free helper) and carry three labels written
at `podman run` time: `agentry.brief={brief_id}`,
`agentry.role={role_name}`, `agentry.agent={agent_id}`. The labels are
the only filter key the wall-clock reaper and operator-driven abort use
to locate a brief's containers; the name is the only identifier
`daemon_resume`'s `container_alive` probe uses to classify orphaned
records on daemon boot. Every container joins the shared `agentry-net`
podman network so roles can reach the sccache redis and future
per-brief services by container name; the network is created
out-of-band via `just agentry-net-up` and spawn fails loudly if it
doesn't exist.

#### Post-event-loop teardown — detach contract (issue #999)

When the role emits a terminal `done` event cleanly (no wall-clock
budget exceeded, no permit violation), `PodmanSpawner::run_agent`'s
post-event-loop helper `finalize` computes the verdict from the
terminal event alone — exit_code is not load-bearing on this path —
and returns the `AgentOutcome` to the daemon **before** the container's
stderr drain, `child.wait()`, and `terminated` trace-event append
complete. Those three cleanup steps run in a `tokio::spawn` background
task that owns the `Child` handle for the rest of the container's
lifetime.

**Why:** the daemon's batch `join_all` was the dominant per-brief
latency cost (~35 s per role transition × four transitions per brief
in `agentry-self-host-v0` = ~140 s on the typical 14-min brief).
Detaching the cleanup releases the daemon to pick the next ready-set
and dispatch the next batch immediately on the verdict, without
waiting on podman's exit bookkeeping.

**Observability consequence:** the `terminated` trace event MAY arrive
on `agentry:brief:{id}:trace` AFTER the daemon has already observed
the verdict via `AgentOutcome` and advanced the FSM. Dashboards may
see the verdict reflected in `Walking.evidence` before the matching
`terminated` event appears in the trace tail. The two paths are
eventually consistent.

**Edge paths stay synchronous.** Three conditions disable the detach:

* No terminal event (`terminal: None`) — `compute_verdict` embeds
  `exit_code` in the `agent exited without done event (code=...)`
  reason string. exit_code is load-bearing; must wait inline.
* Wall-clock budget exceeded (`timed_out: true`) — the read loop was
  dropped and the spawner called `podman stop -t 1`; finalize must
  wait for the kill to resolve. A spurious terminal event captured
  in the same race does not unlock the fast path.
* Permit violation (`permit_violation: Some(_)`) — the read loop
  killed the container mid-stream; the verdict is constructed from
  the violation string and the cleanup is synchronous for the same
  reason as the timeout path.

The `should_detach_finalize(terminal, timed_out, permit_violation)`
predicate (pub for peer-test visibility) gates the path split; the
peer test in `tests/groups/misc_domain/spawner_detach_teardown.rs` pins the
truth table.

#### Fence-rule roadmap (out of scope for this PR)

These invariants are prose-only today. Follow-up cypher rules to
land, one per PR, per the invariant-harvest methodology (#660 /
#661 / #664):

- `arch-ban-inline-container-name.cypher` — ban
  `format!("agentry-{...}")` outside `spawner::container_name`.
  The helper is `pub`, so external callers (`cli_abort`,
  `daemon_resume`, `watchdog`) can delegate.
- `arch-ban-inline-brief-label.cypher` — ban
  `format!("agentry.brief={...}")` outside `PodmanSpawner::run_agent`;
  the reaper's filter-side construction
  (`reaper_redis.rs:229`) is the documented exception.
- `arch-ban-podman-outside-spawner.cypher` — ban
  `tokio::process::Command::new("podman")` outside the spawner
  module's call-graph (`cli_abort` + the reaper are the documented
  exceptions; arbitrary modules invoking podman directly are not).
- `arch-ban-execution-tokens-outside-executor.cypher` — RFC #722 R5.
  Ban execution-backend token names (podman, nomad, kube, image_sha,
  container_sha, host_containers, loopback, rewrite_url, passthru_env,
  placement, bin_pack, raft, alloc_id, job_spec) from appearing in
  `:Item` qnames inside `orchestrator_types::*`,
  `agentry_role_runtime::*`, or `orchestrator_runtime::*` outside the
  executor carve-out (`orchestrator_runtime::executor::*` by qname,
  NOT path-glob). Retire-when: Tier-0 type-level guards on `RoleSpec`
  field types make name-matching redundant (R5 is ultimately superseded
  by R4-style compiler guards that enforce the port boundary at the type
  level). Cross-reference: RFC #722 R5.
- `arch-ban-hardcoded-url-outside-config.cypher` — #1072. Ban complete
  `https?://host[:port][/path]` URL string literals from appearing
  outside `crates/orchestrator-infra/src/config.rs` (the canonical
  figment-default home, per `specs/concepts/configuration.md` ## Configuration H1)
  and outside `tests/` subtrees. Principled carve-out: `config.rs` is
  the ONLY place AGENTRY_-prefixed env reads are permitted and the ONLY
  place that owns service endpoint defaults; URL literals here are the
  figment default values, not hardcoded operational endpoints. All other
  production crates must read URLs from env (dev defaults live in the
  justfile via `env_var_or_default`; containers receive the value via
  `passthru_env` injection). Retire-when: never — the URL-in-config
  discipline is a permanent architectural boundary.

#### ContainerShaFreshnessCheck

Pre-spawn SHA fence underpinning the `just redeploy` doctrine (see
CLAUDE.md § *Redeploy after merge*). Before `PodmanSpawner` dispatches a
role, `orchestrator_runtime::spawner::check_container_sha_freshness`
compares the daemon's compile-time `BuildProvenance` SHA — written to
Redis at `MARKER_KEY` by the build-pipeline (Slice A of EPIC #635) —
against the role-runner binary's embedded SHA emitted on
`<runner-binary> --version` stdout as a single line of `BuildProvenance`
JSON (Slice B of EPIC #635).

**Input contract.** Takes a `&AgentRole` (scanned for a mount whose
`target` matches `/usr/local/bin/*-runner`, the operator-installed runner
binary convention shared across every `*-runner-binary` recipe in the
`justfile`) and a `&mut ConnectionManager` (Redis connection used to GET
the daemon's marker SHA from `MARKER_KEY`).

**Output contract.**
- `None` — SHA match confirmed, or graceful degradation (see failure
  semantics below). The spawn proceeds.
- `Some(Reason::ContainerSHAStaleness { daemon_sha, runner_sha })` — the
  daemon and runner SHAs differ. The caller refuses the spawn; the
  operator must run `just redeploy` to atomically rebuild all runner
  binaries from the current git HEAD before retrying.

**Failure semantics.** Every error path — marker key missing in Redis,
unparseable marker JSON, no `/usr/local/bin/*-runner` mount declared on
the role, host binary exec failure, non-zero or empty `--version` output,
unparseable `BuildProvenance` JSON from stdout — returns `None` and emits
a `WARN` log entry. Graceful degradation prevents infra absence (a
freshly provisioned host with no marker written yet) from stalling the
fleet; the WARN log gives operators a signal to investigate without a
hard brief failure.

**Doctrine anchor.** This function is the per-spawn enforcement of the
`just redeploy` doctrine: `just redeploy` rebuilds the daemon and ALL
role-runner binaries atomically from one git HEAD, SHA-fences the fleet
before going live, and aborts without starting the daemon if any runner
mismatches. `check_container_sha_freshness` gates each individual role
dispatch so a stale runner is rejected before a container is launched.

#### LoopbackUrlRewrite

Two pure rewrite helpers that translate host-loopback service URLs into
the container-addressable equivalents on `agentry-net`:

- `orchestrator_runtime::spawner::rewrite_loopback_redis_url` — rewrites
  a `127.0.0.1` or `localhost` host to `agentry-dev-redis`, port `6379`
  (the state-redis in-container port; `6380` is the host-side publish
  port only).
- `orchestrator_runtime::spawner::rewrite_loopback_meili_url` — rewrites
  a `127.0.0.1` or `localhost` host to `agentry-meilisearch`; port is
  preserved because the `meilisearch-up` recipe binds `7700:7700`, so
  the same port number is correct inside and outside the container.

**When each rewrite fires.** Both helpers are called from the
`AGENTRY_REDIS__URL` / `AGENTRY_MEILI__URL` passthru loops in the
spawner when forwarding service URLs into containerized roles (e.g.
`post-mortem-clusterer-agentry`, `intent-indexer-agentry`). A role that
declares the relevant key in its `passthru_env` will have any
host-loopback address translated before the env var is injected into the
container.

**sccache vs state-redis identity invariant (per #590).** sccache ALWAYS
uses the dedicated `agentry-sccache-redis` endpoint (allkeys-lru, 2 GB),
addressed by container name via `container_redis_endpoint()` — never the
state redis. The state redis (`agentry-dev-redis`, noeviction, 4 GB) is
the target of `rewrite_loopback_redis_url`. This separation ensures
sccache LRU-eviction can never OOM the state store; the two identities
must not be conflated.

**IPv6 / non-loopback inputs.** Any host other than `127.0.0.1` or
`localhost` is returned unchanged (already container-routable or
explicitly overridden by the operator). Parse failures return `None`;
callers supply their own fallback.

**Caller-side fence (see `brief_contract.md:127`).** A verifier role
that runs redis-touching tests MUST declare `"AGENTRY_REDIS__URL"` in its
`passthru_env` so the spawner's rewrite fires. Omitting the passthru
entry causes ECONNREFUSE inside the container and makes every Behavior
anchor on an infra path silently vacuous — the failure class behind the
#748 / #680 false-greens.

#### PerRoleRedisEndpointOverride

An escape hatch for roles that MUST reach a redis instance OTHER than the
state redis — without going through the loopback-rewrite path.

`AgentRole.container_redis_url: Option<String>` (added in #1612). When
`Some`, the spawner calls
`orchestrator_runtime::spawner::apply_redis_endpoint_override`, which
injects `AGENTRY_REDIS__URL=<url>` VERBATIM into the container. The url is
NOT rewritten; it must be a container-routable DNS name (e.g.
`redis://agentry-test-redis:6379`), never a loopback address.

**Collision guard.** When `container_redis_url` is `Some`, the spawner's
`apply_passthrough_env` skips any `"AGENTRY_REDIS__URL"` entry in
`passthru_env`, so the container receives exactly one `AGENTRY_REDIS__URL`
value — the override. The two paths are mutually exclusive on that key.

**Test-redis isolation invariant.** `reviewer-mechanical-agentry` points
`container_redis_url` at `redis://agentry-test-redis:6379` so `cargo test`
runs real-infra redis tests against the dedicated isolated
`agentry-test-redis` container (host port 6381, no password, no
persistence) — never the state redis. This is a hard wiring: post-deploy,
reviewer-mechanical ALWAYS receives `AGENTRY_REDIS__URL` via the override
path. The no-skip property is structural, not a runtime check.

**Three-instance redis separation.** State (`agentry-dev-redis`, host 6380,
noeviction, durable) carries brief state + trace streams. sccache
(`agentry-sccache-redis`, host 6382, allkeys-lru) carries Rust build
artifacts. Test (`agentry-test-redis`, host 6381, ephemeral, no
persistence) is the verifier sandbox. All three are distinct; sharing any
two is forbidden.

**Pure testable seam.** `orchestrator_runtime::spawner::role_redis_env_arg`
returns `Option<String>` — `Some("AGENTRY_REDIS__URL=<url>")` when the
override is set, `None` otherwise. Same pattern as `recon_pass_env_arg`.
Tested in `tests/spawner_test.rs`; the `apply_redis_endpoint_override`
call-site is a one-liner over its return value.

#### RaQueryMember

The per-brief deployment that gives the toolchain-free **coder** a working
semantic index. The coder image carries no Rust toolchain (INV-1, #1270), but
`ra-query`'s embedded rust-analyzer needs `cargo metadata` + a sysroot — so the
index cannot live in the coder. Instead the spawner runs `ra-query` as a
**per-brief member container** on a Rust image, on `agentry-net`, and the
coder reaches it over the network as a remote `McpServer` (`registry.md ##
McpServer`, `url` form). RFC `docs/rfc/RFC-ra-query-sidecar-semantic-index.md`
(#1697, 4-lens council-ratified).

**Lifecycle — one RAII guard, not inline steps.** The pub type
`MemberGuard` (`## MemberGuard`) owns the member's lifetime,
mirroring `ContainerHandle` / the `RegistrationGuard` RAII-teardown pattern. The
spawn helper (`spawn_declared_sidecar`, podman-literal resident in the spawner module,
allowlisted by `arch-ban-podman-outside-spawner`) returns the guard:

- **Spawn** before the coder's pass loop: `podman run -d
  --network=agentry-net --name <per-brief-member> --label agentry.brief=<id>
  -v <workspace>:/workspace:ro <rust-image> ra-query mcp --transport http
  --workspace /workspace --bind 0.0.0.0:PORT`. The image is the reviewer Rust
  image (`docker.io/library/rust:1.96`). **No `--rm`** — a container that
  crashes on startup must survive its own exit so the spawner can read its exit
  code and log tail (a `--rm` container self-removes before the readiness loop
  can inspect it, destroying the only evidence of *why* it crashed — #2039).
  Removal is owned by the guard's `Drop` and the reaper's `agentry.brief` sweep,
  never by podman auto-cleanup.
- **Readiness = the `/mcp` endpoint actually answers, probed in two bounded-retry
  facets.** Because the member eager-loads its single `--workspace` at startup,
  a served `/mcp` ⟹ index ready. `podman run -d` returns the instant the container
  is *created*, not when it is serving, so the guard constructor awaits readiness
  across two facets before returning — there is no `Building/Ready/Failed` status
  enum:
    1. **Resolve the host-published port mapping** (`podman port <name> PORT`).
       The daemon is host-resident and cannot resolve the in-network
       `0.0.0.0:PORT`, so it reads the ephemeral `127.0.0.1:<port>` podman bound.
       This facet is **bounded-retry**: between `podman run -d` returning and the
       probe the mapping may not yet be published (a slow start) or the
       container may have already exited (a startup crash/race) — a single-shot
       probe would hard-fail a transient, so it polls until a mapping appears or
       the container is confirmed exited. Because the container is **not** `--rm`,
       a confirmed exit leaves the stopped container in place for the diagnostic
       read below, rather than a vanished one.
    2. **POST an MCP `initialize` to `<addr>/mcp`** and require an HTTP success
       (bounded retry — a cold `rust:1.96` start plus ra-query boot). This facet
       is the **fence**: a bare TCP connect succeeds on any open port and cannot
       tell a served endpoint from a wrong or missing path, so readiness validates
       the EXACT `/mcp` endpoint the coder will use. The path is a single const
       both the injected url and this probe derive from — omitting it (a bare
       `:PORT` url) makes the coder's MCP client POST to `/` ⟹ HTTP 404 ⟹ the
       server never initialises ⟹ the coder silently loses every `ra-query` tool
       and degrades to bare `grep`. The HTTP probe makes a `/mcp` 404 keep the
       member un-ready (a loud failure) instead of false-greening it.
- **Bounded respawn on a pre-readiness crash.** When the container exits before
  `/mcp` is ready (the startup crash that #2039 surfaced — intermittent, host
  memory healthy, peer briefs' members come up fine, so the crash is a
  transient: contention/OOM/podman race, not deterministic), the spawner reads
  and records the dead container's exit code + log tail, removes it (`podman rm
  -f`), and **respawns** — bounded to a small attempt budget with a short
  backoff. A transient crash self-heals; a deterministic one fails fast as it
  does today.
  On the *final* attempt's readiness failure the spawner captures the dead
  container's exit status and log tail — reliably, since the container is not
  `--rm` and survives its exit for the `podman inspect` / `podman logs` read —
  then emits the loud `InfraBlocker` per `#### MemberUnavailable`, carrying that
  diagnostic so a residual deterministic crash is debuggable. Respawn + readiness
  retry harden the contract against transients; they never weaken it to a
  degrade-to-grep.
- **URL injection** is per-brief: the spawner sets the resolved
  `http://<member>:PORT/mcp` on the coder role's remote `McpServer` entry in a
  **per-brief clone** of the role, then renders it through the unchanged
  `materialize_mcp_config`. The canonical role and the materializer signature are
  untouched.
- **Teardown** is the guard's `Drop` (a best-effort blocking
  `std::process` `podman rm -f` — both stops and removes, since the container is
  no longer `--rm`; drop-safe; never `block_on` in `Drop`). The
  reaper's `agentry.brief` label sweep (`#### Post-event-loop teardown`) is the
  timeout/abort backstop only, since the long-running server does not exit with
  the coder.

**Distinct from `#### PerRoleRedisEndpointOverride`.** That override injects an
`--env` flag (`AGENTRY_REDIS__URL`); the member URL is a **JSON-config field**
in the materialized `claude.json`, resolved via the role-clone path above — a
separate mechanism, not the env-injection seam.

**Distinct from `ra_query.md ## RaQueryClient`.** `RaQueryClient` is the local
`Command::new("ra-query")` invocation path used by auditor / reviewer /
precommit consumers, which degrade-open on a missing binary (`ra_query.md
INV-ra_query-degrade-open`). The member is a *different* deployment (the coder's
MCP-over-HTTP), and its unavailability is **loud, not degrade-open** — see the
operational invariant below. Post-member the coder has no local `ra-query`
binary, so `RaQueryClient::is_available()` is always-false *in the coder* — that
is the coder's expected state, not a substrate hiccup, and is orthogonal to the
degrade-open invariants which continue to govern the non-coder consumers
unchanged.

#### MemberUnavailable

- INV-spawner-member-unavailable: **A member that fails its pre-recon
  readiness probe is a loud infra failure, never a silent skip.** When
  `spawn_declared_sidecar`'s readiness probe does not reach a serving port within
  its bound, the spawner emits an `InfraBlocker` (`agent_contract.md ## EventKind
  :: infra_blocker`) and does not start the coder's recon pass — the coder must
  not silently degrade to bare `grep` for a refactor it cannot see the cascade
  of. This routes to operator escalation and is budget-neutral
  (`brief_retry_budget.md INV-InfraBlockerNoBump`). This invariant is **additive
  and orthogonal** to `ra_query.md`'s degrade-open invariants: those govern
  `RaQueryClient` callers (local binary) and are unchanged; this governs the
  spawner-side member deployment.
  [enforced-by: prose-only — the spawner's pre-recon readiness probe emits
  `InfraBlocker` on a non-serving member; behavioural coverage in the member
  spawn slice's integration test; retire-when: never — loud-fail on a guaranteed
  per-brief service is the contract the member exists to provide]
- INV-spawner-member-respawn-then-blocker: **A pre-readiness startup crash is
  retried, not immediately fatal; the `InfraBlocker` fires only after the spawn
  attempt budget is exhausted, and it carries the last attempt's captured exit
  code + log tail.** A member that exits before serving `/mcp` (`--rm` is off,
  so the stopped container survives for the diagnostic read) is respawned up to a
  bounded attempt budget with a short backoff before the loud failure — a
  transient crash (contention / OOM / podman race, #2039) self-heals within the
  budget; a deterministic crash exhausts it and surfaces its captured diagnostic
  in the `InfraBlocker`. This strengthens, never weakens, the loud-fail contract
  above: respawn cannot degrade to grep, and an exhausted budget is still a
  budget-neutral `InfraBlocker`.
  [enforced-by: prose-only — the spawn loop respawns on a pre-readiness exit and
  emits `InfraBlocker` carrying the captured diagnostic once the attempt budget
  is spent; behavioural coverage in the member spawn slice's integration test;
  retire-when: never — bounded respawn + captured diagnostics is the resilience
  contract a per-brief ephemeral service owes its single consumer]

#### ForgeTlsBypass

A TLS-verification toggle injected into every container the spawner launches,
driven SOLELY by the resolved `forge_tls_insecure` bool — sourced from
`ForgeConfig.tls_insecure`, threaded `RoleSpec.forge_tls_insecure` →
`RunAgentCtx.forge_tls_insecure` → the spawn script. The spawner is a
**script**: it applies the resolved bool and holds NO forge identity. *Which*
forge serves a self-signed cert is owned by `ForgeConfig` (`registry.md`/
`config`), never decided by a hostname match in the spawn path —
`orchestrator_runtime::spawner::tls_bypass_env_args(forge_tls_insecure: bool)`
takes a `bool`, not a brief or a forge host.

**Env args emitted** (when `forge_tls_insecure` is true):
- `GIT_SSL_NO_VERIFY=1` — disables TLS certificate validation for git
  operations inside the container.
- `CARGO_NET_GIT_FETCH_WITH_CLI=true` — routes Cargo git fetches through
  the CLI git binary (which respects `GIT_SSL_NO_VERIFY`) rather than
  the embedded libgit2 (which does not). When false, the helper returns an
  empty `Vec` — no injection.

**Why config-driven, not a hostname match (the #506/#588 regression).** The
prior implementation keyed on `brief.payload["forge_host"] == "agency.lab"`.
But the forge_host cascade resolved `cfg.forge.default_host` only into the
runner *bundle*, never back into the bypass's read — so a brief omitting
`forge_host` (the common case, relying on the config default) silently got no
bypass, and its `cargo` failed fetching the self-signed forge's git deps
(`SSL certificate is invalid; class=Ssl (16)`). It also leaked the forge's name
into a generic spawn script. Driving the bypass off the resolved config bool
fixes both: the brief payload is irrelevant to whether the bypass fires, and the
spawn script carries no forge identity. The regression is impossible by
construction — the helper has no forge host to misread.

INV-spawner-forge-name-free: the spawn path MUST NOT match a forge by hostname
literal; the self-signed-cert fact reaches the spawner only as the resolved
`forge_tls_insecure` bool. [enforced-by: `tls_bypass_env_args(bool)` signature
+ the `tls_bypass_is_config_driven_not_brief_driven` peer test; retire-when:
never — a script must hold no domain identity.]

#### PreflightTranscriptsMount

A host-side write-permission probe run before each role container is
spawned for roles that declare a `/transcripts` bind mount.
`orchestrator_runtime::spawner::preflight_transcripts_mount` creates a
uniquely-named sentinel file inside the mount source directory via
`tempfile_in` and immediately drops it on success. The sentinel name
carries a random suffix so concurrent same-source probes from two roles
never collide on a fixed path (see #703 — the cross-role ENOENT race
a shared `.spawner-preflight` name caused).

**What it checks.** Host path existence and write permission. The single
`tempfile_in` call exercises both: `ENOENT` surfaces if the directory is
absent, `EACCES` / `EROFS` if it exists but the calling UID cannot write.
`ENOSPC` is also caught implicitly. Free-space is not measured
separately.

**Abort-on-failure semantics.** Any IO error returns
`Err(Error::Config(...))` carrying explicit operator recovery
instructions (`mkdir -p <source> && sudo chown $USER <source>`). The
spawner treats this as a hard abort — the brief fails fast before a
container is launched. This mirrors the `workspace_mount` fail-fast
pattern and intentionally diverges from the warn-skip `ra-query` mount
check.

**Why abort rather than warn.** `stream_claude` tees every `claude -p`
invocation through the `/transcripts` directory. If the path is not
writable by the rootless-podman container UID, every brief silently exits
2. The failure is invisible until the entire brief has run and the
transcript is absent. Fail-fast surfaces the misconfiguration before it
masks failures across the fleet.

**Recovery path.** On the host: `mkdir -p <source> && sudo chown $USER
<source>`. After the fix, a normal re-dispatch clears the error — no
daemon restart required.

## MemberGuard

The RAII handle that owns a per-brief declared member container's lifetime.
Returned by `spawn_declared_sidecar` in `orchestrator_runtime::spawner`; held
(one per declared member member) as a local binding in
`LocalPodmanExecutor::dispatch` spanning the coder's pass loop. Its `Drop` does
a best-effort blocking `std::process` `podman rm -f` of the named container —
stop-and-remove in one step, since the container is no longer `--rm` and a bare
`podman kill` would leave it stopped-but-present; drop-safe by construction
(never `block_on` from `Drop`); the reaper's `agentry.brief` label sweep is the
timeout/abort backstop.

Construction (in `spawn_declared_sidecar`) spawns the member on `agentry-net`
from the `podman run` argv the **podman adapter** realises from the declared
member `ContainerSpec` (`provisioning_podman::container_run_args`, behind the
`Executor` port — the `declared ContainerSpec → podman` translation is the
adapter's, never the daemon core's), then **awaits the member's declared
`ContainerProbe`** (the
`Http{/mcp}` probe — a served `/mcp` ⟹ the eager-loaded single workspace index is
ready) before returning `Ok`. The daemon is host-resident and cannot resolve
`agentry-net` container names, so the readiness probe connects to a
**host-published ephemeral port** (`-p 127.0.0.1::PORT` — podman's empty-host-port
form; a literal `0` is rejected and the container never starts, resolved via
`podman port`) while the coder reaches the member by container name. A readiness
failure surfaces to the caller as an `InfraBlocker` per `#### MemberUnavailable` —
the guard owns teardown the moment the container is running, so an aborted probe
kills the member rather than leaking it.

Trigger: the role **declares** a member member (`registry.md ## AgentRole`,
`members`) — existence is declared, not inferred. The render seam
(`provisioning.md ## ContainerSpec`) substitutes the declared members into the
per-brief `Batch`; `LocalPodmanExecutor::reconcile_declared_sidecars` spawns each
and points the coder's url-form `McpServer` at the member's deterministic address
(`point_remote_mcp_at`) — no `role_has_remote_mcp` inference, no
`inject_sidecar_url` placeholder rewrite, no host-mounted binary. ACTIVE: the
`coder-claude-agentry` seed declares a ra-query member member running the baked
`agentry-ra-query` image (`provisioning.md ## ImageManifest`), so every coder brief
spawns it. Roles with no declared member spawn none.

Bounded-context owner: `## PodmanSpawner` (container lifecycle). It is
**distinct from** `## ContainerHandle` (the coder's own registry-tracked handle
— the 1:1 `BriefId→ContainerHandle` registry has no slot for the member, which
is why the guard is held locally) and from `ra_query.md ## RaQueryClient` (the
local-binary invocation path; the member is the remote MCP-over-HTTP
deployment).

## ContainerTeardownUrgency

How aggressively `teardown_container` stops a per-brief member container.
`Immediate` issues a direct kill — the watchdog's forced termination, where
the container is already past saving. `Graceful` attempts a bounded stop first
and falls back to a kill — the operator-driven CLI abort path, which gives an
in-flight role a moment to exit cleanly before the kill lands. Both are
best-effort (`INV-spawner-kill-best-effort`): a missing or already-gone
container is tolerated and logged, never surfaced as an error. The two
consumers — the watchdog (forced) and `cli_abort` (graceful) — live in
`orchestrator-runtime` and reach the teardown across the `execution-podman`
crate boundary, which is why the urgency enum is part of the adapter's public
surface.

## LocalPodmanExecutor

The Execution context's one rootless-Podman adapter, implementing the
`Executor` port (RFC #722; widened per `RFC-orchestration-substrate §10`).
It homes in the **`execution-podman`** crate — the per-brief Execution
realisation below the `Executor` port, folding the spawner tree
(`## PodmanSpawner` and the realisation it drives) plus the per-brief
operational surface (`## RunningCheck` / `check_container_running`, the reap
and abort-all) out of `orchestrator-runtime` and `provisioning-podman` into
one coherent adapter (RFC-orchestration-substrate §10 D-1; the §722-S3
keystone). It realises BOTH the four lifecycle methods and the three
operational verbs (`observe` / `signal` with `Retire` / `list_runs`), the
operational verbs off one shared private `podman ps` helper. Owns its own
Redis connection manager so the port surface carries no connection. Selected
at the daemon composition root from `provisioning.md ## SubstrateClass`; held
as `Arc<dyn Executor>` everywhere else, so only the composition root names
`execution-podman`.

## Error

The runtime's error type. Covers spawn failures, Redis IO failures, permit
signature failures, serialization failures, and configuration errors.
Surfaced at the daemon boundary; never crosses into the container.

## Result

The runtime's `Result` alias bound to `Error`. Used as the return type of
every fallible function inside `orchestrator-runtime`.

_marker: 2026-04-25-poc_
