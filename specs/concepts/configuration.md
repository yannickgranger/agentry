# Configuration

The adapter context that owns *typed configuration*. Values come from code
defaults, then `~/.config/agentry/agentry.toml`, then environment variables
prefixed `AGENTRY_` with `__` section delimiters. Load order is
later-overrides-earlier. This context produces configuration values for
every other context; it consumes none.

The AGENTRY_-prefixed environment-variable system has four
architecturally-distinct layers, each with a clear ownership boundary.
The broad fence `.cfdb/queries/arch-ban-agentry-env-outside-config.cypher`
enforces the boundaries at PR time.

**Layer 1 — Typed Config (canonical source-of-truth).** Location:
`orchestrator-infra/src/config.rs`. Loaded once at binary startup via
figment: defaults -> `~/.config/agentry/agentry.toml` -> env vars
(`AGENTRY_` prefix, `__` section delimiter). Held immutably for the
process lifetime. The only place AGENTRY_-prefixed env reads are
permitted as the structured-config loader.

**Layer 2 — Env-prep bridge (subprocess boundary).** Location:
`orchestrator-runtime/src/captain_dispatch_env.rs`. `captain dispatch`
shells out to `orchestrator submit`; the subprocess inherits env. This
helper probes canonical disk locations for unset secrets and sets env
so the subprocess's `Config::load` can resolve them. The only legit
`env::set_var` in production. Architectural smell — slated for
elimination via a figment `DiskProbe` provider.

**Layer 3 — Spawner injection (container boundary).** Location:
`orchestrator-runtime/src/spawner.rs`. The daemon spawns runner
containers via `podman run`; config-derived values are injected as
`--env KEY=VALUE` arguments from `RunAgentCtx` fields populated by the
daemon from `cfg.*`. Pattern: `RoleSpec` field -> `RunAgentCtx` field
-> `--env` arg. Precedents: `default_forge_host`, `default_cluster_window_seconds`.

**Layer 4 — Runner consumption (container interior).** Location:
`agentry-role-runtime` crate. Runners read env at container boundary;
they do NOT load `Config` (would be a layering inversion). The
env-reading is intrinsic to the runner execution model.

**Out-of-bucket boundaries** (also exempted by the fence): the
`coder-precommit` crate is a separate workspace member with its own env
conventions (provider API keys, brief envelope metadata; reviewed
independently); and `orchestrator-types/src/build_provenance.rs` reads
`AGENTRY_GIT_SHA` and `AGENTRY_BUILD_TS` via `option_env!` at compile
time (buildtime metadata baked in by the canonical redeploy recipe
`just redeploy`, NOT runtime config).

#### Operational invariants

- INV-configuration-load-once-immutable: **Config is loaded once at binary startup, held immutably for the process lifetime.** Every binary that needs config calls `Config::load` exactly once in `main` (via figment: defaults → `~/.config/agentry/agentry.toml` → `AGENTRY_*` env). No production code path mutates the held `Config` value; the orchestrator threads `&Config` (immutable borrow) through every consumer. Reloading requires a binary restart, which is the canonical redeploy path (`just redeploy`).
  [prose-only: load-once is a runtime convention in `Config::load` (`crates/orchestrator-infra/src/config.rs`); behavioural coverage in the daemon startup integration tests; retire-when: tier0-config-immutable-newtype-lands — a Rust refactor wrapping `Config` in a `pub struct LoadedConfig(Arc<Config>)` whose only constructor is `Config::load` makes the invariant structurally unrepresentable]

- INV-configuration-env-read-locality: **AGENTRY_-prefixed env reads only happen in Layer 1.** All `std::env::var("AGENTRY_*")` and `std::env::var_os("AGENTRY_*")` calls live in `crates/orchestrator-infra/src/config.rs`. Other crates that need configured values consume them through the loaded `Config`, not by re-reading env. The cypher rule blocks any new offender at PR time.
  [enforced-by: cfdb rule (.cfdb/queries/arch-ban-agentry-env-outside-config.cypher); retire-when: never — this is the permanent canonical fence]

- INV-configuration-captain-dispatch-env-bridge: **`captain_dispatch_env.rs` is the sole production exception that performs `env::set_var`.** The `captain dispatch` subcommand shells out to `orchestrator submit`; this helper probes canonical disk locations for unset secrets and exports them so the subprocess's `Config::load` can resolve them. No other production crate calls `env::set_var`. The exception is architectural smell — slated for elimination via a figment `DiskProbe` provider.
  [prose-only: control-flow presence in `crates/orchestrator-runtime/src/captain_dispatch_env.rs`; retire-when: figment-disk-probe-provider-lands — when figment-based disk probing replaces the env-set bridge, this invariant retires structurally]

- INV-configuration-runner-no-config-load: **Runner binaries (agentry-role-runtime crate) do NOT call `Config::load`.** Runners read env at the container boundary directly (Layer 4). Loading `Config` inside a runner would be a layering inversion — runners run inside containers that the daemon spawned, and the daemon already injected the relevant config-derived values as `--env KEY=VALUE` args via Layer 3 (`spawner.rs`). The runner consumes those env vars by name, not via a structured loader.
  [prose-only: convention enforced by the spawner→runner injection pattern (Layer 3 -> Layer 4); behavioural coverage in spawn-and-feed integration tests; retire-when: arch-ban-config-load-outside-orchestrator-crates — when a cypher rule can detect `Config::load` call sites by crate ownership, promote to a permanent fence]

## Config

The root configuration record: Redis, dashboard, signing, webhook, forge,
sccache, materialization, dreaming, watchdog, seed, state, workspace,
max_concurrent_briefs, meili, substrate_class sections. `max_concurrent_briefs`
(u32, default 4) caps how many briefs the daemon runs concurrently.
`substrate_class` is the optional, DECLARED workload backend the daemon
dispatches onto (a `SubstrateClass` — `podman` / `docker` / `lxc` / `ssh` /
`vm`). It is never code-defaulted to a runtime: `build_executor` selects the
executor from this declared value and fails loudly when it is absent or names a
backend not yet wired (today only `podman`). The executor is a parameter, not a
hardcoded default — a future backend is a declared value plus an adapter behind
the `Executor` port, not a code-structure change.
Loaded at binary startup; held immutably for the process lifetime.

## RedisConfig

Redis endpoint, credentials, and per-connection timeouts. Default is the
local Podman dev Redis (`redis://127.0.0.1:6380`). A deployment-level knob;
never hard-coded to a production target.

Three fields:

- `url` — full Redis URL (may embed password).
- `connection_timeout_ms` — TCP connect-phase budget. Default 5000.
  Overridable via `AGENTRY_REDIS__CONNECTION_TIMEOUT_MS`.
- `response_timeout_ms` — per-operation response budget. Default 10000.
  Overridable via `AGENTRY_REDIS__RESPONSE_TIMEOUT_MS`.

The timeout vocabulary and defaults mirror
`qbot-core/crates/adapters/redis/src/connection.rs` (qbot RFC-internal
canonical pattern). `redis-rs`'s built-in defaults (1s connect / 500ms
response) are too aggressive for production: a 500ms response budget cuts
short blocking `XREAD BLOCK 0` reads in the lifecycle projector, returning
silent `Ok(None)` and orphaning briefs whose role chain depends on the
projector advancing FSM state. This was the root cause of #580.

`redis_io::connect(&RedisConfig)` is the sole production entry point;
internally it threads the timeouts into `ConnectionManager::new_with_config`
so every adapter built on the shared `ConnectionManager` honours the same
canonical timeouts. The convenience constructor `RedisConfig::for_url(url)`
applies the same defaults and is the ad-hoc / test entry point — never
hand-construct `RedisConfig { url, ... }` literals with bare URLs.

## DashboardConfig

Dashboard HTTP port. Default `7800`.

## SigningConfig

Path to the ed25519 signing key used by the permits context to sign
`WorkPermit`s at mint time.

## WebhookConfig

Dashboard webhook trigger secret. When unset, `POST /submit` is disabled
(401). When set, the secret must appear in the `X-Agentry-Token` request
header.

## ForgeConfig

Forge defaults applied when a brief's payload does not carry its own
`forge_host`. The `default_host` field is `host:port` (no scheme); when set
it is combined with the brief's `target_repo` to construct the token-bearing
clone URL. When neither the payload nor this default is set, brief dispatch
fails with a clear configuration error rather than falling back to a
hardcoded literal. The `allowed_owners` field lists bare forge owner names
this team may push to / open PRs on; the seed context expands each to a
`forge:write:<owner>/*` permit on roles that touch the forge. Empty list
rejects all forge writes.

Env-name mapping is figment-derived: `default_host` is set via
`AGENTRY_FORGE__DEFAULT_HOST` (or `agentry.toml [forge] default_host`).

**MIGRATION note**: the old single-underscore form `AGENTRY_FORGE_HOST` is no
longer recognized. Substrates with overrides must update to
`AGENTRY_FORGE__DEFAULT_HOST`. The old form was never routed into the typed
Config by figment's `Env::prefixed("AGENTRY_").split("__")` double-underscore
splitter.

## SccacheConfig

Shared sccache backend configuration for roles that compile Rust. The struct
is currently empty (no fields) — sccache is wired by convention, not by a
config field. Since the three-instance separation (#1268 / #1270), sccache
uses a **dedicated** `agentry-sccache-redis` instance (host port 6382,
`--appendonly no`, `--maxmemory-policy allkeys-lru`) — **separate from** the
durable state redis (`agentry-dev-redis`, :6380) and the ephemeral test redis
(`agentry-test-redis`, :6381); sharing them is what the ENOSPC class
#1268 / #1270 guards against (sccache write volume filling the state AOF). The
container endpoint helper injects the sccache endpoint and
`derive_sccache_net_allow` in `seed.rs` emits the permit
`net:allow:agentry-sccache-redis` unconditionally with the `_cfg` parameter
unused. No `endpoint` or other field is read by the loader; any such key in
TOML or env is silently ignored. (The earlier "#590: sccache reuses the
agentry Redis instance" description predates the separation and is superseded.)

## MaterializationConfig

The config-driven root under which per-`target_repo` materialization (the
cfdb keyspace plus the specs view) is cached, keyed by `(slug, commit_sha)`
underneath. One field:

- `cache_root` — optional absolute path. When set, it is the cache root
  verbatim. When unset (the default), the root falls back to a path
  relative to the work root.

`resolve_cache_root(work_root)` encodes the precedence: when `cache_root`
is `Some`, that path is returned cloned; otherwise `work_root` joined with
the `materialization` segment is returned. This is the single
config-driven cache root — never an absolute compile-time literal — per
the Operational invariant of `specs/concepts/repo_materialization.md`.

## DreamingConfig

Configuration for the autonomous dreaming subsystem. Four fields:

- `enabled` — bool, default `false`. Explicit opt-in; the dreaming subsystem
  (dream listener, routine tick scheduler, fleet idle tracker, meta captain
  dispatcher) is only spawned when this is `true`.
- `routine_cron` — String, default `"0 2 * * *"`. Cron expression controlling
  when the routine tick scheduler fires.
- `idle_seconds` — u64, default `600`. Fleet idle threshold in seconds used
  by the fleet idle tracker before triggering a dreaming cycle.
- `cluster_window_seconds` — u64, default `604800` (7 days). Rolling window
  for the autonomous post-mortem cluster's failure correlation; consumed by
  the `post-mortem-clusterer-agentry` runner. Overridable via
  `AGENTRY_DREAMING__CLUSTER_WINDOW_SECONDS` in `api-keys.env` or
  `dreaming.cluster_window_seconds` in `agentry.toml`.

Env-name mapping is figment-derived from struct field paths:
`AGENTRY_DREAMING__ENABLED`, `AGENTRY_DREAMING__ROUTINE_CRON`,
`AGENTRY_DREAMING__IDLE_SECONDS`, `AGENTRY_DREAMING__CLUSTER_WINDOW_SECONDS`.
No string literals for these env names exist in production source outside the
runner crate (legitimate env-read boundary) and the spawner file (legitimate
injection point).

Spawner-injection mechanism: the runner reads `AGENTRY_DREAMING__CLUSTER_WINDOW_SECONDS`
via `env::var` at the container boundary (intrinsic to the runner-binary
execution model). The daemon injects the value from `cfg.dreaming.cluster_window_seconds`
via the spawner's unconditional `--env` arg on every spawn. This is the
daemon→runner config-bridge pattern — mirrors how `default_forge_host` flows
from `cfg` → `RoleSpec` → `RunAgentCtx` → `--env` injection.

Rationale: `orchestratord` previously read these three values directly via
`std::env::var`, bypassing the typed `Config` and creating split-brain
against this owning spec. After this centralization, figment auto-populates
`DreamingConfig` from the same env names (no env-name change,
behavior-preserving). Conforms to the Configuration H1 invariant: load once
at binary startup, hold immutably for the process lifetime.

`cluster_window_seconds` was previously unreachable: the runner code called
`std::env::var("AGENTRY_DREAMING__CLUSTER_WINDOW_SECONDS")` but the substrate
never injected that env var, so the hardcoded fallback always ran. After this
slice, operators can set the value via config and the spawner propagates it
to all runner containers. Default unchanged (604800s).

## WatchdogConfig

Configuration for the watchdog subsystem. Five fields:

- `tick_seconds` — u64, default `60`. Interval between watchdog ticks. Each
  tick issues one diagnostic LLM call per running agent matched by a selector.
  Overridable via `AGENTRY_WATCHDOG__TICK_SECONDS`.
- `judge_api_url` — String, default `"https://api.mistral.ai/v1/chat/completions"`.
  Base URL of the diagnostic LLM chat-completions endpoint. Overridable via
  `AGENTRY_WATCHDOG__JUDGE_API_URL`.
- `judge_model` — String, default `"mistral-small-2506"` (migration target from
  #828/#830 grok-4-fast → mistral-small). Overridable via
  `AGENTRY_WATCHDOG__JUDGE_MODEL`.
- `stuck_threshold` — u32, default `3`. Number of consecutive `stuck=true`
  verdicts before the watchdog kills the agent container. Overridable via
  `AGENTRY_WATCHDOG__STUCK_THRESHOLD`.
- `distinct_payload_threshold` — usize, default `2`. Minimum number of distinct
  event payloads in the recent evidence tail required before a `stuck=true`
  verdict escalates to a container kill. Defends against false positives on
  legitimate long-poll-loop agents. Overridable via
  `AGENTRY_WATCHDOG__DISTINCT_PAYLOAD_THRESHOLD`.

Env-name mapping is figment-derived from struct field paths:
`AGENTRY_WATCHDOG__TICK_SECONDS`, `AGENTRY_WATCHDOG__JUDGE_API_URL`,
`AGENTRY_WATCHDOG__JUDGE_MODEL`, `AGENTRY_WATCHDOG__STUCK_THRESHOLD`,
`AGENTRY_WATCHDOG__DISTINCT_PAYLOAD_THRESHOLD`. No string literals for these
env names exist in production source.

Boundary: `evidence_event_cap`, selector list, cold/delta caps are
watchdog-internal and NOT in `WatchdogConfig` — they are not env-tunable.
This mirrors `RedisConfig` excluding `judge_api_key` (a secret, owned by
`specs/concepts/secrets.md`).

Rationale: `Watchdog::new_default` previously read these five values directly
via `std::env::var`, bypassing the typed `Config` and violating the
Configuration H1 invariant (load once at startup, hold immutably). After this
centralization, figment auto-populates `WatchdogConfig` from the same env
names (no env-name change, behavior-preserving). Conforms to the Configuration
H1 invariant.

## SeedConfig

Configuration for seed-time catalog directory overrides. Three fields, all
`Option<PathBuf>` defaulting to `None`:

- `roles_dir` — path to the directory of role JSON files loaded during `seed_m0`.
  When `None`, defaults to `<workspace_root>/seed/roles` computed from
  `CARGO_MANIFEST_DIR` walk-up. Overridable via `AGENTRY_SEED__ROLES_DIR`.
- `topologies_dir` — path to the directory of team-topology JSON files.
  When `None`, defaults to `<workspace_root>/seed/topologies`. Overridable via
  `AGENTRY_SEED__TOPOLOGIES_DIR`.
- `packs_dir` — path to the directory of tool-pack JSON files.
  When `None`, defaults to `<workspace_root>/seed/packs`. Overridable via
  `AGENTRY_SEED__PACKS_DIR`.

Env-name mapping is figment-derived double-underscore: `AGENTRY_SEED__ROLES_DIR`,
`AGENTRY_SEED__TOPOLOGIES_DIR`, `AGENTRY_SEED__PACKS_DIR`. No string literals
for these env names exist in production source.

**MIGRATION note**: the old single-underscore form (`AGENTRY_SEED_ROLES_DIR`,
`AGENTRY_SEED_TOPOLOGIES_DIR`, `AGENTRY_SEED_PACKS_DIR`) is no longer
recognized. Substrates with overrides must update to the double-underscore form.
The old form was a spec violation per the H1 convention 'AGENTRY_ with `__`
section delimiters'; figment's `Env::prefixed("AGENTRY_").split("__")` only
splits on double underscores, so single-underscore names were never routed into
the typed Config.

Rationale: `seed.rs` previously read `AGENTRY_SEED_ROLES_DIR`,
`AGENTRY_SEED_TOPOLOGIES_DIR`, and `AGENTRY_SEED_PACKS_DIR` directly via
`std::env::var` inside private path-resolver helpers (`seed_roles_dir`,
`seed_topologies_dir`, `seed_packs_dir`), bypassing the typed `Config` and
creating split-brain against this owning spec. After EXTEND with `SeedConfig`
and env-name migration to double-underscore, figment auto-populates from the
new names — no literal strings remain in production source. Conforms to the
Configuration H1 invariant (load once at startup, hold immutably).

## StateConfig

Configuration for the embedded SQLite state database used by both the daemon's
agent lifecycle persistence and the `orchestrator agents` CLI subcommand. One
field:

- `path` — `PathBuf`, default `~/.config/agentry/state.db`. Absolute path to
  the SQLite state DB file. `Config::default()` expands the HOME-relative
  default at startup (mirrors the `SigningConfig.key_path` pattern);
  figment's `/tmp/agentry-state.db` structural fallback applies only when
  both the TOML and env override are absent AND `Config::default()` is not
  used. Overridable via `AGENTRY_STATE__PATH`.

Env-name mapping is figment-derived double-underscore: `AGENTRY_STATE__PATH`.
No string literals for this env name exist in production source.

**MIGRATION note**: the old single-underscore form (`AGENTRY_STATE_PATH`) is no
longer recognized. Substrates with overrides must update to the double-underscore
form `AGENTRY_STATE__PATH`. The old form was a spec violation per the H1
convention 'AGENTRY_ with `__` section delimiters'; figment's
`Env::prefixed("AGENTRY_").split("__")` only splits on double underscores, so
single-underscore names were never routed into the typed Config.

Rationale: `AGENTRY_STATE_PATH` was previously read directly via `std::env::var`
at two sites with identical default-fallback logic — `daemon.rs` and
`orchestrator.rs` — creating split-brain: the same default (`~/.config/agentry/state.db`)
was duplicated across two binaries, both bypassing typed `Config`. After EXTEND
with `StateConfig`, figment auto-populates from `AGENTRY_STATE__PATH` and
`cfg.state.path` is the single source of truth at both sites. Conforms to the
Configuration H1 invariant (load once at startup, hold immutably).

## WorkspaceConfig

Configuration for the daemon's workspace directories. Two fields:

- `work_root` — `PathBuf`, default `~/.local/share/agentry/work`. The root
  directory under which per-brief workspaces are created. `Config::default()`
  expands the HOME-relative default at startup (mirrors the `SigningConfig.key_path`
  and `StateConfig.path` pattern); the structural fallback `/tmp/agentry-work`
  applies only when the `WorkspaceConfig::default()` impl is used directly without
  HOME expansion. Overridable via `AGENTRY_WORKSPACE__WORK_ROOT`.

- `workspace_root` — `PathBuf`, default `~/.local/share/agentry/work` (same
  HOME-expanded value as `work_root`; structural fallback `/tmp/agentry-workspace`).
  The per-brief workspace allocation root. The daemon calls
  `BriefWorkspace::init(cfg.workspace.workspace_root.clone())` at boot, which
  stores the path in a process-wide `RwLock<Option<PathBuf>>` static
  (`WORKSPACE_ROOT`). `BriefWorkspace::root()` reads from that static, falling
  back to `default_root()` (XDG/HOME) when uninitialised. Tests use
  `BriefWorkspace::init(tmp.path())` / `BriefWorkspace::reset_for_test()` instead
  of env injection. Overridable via `AGENTRY_WORKSPACE__WORKSPACE_ROOT`.

Env-name mapping is figment-derived double-underscore: `AGENTRY_WORKSPACE__WORK_ROOT`,
`AGENTRY_WORKSPACE__WORKSPACE_ROOT`. No string literals for these env names exist
in production source.

**MIGRATION note**: the old single-underscore form `AGENTRY_WORKSPACE_ROOT` is no
longer recognized by `BriefWorkspace::root()`. Substrates with overrides must set
`AGENTRY_WORKSPACE__WORKSPACE_ROOT` (or the equivalent `agentry.toml` key
`workspace.workspace_root`). The old form was a spec violation per the H1
convention 'AGENTRY_ with `__` section delimiters'; figment's
`Env::prefixed("AGENTRY_").split("__")` only splits on double underscores, so the
single-underscore name was never routed into the typed Config.

Rationale: `default_work_root()` in `daemon.rs` previously read `AGENTRY_WORK_ROOT`
and `HOME` directly via `std::env::var`, bypassing the typed `Config` and creating
split-brain: three call sites (`daemon.rs:handle_brief`, `captain.rs:cmd_ground`,
`captain.rs:cmd_freshness`) each re-read the env at the point of use rather than
receiving the resolved value from Config. After EXTEND with `WorkspaceConfig`,
`default_work_root(cfg)` returns `cfg.workspace.work_root.clone()` and figment
auto-populates from `AGENTRY_WORKSPACE__WORK_ROOT`. The pure inner function
`default_work_root_inner(env_var, home)` is preserved and continues to be tested
by the peer tests crate. Conforms to the Configuration H1 invariant (load once
at startup, hold immutably).

Slice F2 adds `workspace_root: PathBuf` and migrates all 6 test injection sites
(`env::set_var`/`remove_var`) to `BriefWorkspace::init`/`reset_for_test()`, using
an `RwLock<Option<PathBuf>>` static that allows test override-reset between cases.
The `RwLock` (not `OnceLock`) is required because tests need to reset between cases.
Pattern mirrors the `bare_clone_locks()` `OnceLock<StdMutex<...>>` already in
`workspace.rs`. `reset_for_test` is `pub` (not `#[cfg(test)]`) per the design
rationale that the peer `tests/` integration-test crate cannot see test-gated
items in the lib.


## MeiliConfig

Configuration for the Meilisearch connection used by the memory substrate
(`captain memory init` and future full-text-search lesson queries). One field:

- `url` — `String`, default `http://127.0.0.1:7700`. The base URL of the
  Meilisearch instance. Overridable via `AGENTRY_MEILI__URL` env or the
  `[meili]` TOML section.

Env-name mapping is figment-derived double-underscore: `AGENTRY_MEILI__URL`.
No string literal for this env name exists in production source — figment
routes it automatically via the `AGENTRY_` prefix + `__` delimiter convention
documented in the # Configuration H1.

Conforms to the Configuration H1 invariant (load once at startup, hold
immutably). `captain memory init` reads the URL from `cfg.meili.url` after
Config is loaded, with the explicit `--meili-url` flag overriding it per the
standard CLI-flag-over-config pattern.

## MissionConfig

Daemon-side configuration for the `CaptainTick` scheduler — the WAKE leg of
the mission loop. Sibling of `DreamingConfig` on `Config`, deliberately NOT a
field on it: forward operational dispatch must not ride the offline/
retrospective dreaming context (`mission.md #### The loop`, WAKE). Three fields:

- `enabled` — bool, default `false`. Explicit opt-in; the CaptainTick
  scheduler is only spawned when this is `true` and at least one engagement
  is declared. Activation is an explicit operator act.
- `routine_cron` — String, default `"0 6 * * *"`. Cron expression controlling
  when the captain tick scheduler fires. Overridable via
  `AGENTRY_MISSION__ROUTINE_CRON`.
- `engagements` — `Vec<MissionEngagement>`, default empty. The declared
  (captain_instance, target_repo) pairs the scheduler ticks. One
  `Trigger::CaptainTick` envelope per engagement per cron occurrence.

Env-name mapping is figment-derived double-underscore: `AGENTRY_MISSION__ENABLED`,
`AGENTRY_MISSION__ROUTINE_CRON`. The `engagements` list is complex structured
config — set via the `[mission]` TOML section.

#### Invariants

- **Disabled by default.** A fresh deployment never self-ticks; the operator
  flips `enabled` deliberately.
- **The daemon schedules and seeds; it never holds mission state** —
  engagements are scheduling data (which pairs to tick), never objectives,
  progress, or candidate state (those re-derive from `MissionIntent` at wake).

## MissionEngagement

One declared `(captain_instance, target_repo)` pair the scheduler ticks — the
per-pair grain `mission.md #### The loop` WAKE mandates. Each cron occurrence
emits one `Trigger::CaptainTick` envelope per engagement, carrying both fields
(the contract the `meta_captain_dispatcher` CaptainTick arm already consumes:
a missing `captain_instance` is skipped with a warning). Public so peer tests
can construct fixture engagements.

Two fields:

- `captain_instance` — String. Logical captain instance identifier
  (e.g. `"captain-agentry"`).
- `target_repo` — String. Target repository slug (e.g. `"yg/agentry"`).
