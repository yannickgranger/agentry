# Execution

The bounded context that owns *running work*. The daemon reads briefs off
the queue, resolves their team topology, mints and signs permits, dispatches
each role through a `Spawner`, accumulates messages between roles, and
records outcomes. Execution is the customer of `briefing` + `registry` +
`permits`; it is the supplier of `outcome`. When the team's terminal role is
a ci-watcher (as in `agentry-self-host-v0`), the daemon keeps the workspace
alive through the ci-watcher run — though ci-watcher itself does not bind
the workspace, the shipper's preceding push may still be referenced by the
running ci-watcher process. Workspace teardown happens only after the
terminal role's verdict lands.

## AgentStartup

The JSON bundle written to the spawned container's stdin: brief, role,
permit, team context. Published Language between `execution` and the agent's
entrypoint script.

## BriefWorkspace

The per-brief host scratch directory. Allocated by the daemon on the first
role in the team that declares a `WorkspaceMount`, shared across all
subsequent roles in the same brief, torn down on `shipped` /
`review-blocked*` verdicts and retained on every other terminal state for
audit. Gives roles a place to clone, edit, and commit that survives across
role boundaries.

## TerminationDisposition

Two-state verdict-driven disposition for a brief workspace at termination:
`TearDown` (the brief shipped, or its diff lives in a forge PR via a
`review-blocked*` verdict) or `Preserve` (every other failure or unknown
verdict — workspace is kept on disk for forensics until an operator GCs it).
The pure `disposition_for(verdict_str)` function maps the verdict string to
a disposition; the daemon routes through `destroy_with_disposition` so the
two paths share one source of truth.

## WorkspaceEntry

One filesystem record produced by the `agentry-workspace` triage CLI when
walking the briefs root: brief id, host path, age, disk-usage byte count,
and an optional worktree branch hint. Operator-facing data only — the
runtime daemon does not consume it.

## GcTarget

One entry returned by a `gc_run` pass: a `WorkspaceEntry` plus a `removed`
flag indicating whether the dir was actually deleted (always false in
`--dry-run` mode). Lets the CLI report what was reclaimed in a single
structured pass.

When the brief's project (or payload) names a `repo_url` + `base_branch`,
the daemon allocates the workspace as a **git worktree** off a shared
bare clone at `<root>/.clones/<org>/<repo>/`, checked out on branch
`auto/<brief_id>`. Subsequent briefs against the same repo reuse the bare
clone, fetching only what is new. The worktree is removed on team-level
`Shipped`; the bare clone survives.

When no repo is named (probe roles: echo, naughty, speaker, etc.), the
workspace falls back to a plain empty scratch dir — preserving the legacy
semantics for teams that don't need git.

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

The team's `message_graph` defines both message routing AND the execution
DAG. Roles with no inbound edges fire first; roles with multiple inbound
edges fire when ALL their upstreams have shipped (the join). Sibling roles
with identical upstream sets run concurrently via `tokio::join!`. The
daemon's sequential iteration is gone; rework still rewinds to the single
upstream named by `team.incoming(role).first()`, but the downstream
sub-DAG re-enters the pending state on rework and re-fires when upstream
ships again. Concurrent roles share the brief workspace as readers; the
DAG must be authored so that at most one parallel role mutates the
workspace at a time.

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

## Spawner

The abstract container-lifecycle trait. One method: take a `RunAgentCtx`
bundle and a Redis connection; run the agent to completion; return an
outcome. Substrate-specific implementations specialise this.

## RunAgentCtx

Borrowed bundle of inputs to `Spawner::run_agent` — brief, role, permit,
verifying key, team context, optional brief workspace, optional resolved
`Profile` (slice I/2c — the `.agentry/profile.toml` for the brief's
`target_repo`), and optional default forge host (substrate gap #588
fence: when the brief omits `forge_host`, the spawner writes
`cfg.forge.default_host` into the startup bundle so every role-runner
observes one resolved value). Keeps the trait method signature narrow
(two arguments) regardless of how many inputs the implementation needs
to see.

## PodmanSpawner

The concrete spawner backed by rootless Podman. Assembles the `podman run`
command (env passthrough, bind mounts, inline script bootstrap), pipes the
startup bundle to stdin, reads NDJSON events from stdout, enforces the
permit's `ToolAllowlist` and `PermitScope` on every `ToolCall` event,
accumulates the outbox, builds a verdict. When a role declares
`exitpoint_script`, the `PodmanSpawner` bootstrap chains it after the
entrypoint: `bash -c $AGENTRY_SCRIPT && exec bash -c $AGENTRY_EXITPOINT`.
The entrypoint's early-error paths short-circuit via `exit 0` after
emitting `done`; the exitpoint runs regardless (its output is safely
discarded post-terminal) unless the entrypoint exits non-zero. This
gives every role a substrate-agnostic place for post-worker gates
without forking the script surface.

Spawned containers are named `agentry-{agent_id}` (via the
`PodmanSpawner::container_name` helper) and carry three labels written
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

#### Operational invariants (not enforced by graph-specs)

These are prose-only contracts the spawner substrate must uphold —
graph-specs validates concept-to-type equivalence, not call-graph or
literal-shape invariants. Each bullet names the contract, why it
exists, and where it currently leaks (when applicable).

- **Canonical container name `agentry-{agent_id}`.** Every production
  container is named via `PodmanSpawner::container_name`
  (`crates/orchestrator-runtime/src/spawner.rs:122`). The helper is
  the single source of truth for the prefix and shape.
  **WHY:** if the prefix or shape ever changed (e.g., to add a forge
  discriminator), every consumer must observe the change atomically —
  the reaper's `podman kill {name}`, the probe's
  `podman ps --filter name={name}`, the abort path's stop-then-kill.
  Inline reconstruction at multiple callsites would drift silently.
  **Drift surfaced 2026-05-19:** `cli_abort.rs:195`,
  `daemon_resume.rs:363`, `watchdog.rs:454` currently reconstruct the
  format inline because `container_name` is private. Cleanup (make
  helper `pub`, route the three callsites through it) plus the
  `arch-ban-inline-container-name.cypher` fence rule are scoped to
  follow-up PRs per the invariant-harvest methodology used in
  #660 / #661 / #664.

- **Canonical container labels.** Every production container carries
  three labels written at spawn-time
  (`crates/orchestrator-runtime/src/spawner.rs:314-319`):
  `agentry.brief={brief_id}`, `agentry.role={role_name}`,
  `agentry.agent={agent_id}`. The reaper filters by `agentry.brief`
  to locate a brief's containers; the dashboard's CLI inspection
  paths (`bin/orchestrator.rs:193`) and the `reaper_redis` filter-
  side construction (`reaper_redis.rs:229`) use the same label
  vocabulary.
  **WHY:** the label is the only structural anchor that survives a
  daemon crash before a `:state_log` entry lands — the container
  exists and is labelled even if Redis never saw the transition.
  Losing the label would orphan the container without a recovery
  path.

- **Best-effort kill semantics.** A missing container on kill is NOT
  a failure; stop-then-kill is the operator-friendly pattern; errors
  are logged at warn and never abort the caller (see
  `cli_abort.rs:211-245` and the reaper's invocations via
  `runtime_registry::kill`).
  **WHY:** the kill paths are best-effort cleanup, not correctness-
  critical writes. Bubbling a "container already gone" error would
  convert an intended no-op into a brief failure. The FSM's
  universal-aborts arm handles the resulting `BudgetExhausted` event
  independently.

- **Non-blocking liveness probe.**
  `daemon_resume::container_alive(agent_id)`
  (`crates/orchestrator-runtime/src/daemon_resume.rs:362-…`) MUST
  NOT block the daemon event loop. Bounded by the `podman ps`
  round-trip (typically <100ms); never `podman wait` or any other
  blocking primitive.
  **WHY:** `daemon_resume` runs once per boot scan over every
  `agentry:brief:*:state` key; a blocking probe over a populated
  production Redis would stall startup. SCAN-based iteration over
  the state-key namespace is paired with non-blocking probes per
  record.

- **Spawn → label/name binding is atomic.** Every spawned container
  carries BOTH the agent_id-derived name AND the brief-id-derived
  label as part of the SAME `podman run` invocation. There is no
  "create then label" two-step.
  **WHY:** if the spawn succeeded but labelling failed
  (hypothetical two-step path), the reaper could not locate the
  container by brief, leaving it to leak until the wall-clock
  timeout fired without a kill target. The single-invocation
  binding closes this hole structurally.

- **Cleanup independence from FSM state.** The container kill path
  (reaper, `cli_abort`) does NOT consult the brief's FSM state before
  killing; it acts on the label filter alone. The FSM observes the
  kill via the resulting `BudgetExhausted` or agent-side terminal
  event, NOT via a synchronous callback from the spawner.
  **WHY:** decoupling lets the reaper run on its own 30s cadence
  without taking a write lock on the brief's state key. The FSM
  remains the sole authority over state transitions; the spawner is
  the substrate the FSM observes through events.

- **Network membership.** Every spawned container joins `agentry-net`
  (`crates/orchestrator-runtime/src/spawner.rs:311`). The network is
  created out-of-band via `just agentry-net-up`; spawn fails loudly
  if it doesn't exist.
  **WHY:** roles need to reach the sccache Redis and future
  per-brief services by container name; the shared network is the
  substrate. Failing loudly on a missing network beats silently
  spawning isolated containers that can't reach dependencies.

#### Fence-rule roadmap (out of scope for this PR)

These invariants are prose-only today. Follow-up cypher rules to
land, one per PR, per the invariant-harvest methodology (#660 /
#661 / #664):

- `arch-ban-inline-container-name.cypher` — ban
  `format!("agentry-{...}")` outside `PodmanSpawner::container_name`.
  Requires the helper to be made `pub` first so external callers can
  delegate (`cli_abort`, `daemon_resume`, `watchdog`).
- `arch-ban-inline-brief-label.cypher` — ban
  `format!("agentry.brief={...}")` outside `PodmanSpawner::run_agent`;
  the reaper's filter-side construction
  (`reaper_redis.rs:229`) is the documented exception.
- `arch-ban-podman-outside-spawner.cypher` — ban
  `tokio::process::Command::new("podman")` outside the spawner
  module's call-graph (`cli_abort` + the reaper are the documented
  exceptions; arbitrary modules invoking podman directly are not).

## Error

The runtime's error type. Covers spawn failures, Redis IO failures, permit
signature failures, serialization failures, and configuration errors.
Surfaced at the daemon boundary; never crosses into the container.

## Result

The runtime's `Result` alias bound to `Error`. Used as the return type of
every fallible function inside `orchestrator-runtime`.

_marker: 2026-04-25-poc_
