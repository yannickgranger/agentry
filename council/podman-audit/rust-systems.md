# Podman insulation — rust-systems lens (Phase 1 ground evaluation)

Lens: crate granularity, Cargo dependency edges, compile fan-out, trait
object safety. Diagnostic only — facts + per-finding verdict, no cure.

The lens-defining fact up front: there is no single "podman crate." The
podman PROCESS surface lives in **two disconnected crate subgraphs** that
never link each other, and the charter's premise that
`executor::localpodman` "calls into `provisioning-podman`" is **false at the
Cargo level** — there is no such edge. Each finding below is grounded in a
`Cargo.toml` edge, a reverse-dep count, or a fence file.

---

### The two podman subgraphs — disjoint, no shared edge

- WHERE: `crates/orchestrator-runtime/Cargo.toml` (deps: orchestrator-types,
  -fsm, -infra, -memory, -observe, provisioning, provisioning-model) vs
  `crates/provisioning-podman/Cargo.toml` (deps: orchestrator-types,
  provisioning, provisioning-model). Cross-check: `grep provisioning-podman
  crates/*/Cargo.toml` → only `provisioning-cli` + self.
- IS: The daemon's per-brief AGENT podman realization lives in
  `orchestrator-runtime` (`spawner*.rs`, `executor/localpodman.rs`,
  `reaper_redis.rs`, `daemon_resume.rs`, `bin/orchestrator.rs`). The durable
  SUBSTRATE podman realization lives in `provisioning-podman`
  (`baker.rs`, `container.rs`, `image_probe.rs`, `network_probe.rs`,
  `provisioner.rs`). `orchestrator-runtime` does **not** declare a
  `provisioning-podman` dependency; the two crates share no edge in either
  direction. They meet only at the common kernel `orchestrator-types` and the
  common engine `provisioning`.
- VERDICT: context-blur (one runtime, two crate homes) / red-flag (the
  charter's "executor calls into provisioning-podman" edge does not exist).
- WHY: At the crate-granularity altitude, "is podman one adapter?" resolves to
  "no — it is two adapters in two crates with zero connecting edge." Two
  `Command::new("podman")` implementation families exist (daemon-side in
  `orchestrator-runtime`, substrate-side in `provisioning-podman`); a change to
  how containers are spawned/killed must be made in both, and the compiler
  cannot enforce their agreement because they don't link.

### `provisioning-podman` reverse-dep is a single CLI, not the daemon

- WHERE: `grep -rln provisioning-podman crates/*/Cargo.toml` → exactly
  `provisioning-cli/Cargo.toml`. `grep -rln provisioning_podman crates/
  --include=*.rs | grep -v /tests/` → exactly `provisioning-cli/src/main.rs`.
- IS: The sole non-test consumer of `provisioning-podman` is the
  `provisioning` binary in `provisioning-cli` (`PodmanProvisioner`,
  `PodmanBaker`, `PodmanImageProbe`, `PodmanNetworkProbe`, `HostLockProbe`,
  `HttpMeiliProbe`, the redis/marker probes — all `use`d in `main.rs` and
  invoked by static dispatch, e.g. `converge_substrate(&PodmanProvisioner,
  …)`). The daemon (`orchestratord`) never touches `provisioning-podman`.
- VERDICT: cruft-risk / mis-homed (the crate header claims the Provisioning
  bounded context, but its only live caller is a standalone bootstrap CLI; the
  daemon that actually runs briefs uses a different podman adapter entirely).
- WHY: A crate consumed by exactly one binary, by static dispatch, with no
  daemon edge, is a CLI-private adapter library wearing a bounded-context
  crate's clothes. The `provisioning-podman` ↔ daemon insulation is not
  "insulation" — the daemon simply doesn't use the crate.

### `LocalPodmanExecutor` lives in the daemon leaf crate, behind no crate boundary

- WHERE: `crates/orchestrator-runtime/src/executor/localpodman.rs` (850 LOC),
  re-exported by `crates/orchestrator-runtime/src/executor.rs`.
- IS: `LocalPodmanExecutor` is the production `Executor`-port adapter. It does
  NOT call `provisioning-podman`; it delegates to
  `crate::spawner::PodmanSpawner` (constructed inline at
  `Arc::new(crate::spawner::PodmanSpawner::new())`) which carries the actual
  `Command::new("podman")` literals. Its own doc header (line 7-8) states it
  "carries no podman literal of its own … passes the
  `arch-ban-podman-outside-spawner` fence unchanged." Both
  `orchestrator-types/src/executor.rs:8-9` and
  `orchestrator-runtime/src/executor.rs:5-6` annotate "it moves to
  `provisioning-podman` in Phase 2."
- VERDICT: mis-homed (declared-transitional — the code itself names the target
  crate it has not yet moved to).
- WHY: The adapter sits inside `orchestrator-runtime`, a binary leaf crate with
  zero reverse-dependents (below). It is not isolated behind a crate boundary —
  it is a module of the daemon. The intended home (`provisioning-podman`) is
  named in three source comments and the fence, none of which is yet realized.

### `orchestrator-runtime` is a binary leaf — zero reverse-dependents

- WHERE: `grep -rln orchestrator-runtime crates/*/Cargo.toml` → only its own
  `Cargo.toml`. The crate declares four `[[bin]]` targets (orchestratord,
  orchestrator, agentry-workspace, captain).
- IS: Nothing in the workspace depends on `orchestrator-runtime`. All
  per-brief podman code (spawner family + executor adapter + reaper) is in this
  un-depended-upon leaf.
- VERDICT: correct (for compile-fan-out blast radius) / context-blur (for what
  it co-locates).
- WHY: Because the crate is a leaf, an edit to the daemon-side podman code
  forces a recompile of only `orchestrator-runtime` and its four binaries —
  not of any downstream consumer (there are none). Good for blast radius; but
  it also means the daemon's podman realization is welded into the same crate
  as the FSM driver, dispatch loop, CLI subcommands, captain tooling, etc. —
  the runtime-detail and the orchestration-policy share one crate, one
  `Cargo.toml`, one compile unit.

### `Executor` PORT relocated to the kernel — the back-dep-inverting move

- WHERE: `crates/orchestrator-types/src/executor.rs` (the trait); re-exported
  by `crates/orchestrator-runtime/src/executor.rs:11` as
  `pub use orchestrator_types::{EventStream, Executor, ExecutorError}`.
- IS: The `Executor` trait, `ExecutorError`, `EventStream`, and the data types
  crossing the port (`RoleSpec`, `RunHandle`, `RunOutcome`, `RunSignal`,
  `Event`) all live in `orchestrator-types`, the shared kernel. The header
  (line 3-9) records that this was relocated FROM `orchestrator-runtime` "so
  the provisioning engine can hold a `Box<dyn Executor>` without depending on
  the runtime crate."
- VERDICT: correct.
- WHY: This is the crate edge that makes the dependency rule satisfiable: the
  port in the kernel (fan-in of 12, depends on neither `-infra` nor
  `-runtime`), so `provisioning` can name `dyn Executor` without a back-dep to
  the daemon. The relocation is the structurally-correct seam; the adapter not
  yet following it is the open item (above).

### `orchestrator-types` kernel is podman-PURE in code

- WHERE: `grep -rn 'podman\|Podman' crates/orchestrator-types/src/` → 9 hits,
  ALL in `//!`/`///` doc comments (executor.rs, recon.rs, role.rs, event.rs,
  role_spec.rs, role_precondition.rs, workspace.rs). Zero types, zero literals.
- IS: The kernel names `podman`/`Podman` only in prose cross-references (e.g.
  "the LocalPodman adapter reconstructs the workspace"). No `Podman*` type, no
  `"podman"` literal, no `Command` use.
- VERDICT: correct.
- WHY: The kernel that everything links must carry no concrete-runtime symbol,
  and it doesn't. The `Executor` port (object-safe trait, below) is the only
  execution-related surface here, and it is backend-neutral by construction.

### `provisioning` engine is podman-PURE in code

- WHERE: `grep -rn 'podman\|Podman' crates/provisioning/src/` → 1 hit
  (`lib.rs:659`, an `expected: "the podman network exists"` diagnostic string
  inside a `DnsResolution` result variant). No `Command`, no `Podman*` type.
- IS: The engine defines only ports (`Provisioner`, `Baker`, `ImageProbe`,
  `NetworkProbe`, `MeiliProbe`, `RedisProbe`, `MarkerProbe`, `LockProbe`,
  `VolumeProbe`, `ReadinessProbe`, `RunnerProbe`) and rich result enums. The
  single "podman" string is a human-readable expectation label, not a process
  invocation.
- VERDICT: correct (one cosmetic leak — a runtime brand name baked into an
  engine-layer diagnostic string).
- WHY: The engine crate is where the ports live; it must not name a runtime. It
  is clean except the one `expected:` literal, which is a string the engine
  shows a human, not a backend it selects — a hairline cosmetic crack, not a
  dependency leak.

### `provisioning-podman` carries BOTH substrate-reconcile AND probe AND bake

- WHERE: `crates/provisioning-podman/src/` — 14 files: `provisioner.rs`
  (`PodmanProvisioner` — service-container reconcile), `baker.rs`
  (`PodmanBaker` — `podman build`), `container.rs` (`podman run -d` for
  Meili/redis), `network_probe.rs`, `image_probe.rs`, `lock_probe.rs`,
  `readiness_probe.rs`, `volume_probe.rs`, `redis_trio.rs`, `redis_conf.rs`,
  `runner.rs`, `battery.rs`, `converge.rs`, `lib.rs`.
- IS: One crate implements every provisioning-context port against podman:
  durable service reconcile (long-lived Meili/redis containers), ephemeral
  verify probes (`--rm` inspects), and image bake (`podman build`). The fence
  (`arch-ban-podman-outside-spawner.cypher:82-111`) isolates the `"podman"`
  literal to four named files (network_probe, image_probe, baker, container)
  so the other ten carry none.
- VERDICT: correct (as a single-context adapter crate) / observation (the crate
  is large-surface: it is the whole Provisioning context's adapter, spanning
  reconcile + probe + bake responsibilities).
- WHY: At the crate-granularity altitude this is one adapter crate for one
  bounded context — the right grain IF the Provisioning context is one context.
  Whether reconcile-vs-probe-vs-bake is one reason-to-change is a SOLID/DDD
  question, not a Cargo-edge one; the crate boundary itself is coherent (one
  context's port-implementations, depending only on engine + kernel + redis).

### The podman literal is split across TWO crates by fence design

- WHERE: `.cfdb/queries/arch-ban-podman-outside-spawner.cypher:46-111`
  (exemption list) + the 8 non-test `"podman"` literal files found by `grep`.
- IS: The `"podman"` process literal exists, non-test, in 8 production files
  across 3 crates: `orchestrator-runtime` (spawner.rs, spawner/command.rs,
  spawner/member.rs, spawner/event_loop.rs, reaper_redis.rs, daemon_resume.rs,
  bin/orchestrator.rs — plus cli_abort.rs/watchdog.rs in the exemption list),
  `orchestrator-infra` (runtime_registry.rs — one `kill()` wrapper), and
  `provisioning-podman` (network_probe, image_probe, baker, container). The
  fence permits all of them via explicit per-file regexes. The fence comment
  itself (line 99-101) states `provisioning-podman` "is a substrate component
  that owns the podman surface for the provisioning context, exactly as
  `spawner.rs` owns it for the daemon today" and that "§7 folds the spawner
  tree into it in Phase 2."
- VERDICT: red-flag (the fence sanctions a two-crate-home podman surface as a
  transitional state) / correct (the fence is structural ownership, not
  allowlist accretion, and is disjoint+clean today).
- WHY: The fence is the single document that admits, in code-enforced form,
  that podman has two crate homes today and is supposed to have one (Phase 2
  fold of the spawner tree into `provisioning-podman`). At the rust-systems
  altitude, "is podman insulated to one crate?" answers: NO — it is insulated
  to a documented, fence-pinned TWO-crate set, with a named target of
  unification not yet reached.

### `orchestrator-infra` holds one podman literal — the `kill()` wrapper

- WHERE: `crates/orchestrator-infra/src/runtime_registry.rs:94`
  (`Command::new("podman")`), exempted by the fence (line 64-66).
- IS: `orchestrator-infra` (the config/redis/registry crate, fan-in via
  `orchestrator-runtime`/`-dashboard`) carries one podman invocation: a `kill()`
  wrapper called by the reaper/abort path, re-exported into `spawner.rs`
  (`pub use orchestrator_infra::runtime_registry::{kill, workspace_path}`).
- VERDICT: layer-leak (a podman process literal in the infra crate, not the
  adapter crate) — fence-sanctioned, but it places one runtime-specific
  invocation in a crate whose name (`-infra`) screams "config + redis +
  registry," not "container runtime."
- WHY: `orchestrator-infra` is depended on by `orchestrator-runtime` and
  `orchestrator-dashboard`; a podman literal there means the runtime brand
  reaches one crate deeper than the spawner adapter. It is a single, narrow
  `kill()` indirection, but it widens podman's crate footprint from the two
  adapters to a third, library-level crate.

### `Executor` and `Spawner` are object-safe; used as trait objects throughout

- WHERE: `orchestrator-types/src/executor.rs:43-78` (`#[async_trait] pub trait
  Executor: Send + Sync`); `orchestrator-runtime/src/spawner.rs:132-140`
  (`#[async_trait] pub trait Spawner: Send + Sync`). Usages:
  `Arc<dyn Executor + Send + Sync + 'static>` in orchestratord.rs:168,
  daemon.rs:58, brief_sequencer.rs:427/731/750; `Arc<dyn Spawner>` in
  localpodman.rs:32/64.
- IS: Both ports are `async_trait` traits with `Send + Sync` supertraits and no
  generic methods / no `Self`-returning methods; both are used as `dyn`
  trait objects (`Arc<dyn Executor>`, `Arc<dyn Spawner>`). The composition root
  `build_executor` returns `Arc<dyn Executor>` selected by `substrate_class`.
- VERDICT: correct.
- WHY: Object safety is the property that lets a future `NomadExecutor` /
  `K3sExecutor` be a drop-in `Arc<dyn Executor>` with no daemon-type edits. Both
  ports satisfy it; the daemon already stores and dispatches through the boxed
  trait object. The `Spawner` indirection is internal to the LocalPodman
  adapter (localpodman.rs:303-304 notes it "lets the `Spawner`-trait
  indirection be retired next slice") — an adapter-private port, not a daemon
  seam.

### Composition root selects the executor from declared data — no hardcoded default

- WHERE: `crates/orchestrator-runtime/src/bin/orchestratord.rs:165-193`
  (`build_executor`).
- IS: The daemon constructs its executor by `match cfg.substrate_class`:
  `Some(SubstrateClass::Podman)` → `LocalPodmanExecutor::new(...)`;
  `Some(other)` → loud `Error::Config("… not wired …")`; `None` → loud
  `Error::Config("substrate_class is undeclared …")`. No silent podman
  fallback. `SubstrateClass` is a `provisioning-model` enum (Podman/Docker/
  LXC/SSH/VM), re-exported via `orchestrator-types`.
- VERDICT: correct.
- WHY: This is the DIP-correct composition root at the crate level: the binary
  crate (the only legitimate place to name a concrete adapter) selects the
  adapter from a data field, and every library crate below depends only on the
  `Executor` abstraction. The "could a NomadExecutor drop in?" test passes at
  the wiring level — the missing piece is purely that the adapter is not yet in
  its own crate.

### Back-dep fence is grep-over-Cargo, not cfdb — and it holds

- WHERE: `scripts/arch-check.sh:778-802`
  (`INV-provisioning-no-runtime-dep`).
- IS: `provisioning*` crates MUST NOT depend on `orchestrator-runtime`,
  `-observe`, `-fsm`, `-memory`, or `agentry-role-runtime`; `orchestrator-types`
  is the one legal workspace dep. The check is a `grep` over
  `crates/provisioning*/Cargo.toml` (the comment notes cfdb models code SYMBOLS,
  not Cargo edges, so a cypher rule "cannot express crate-A-↛-crate-B
  completely"). Verified clean: `provisioning-podman/Cargo.toml` deps are
  orchestrator-types + provisioning + provisioning-model + leaf libs (redis,
  reqwest, fs2, url, …) — zero daemon-crate edge.
- VERDICT: correct.
- WHY: The load-bearing insulation constraint (`provisioning* ↛
  orchestrator-runtime`) is real and enforced, but at the CARGO level by grep,
  not by cfdb — because the fence's own comment is right that cfdb's
  symbol model cannot see type-only crate uses. The forward edge (daemon →
  provisioning) is acyclic and minimal: `orchestrator-runtime` →
  `provisioning` (engine, for the ports) + `provisioning-model` (for
  `SubstrateClass`/`ContainerSpec`), and NOT → `provisioning-podman`. The
  daemon links the engine ports but not the substrate adapter — consistent with
  the daemon using its OWN podman adapter (`LocalPodmanExecutor`).

### `provisioning-cli` is the only crate that bridges engine ports to the substrate adapter

- WHERE: `crates/provisioning-cli/Cargo.toml` (deps: provisioning,
  provisioning-model, provisioning-podman, provisioning-secrets) +
  `src/main.rs:34-37`.
- IS: `provisioning-cli` is the composition root for the SUBSTRATE side: it is
  the only crate that links both `provisioning` (ports) and
  `provisioning-podman` (adapter) and wires `&PodmanProvisioner`,
  `&PodmanBaker`, etc. into the engine's free functions (`converge_substrate`,
  `run_bake_all`). It carries no `"podman"` literal itself — only the
  composition.
- VERDICT: correct.
- WHY: This is the substrate-side mirror of `orchestratord.rs`'s
  `build_executor`: a binary crate composing engine + adapter. The crate
  boundary is right (CLI binary = composition root). The asymmetry — TWO
  composition roots (orchestratord for agent-containers, provisioning-cli for
  substrate-containers), TWO podman adapters, ONE engine, ONE kernel — is the
  whole-graph shape this lens surfaces.

---

## COVERAGE

Podman crate-edges + sites examined (every Cargo edge and every non-test
`"podman"` literal site accounted for):

**Cargo.toml edges (all 10 podman-carrying crates + reverse-deps):**
- `provisioning-podman/Cargo.toml` — deps: orchestrator-types, provisioning,
  provisioning-model, redis, reqwest, serde_json, tokio, async-trait, fs2, url.
  Reverse-dep: provisioning-cli ONLY.
- `orchestrator-runtime/Cargo.toml` — deps: orchestrator-types, -fsm, -infra,
  -memory, -observe, provisioning, provisioning-model, +leaf libs. NO
  provisioning-podman edge. Reverse-dep: NONE (binary leaf, 4 bins).
- `provisioning/Cargo.toml` — deps: orchestrator-types, provisioning-model.
- `orchestrator-types/Cargo.toml` — deps: provisioning-model (+leaf). Depends
  on NEITHER -infra NOR -runtime (kernel-pure). Fan-in: 12 crates.
- `provisioning-cli/Cargo.toml` — deps: provisioning, provisioning-model,
  provisioning-podman, provisioning-secrets. Substrate composition root.
- `provisioning-model/Cargo.toml` — deps: schemars, serde (leaf). Owns
  `SubstrateClass`.
- `orchestrator-infra/Cargo.toml` — deps: orchestrator-types (+leaf). Holds
  runtime_registry `kill()` podman literal.
- `orchestrator-dashboard/Cargo.toml` — deps: orchestrator-types, -infra,
  trace-query (+leaf). Holds UX `<option value="podman">` (fence-exempt).
- `provisioning-secrets/Cargo.toml` — deps: provisioning, zeroize. No podman.
- `agentry-role-runtime/Cargo.toml` — deps: coder-precommit, orchestrator-types,
  -infra (+leaf). Podman refs are doc-comments only.

**Non-test `"podman"` process literals (8 files, 3 crates):**
- orchestrator-runtime: spawner.rs (218/238/265), spawner/command.rs (86),
  spawner/member.rs (92/234/258/279/412/433), spawner/event_loop.rs (174/303),
  reaper_redis.rs (296/647/674), daemon_resume.rs (543), bin/orchestrator.rs
  (314/320). Fence also exempts cli_abort.rs, watchdog.rs.
- orchestrator-infra: runtime_registry.rs (94).
- provisioning-podman: image_probe.rs (30/64), network_probe.rs (15/27/40),
  container.rs (15/25/47), baker.rs (162).

**Port / adapter symbols examined:**
- `orchestrator-types::Executor` / `ExecutorError` / `EventStream` (kernel
  port, object-safe). `orchestrator-runtime::executor::LocalPodmanExecutor`
  (adapter, transitional-home). `orchestrator-runtime::spawner::{Spawner,
  PodmanSpawner}` (adapter-private port). `provisioning::{Provisioner, Baker,
  ImageProbe, NetworkProbe, MeiliProbe, RedisProbe, MarkerProbe, LockProbe,
  VolumeProbe, ReadinessProbe, RunnerProbe}` (engine ports).
  `provisioning-podman::{PodmanProvisioner, PodmanBaker, PodmanImageProbe,
  PodmanNetworkProbe, HostLockProbe, HttpMeiliProbe, RedisRoundTripProbe,
  RedisMarkerProbe, …}` (substrate adapters).

**Composition roots:** orchestratord.rs `build_executor` (agent-container,
substrate_class-selected, no default); provisioning-cli/main.rs (substrate
reconcile/bake, static dispatch).

**Fences read:** `arch-ban-podman-outside-spawner.cypher` (8-file/3-crate
exemption set, structural); `arch-ban-nonpodman-runtime-literal.cypher`
(disjoint token set, no exemptions, clean); `scripts/arch-check.sh:778-802`
(`INV-provisioning-no-runtime-dep`, Cargo-level grep back-dep fence).

**Reverse-dep counts:** orchestrator-runtime ← 0; provisioning-podman ← 1
(provisioning-cli); orchestrator-types ← 12.
