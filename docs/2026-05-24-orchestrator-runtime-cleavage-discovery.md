# orchestrator-runtime cleavage discovery — 2026-05-24

> Discovery artifact, facts only. Maps the current state of the
> `orchestrator-runtime` crate after EPIC #968 Phases 1-4 drained
> (god-fn splits in `daemon::run`, `daemon::handle_brief`,
> `spawner::run_agent`, `seed::seed_m0` complete). Authored before
> Phase 5 (architectural crate-carving council) so the council
> deliberates on the current state, not the pre-EPIC state.
>
> Discovery rules per `docs/captain-doctrine.md`: present tense only,
> no prescriptions, no "should". The candidate-cleavage section at the
> end lists groupings that emerge from the call-graph + infra-touchpoint
> data; the council decides whether and how to act on them.

## Crate inventory

`crates/orchestrator-runtime/` contains 35 `.rs` files under `src/` plus
4 binaries under `src/bin/`. Library `lib.rs` declares every module
`pub mod` (no internal-only modules). The crate totals ~15 446 LOC.

The 4 binaries:

| Binary | Source file | Internal-module imports |
|---|---|---|
| `orchestratord` | `src/bin/orchestratord.rs` | `dream_listener`, `fleet_idle_tracker`, `lifecycle_ports`, `lifecycle_redis`, `meta_captain_dispatcher`, `permit`, `redis_io`, `routine_tick_scheduler` |
| `captain` | `src/bin/captain.rs` | `captain_freshness`, `captain_ground`, `captain_new_spec`, `daemon`, `intake_validation`, `materialization`, `memory_init` |
| `agentry-workspace` | `src/bin/agentry-workspace.rs` | `workspace` only |
| `orchestrator` | `src/bin/orchestrator.rs` | (no `orchestrator_runtime::` imports — uses `orchestrator_infra` directly) |

## Size distribution

The five largest files account for ~305 KB out of ~600 KB total source
under `src/`:

| File | Size | LOC |
|---|---|---|
| `daemon.rs` | 133 KB | 3037 |
| `spawner.rs` | 65 KB | 1658 |
| `watchdog.rs` | 42 KB | 1131 |
| `workspace.rs` | 33 KB | 909 |
| `lifecycle_driver.rs` | 32 KB | (large) |
| `seed.rs` | 24 KB | 547 |

## God-fn shrinkage (post-EPIC #968)

The 4 god fns named in EPIC #968 have these post-extraction sizes
versus their EPIC-body baseline:

| Function | Pre-EPIC LOC | Post-EPIC LOC | Reduction |
|---|---|---|---|
| `PodmanSpawner::run_agent` body | 570 | 137 | -76% |
| `daemon::handle_brief` | 673 | 330 | -51% |
| `daemon::run` | 650 | 182 | -72% |
| `seed::seed_m0` | 325 | 120 | -63% |
| **Total** | **~2218** | **~769** | **-65%** |

The reduction is structural — the lifted blocks live as
`pub(crate)` sibling fns (testable in isolation) or file-private
helpers; behaviour is byte-preserving.

## Functional module groupings

Groupings are identified by name + file content + call-graph
position. Each module lists its file size, internal-module
dependencies, and external infra touchpoints.

### Group A — Daemon orchestration

| Module | LOC | Internal deps | External infra |
|---|---|---|---|
| `daemon` | 3037 | `intake_validation` | `redis_io`, `redis` |
| `daemon_resume` | (large) | `lifecycle_ports`, `spawner` | `redis_io`, `redis`, `tokio::process` |
| `intake_validation` | — | `anchor_resolver` | `redis` |
| `materialization` | — | `intake_validation` | (none cited) |
| `submit_shape_check` | — | (none) | (none) |

### Group B — Spawner / container execution

| Module | LOC | Internal deps | External infra |
|---|---|---|---|
| `spawner` | 1658 | (none — leaf) | `runtime_registry`, `redis`, `tokio::process` |
| `executor` | — | (none) | (none cited) |
| `executor/` (subdir) | — | (varies) | (varies) |
| `permit` | — | (none) | (none) |
| `role_dir_loader` | — | (none) | `redis` |

### Group C — Lifecycle / FSM

| Module | LOC | Internal deps | External infra |
|---|---|---|---|
| `lifecycle_driver` | (large) | `lifecycle_ports`, `redis_io`, `workspace` | `redis` |
| `lifecycle_ports` | — | (none — port traits only) | (none) |
| `lifecycle_redis` | — | `lifecycle_ports` | `redis_io`, `redis` |
| `projector` | — | `state` | `redis_io`, `redis` |

### Group D — Reaper / Watchdog

| Module | LOC | Internal deps | External infra |
|---|---|---|---|
| `reaper_ports` | — | `lifecycle_ports` | (none) |
| `reaper_redis` | — | `lifecycle_ports`, `reaper_ports` | `redis`, `tokio::process` |
| `watchdog` | 1131 | `spawner`, `state` | `config`, `redis_io`, `redis`, `reqwest`, `tokio::process` |
| `fleet_idle_tracker` | — | (none) | `redis` |
| `routine_tick_scheduler` | — | (none) | `redis` |

### Group E — State / Workspace

| Module | LOC | Internal deps | External infra |
|---|---|---|---|
| `state` | — | (none) | `rusqlite` |
| `workspace` | 909 | (none — leaf) | `tokio::process` |
| `delivery` | — | (none) | `redis` |

### Group F — Captain CLI surface

| Module | LOC | Internal deps | External infra |
|---|---|---|---|
| `captain_freshness` | — | `materialization` | `reqwest` |
| `captain_ground` | — | (none) | (none) |
| `captain_new_spec` | — | (none) | (none) |
| `cli_abort` | — | `spawner`, `workspace` | `redis`, `tokio::process` |
| `cli_agents` | — | `state` | `redis_io`, `redis` |
| `cli_decide` | — | (none) | `redis` |
| `cli_roles` | — | (none) | `redis` |
| `cli_teams` | — | `team_validator` | `redis` |

### Group G — Auth / Seed / Validation

| Module | LOC | Internal deps | External infra |
|---|---|---|---|
| `auth_probe` | — | (none) | `redis`, `tokio::process` |
| `seed` | 547 | (none) | `redis` |
| `team_validator` | — | (none) | (none) |

### Group H — Memory / Dreaming

| Module | LOC | Internal deps | External infra |
|---|---|---|---|
| `memory_init` | — | (none) | (none) |
| `dream_listener` | — | (none) | `redis_io`, `redis` |
| `meta_captain_dispatcher` | — | (none) | `redis_io`, `redis` |

### Group I — Resolver

| Module | LOC | Internal deps | External infra |
|---|---|---|---|
| `anchor_resolver` | — | (none — leaf) | (none) |

## Call-frequency hubs

`grep -hoE 'crate::[a-z_]+' src/**/*.rs` counts (most-imported modules):

| Rank | Module | Reference count |
|---|---|---|
| 1 | `materialization` | 13 |
| 2 | `lifecycle_ports` | 11 |
| 3 | `workspace` | 6 |
| 4 | `daemon` | 5 |
| 5 | `state` | 3 |
| 5 | `spawner` | 3 |
| 5 | `lifecycle_driver` | 3 |
| 5 | `cli_decide` | 3 |
| 9 | `watchdog` | 2 |
| 9 | `team_validator` | 2 |
| 9 | `redis_io` | 2 |
| 9 | `reaper_ports` | 2 |
| 9 | `lifecycle_redis` | 2 |
| 9 | `intake_validation` | 2 |
| 9 | `anchor_resolver` | 2 |

## Test-surface consumption

`crates/orchestrator-runtime/tests/*.rs` references per module
(top consumed):

| Rank | Module | Test-file references |
|---|---|---|
| 1 | `lifecycle_ports` | 15 |
| 2 | `redis_io` (re-exported from infra) | 13 |
| 3 | `workspace` | 11 |
| 3 | `lifecycle_driver` | 11 |
| 5 | `daemon` | 10 |
| 6 | `reaper_ports` | 8 |
| 7 | `spawner` | 6 |
| 7 | `reaper_redis` | 6 |
| 9 | `materialization` | 5 |

## Modules with NO internal dependencies (leaf)

Modules whose source contains zero `use crate::X` references where
`X` is a sibling module (they may still depend on
`orchestrator-infra`, `orchestrator-types`, and external crates):

`anchor_resolver`, `auth_probe`, `captain_ground`, `captain_new_spec`,
`cli_agents` (only `state`), `cli_decide`, `cli_roles`, `delivery`,
`dream_listener`, `executor`, `fleet_idle_tracker`, `lifecycle_ports`,
`memory_init`, `meta_captain_dispatcher`, `permit`, `role_dir_loader`,
`routine_tick_scheduler`, `seed`, `spawner`, `state`, `submit_shape_check`,
`team_validator`, `workspace`.

## Modules touching `tokio::process` (podman exec surface)

`auth_probe`, `cli_abort`, `daemon_resume`, `reaper_redis`, `spawner`,
`watchdog`, `workspace`.

## Modules touching `reqwest` (HTTP surface)

`captain_freshness`, `watchdog`.

## Modules touching `rusqlite` (sqlite surface)

`state`.

## Bounded-context spec ownership (specs/concepts/)

Per `specs/concepts/`, the following spec files name modules in this
crate as their `## <Concept>` H2 owners:

| Spec file | Owns the concept for |
|---|---|
| `spawner.md` | `PodmanSpawner`, `AgentStartup`, `RunAgentCtx`, `AgentOutcome`, `Executor`, `LocalPodmanExecutor` |
| `brief_lifecycle.md` | Lifecycle FSM vocabulary (`BriefState`, `BriefEvent`, `Verdict`) |
| `brief_state_stream.md` | The `agentry:verdicts` stream contract |
| `intake_validation.md` | Intake gate chain |
| `configuration.md` | `Config`-derived seeding values |
| `validation.md` | Team validation |
| `anchor_resolver.md` | `AssertionAnchor` resolution |
| `brief_workspace.md` | `BriefWorkspace` |
| `build_provenance.md` | Container SHA freshness |
| `runtime_registry.md` | Container registration (in `orchestrator-infra`) |

(Other spec files in `specs/concepts/` describe concepts owned by
sibling crates — `orchestrator-types`, `orchestrator-infra`,
`agentry-role-runtime`, `coder-precommit`, `quality-fast`, etc.)

## Pub-surface additions from EPIC #968 §1 §2

Phases 1-3 introduced these new `pub(crate)` items (peer-test access):

In `daemon.rs`:
- `struct DaemonContext`
- `async fn boot`
- `async fn fan_out_runs<E: Executor + ?Sized>`
- `async fn validate_intake`
- `async fn setup_brief`
- `struct BriefSetup`
- `async fn compute_ready`
- `async fn materialize_for_brief`
- `async fn acquire_project_permit`
- `async fn prepare_runs`
- `struct RoleRun`
- `enum OutcomeProcessing` (+ `async fn process_outcomes`)
- `enum ReworkOutcome` (+ `async fn dispatch_reworks`)
- `struct DispatchContext` (+ `async fn dispatch_brief`)

In `spawner.rs`:
- `async fn finalize`
- `async fn spawn_and_feed`
- `async fn preflight`
- `async fn announce_spawn`
- File-private: `async fn build_run_command` + 9 `apply_*` helpers
- File-private: `async fn pump_events` + `struct EventLoopOutcome`

In `intake_validation.rs`:
- `enum IntakeOutcome`
- `async fn validate_intake`

All `pub(crate)` items remain inside `orchestrator-runtime`. No new
`pub` items crossed the crate boundary; `specs/concepts/spawner.md ##
PodmanSpawner` continues to own the public surface for the spawner
side, and `handle_brief` / `run` keep their original `pub` signatures.

## Candidate cleavage groupings (council input)

The following groupings emerge from the data above. The discovery
records them as facts about the call-graph; the council decides what
(if anything) to act on.

**Cluster A — daemon orchestration.** Modules with `daemon` as
upstream caller: `daemon`, `daemon_resume`, `intake_validation`,
`materialization`, `submit_shape_check`, `team_validator`.
Touches: `redis`, `tokio::process` (via `daemon_resume`).
Hub-imported: `materialization` (13), `daemon` (5).

**Cluster B — spawner / executor.** Modules executing role
containers: `spawner`, `executor`, `executor/` subdir, `permit`,
`role_dir_loader`. Touches: `runtime_registry`, `redis`,
`tokio::process`. Leaf-only in `use crate::X` terms (no sibling
imports), making this cluster's *outgoing* coupling the lightest in
the crate; *incoming* coupling concentrates at `spawner` (3 refs).

**Cluster C — lifecycle FSM.** Modules implementing the
brief-lifecycle FSM + its persistence: `lifecycle_driver`,
`lifecycle_ports`, `lifecycle_redis`, `projector`. Hub-imported:
`lifecycle_ports` (11 internal refs, 15 test refs).

**Cluster D — reaper / watchdog.** Background reapers and watchdogs:
`reaper_ports`, `reaper_redis`, `watchdog`, `fleet_idle_tracker`,
`routine_tick_scheduler`. Touches: `redis`, `reqwest`,
`tokio::process` (via `watchdog`).

**Cluster E — captain CLI.** Captain binary surface:
`captain_freshness`, `captain_ground`, `captain_new_spec`, `cli_*`.
Crosses into Cluster A (`captain_freshness` depends on
`materialization`; `cli_abort` depends on `spawner` + `workspace`;
`cli_agents` depends on `state`; `cli_teams` depends on
`team_validator`).

**Cluster F — workspace + state.** `workspace`, `state`, `delivery`.
Touches: `tokio::process`, `rusqlite`. Leaf-only in `use crate::X`
terms. `workspace` is hub-imported (6 internal refs, 11 test refs).

**Cluster G — auth / seed.** `auth_probe`, `seed`. Touches: `redis`,
`tokio::process` (via `auth_probe`).

**Cluster H — dreaming / memory.** `dream_listener`,
`meta_captain_dispatcher`, `memory_init`. Touches: `redis_io`,
`redis`.

**Cluster I — resolver.** `anchor_resolver` alone (no internal deps
into it from sibling clusters except `intake_validation`; itself
imports nothing). Leaf.

## Cross-cluster edges

The edges that any carve would have to either preserve as inter-crate
dependencies or refactor:

- `cli_abort` → `spawner` + `workspace` (E → B + F)
- `cli_agents` → `state` (E → F)
- `cli_teams` → `team_validator` (E → G)
- `captain_freshness` → `materialization` (E → A)
- `daemon` → `intake_validation` (A internal)
- `daemon_resume` → `lifecycle_ports` + `spawner` (A → C + B)
- `intake_validation` → `anchor_resolver` (A → I)
- `materialization` → `intake_validation` (A internal)
- `lifecycle_driver` → `lifecycle_ports` + `redis_io` + `workspace` (C → C + ext + F)
- `lifecycle_redis` → `lifecycle_ports` (C internal)
- `projector` → `state` (C → F)
- `reaper_ports` → `lifecycle_ports` (D → C)
- `reaper_redis` → `lifecycle_ports` + `reaper_ports` (D → C + D)
- `watchdog` → `spawner` + `state` (D → B + F)

## Bin → cluster mapping

- `orchestratord` consumes: H (dream_listener, meta_captain_dispatcher),
  D (fleet_idle_tracker, routine_tick_scheduler), C (lifecycle_ports,
  lifecycle_redis), B (permit), plus `redis_io`.
- `captain` consumes: E (captain_*), A (daemon, intake_validation,
  materialization), H (memory_init).
- `agentry-workspace` consumes: F (workspace) only.
- `orchestrator` consumes: 0 internal modules — `orchestrator-infra`
  directly.

## Compilation-cost data points

`cargo build -p orchestrator-runtime` recompiles every consumer of
this crate on any edit to any `pub mod`. Downstream consumers in the
workspace (via `Cargo.toml`): `quality-fast`, `agentry-role-runtime`,
`validators`, `coder-precommit`, `trace-query`, plus tests in
`crates/orchestrator-runtime/tests/`.

## Source files

This discovery's underlying queries:

- `ls crates/orchestrator-runtime/src/` (module inventory)
- `cat crates/orchestrator-runtime/Cargo.toml` (binary list, deps)
- `grep -hoE 'crate::[a-z_]+' src/*.rs` (internal-import counts)
- `grep -hoE 'orchestrator_runtime::[a-z_]+' tests/*.rs` (test-surface counts)
- `grep -oE 'orchestrator_infra::|tokio::process|redis::|reqwest::|rusqlite::' src/*.rs` (infra-touchpoint matrix)
- `wc -l src/*.rs` (LOC per module)
- `ls -la src/*.rs` (file sizes)
