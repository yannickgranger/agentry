# Podman insulation — SOLID lens (Phase 1 diagnostic)

Lens: SRP / ISP / DIP / OCP + Main-Sequence / Zone-of-Pain. Diagnosis only —
present-tense facts + a per-finding verdict. No cure.

The throughline: the `Executor` port and `substrate_class` selection are
genuinely clean (DIP/OCP pass at the *daemon-engine* altitude). The disease is
**below** the port — the per-brief agent realization is split across TWO crates,
the substrate-services realization and the agent realization share ONE crate,
and the daemon crate still owns half the `podman run` surface. SRP is violated at
both the crate boundary and the function boundary; OCP holds for the port but a
`NomadExecutor` would still have to chase realization logic across two crates.

---

### `provisioning-podman` crate has two reasons to change — substrate services + per-brief agents
- WHERE: `crates/provisioning-podman/` — `lib.rs` + `provisioner.rs` + `container.rs` + `redis_*.rs` + `*_probe.rs` + `baker.rs` (substrate) vs `agent_lifecycle.rs` + `workload.rs` (per-brief agents)
- IS: The crate's `lib.rs` H1 declares it "the local-podman-substrate adapter for the Provisioning bounded context." Its actual `pub` surface fuses two unrelated change-axes: (a) **durable substrate services** — `PodmanProvisioner` (reconcile redis/meili/network), `PodmanBaker` (image bake), `RedisRoundTripProbe`/`RedisMarkerProbe`/`HttpMeiliProbe`/`PodmanNetworkProbe`/`PodmanImageProbe` (verify), `run_battery`/`converge_substrate`; and (b) **per-brief agent containers** — `container_run_args` (agent `podman run` argv), `check_container_running`/`reap_brief_containers`/`terminate_container`/`stop_all_brief_containers` (agent reap/liveness/terminate).
- VERDICT: context-blur / SRP-violation
- WHY: SRP = "one reason to change." A change to the substrate-provisioning protocol (a new service to converge, a new verify probe) and a change to the per-brief agent lifecycle (a new spawn flag, a new reap filter) are two distinct actors editing two distinct reasons. They share the crate ONLY because both today shell out to the `podman` binary — i.e. they are grouped by *implementation mechanism*, not by *reason to change*. CCP (Common Closure) says things that change together belong together; substrate and per-brief agents do NOT change together. The `//! Distinct from container.rs` / `//! Distinct from workload.rs` callouts in the module docs are the code itself flagging that it is holding two concepts apart inside one boundary.

### The per-brief `podman run` realization is SPLIT across two crates — `command.rs` (primary) vs `workload.rs` (members)
- WHERE: `crates/orchestrator-runtime/src/spawner/command.rs:63-106` (`build_run_command` → primary member argv) vs `crates/provisioning-podman/src/workload.rs:54-126` (`container_run_args`/`container_base_args` → co-scheduled member argv)
- IS: Both build the same conceptual artifact — a declared `ContainerSpec` → `podman run` argv. `container_base_args` (workload.rs) emits `run --network=agentry-net --security-opt label=disable --name … --label … -p … -v … -e …`. `build_run_command` (command.rs) emits the *same* base shape via `apply_base_args` + `apply_*_env` + `apply_*_mount` + `apply_entrypoint`, for the primary/worker. `workload.rs`'s own doc concedes the primary "reuses `container_base_args`" conceptually and "realisation is uniform" — yet the primary's realization physically lives in a *different crate* (`orchestrator-runtime`) from the members' (`provisioning-podman`).
- VERDICT: duplication / SRP-violation
- WHY: One concept (ContainerSpec→podman argv) with two reasons-to-edit-the-same-shape in two crates is the textbook SRP smell. A flag that must apply to "every member's `podman run`" (e.g. a new `--security-opt`) requires edits at BOTH sites; nothing structurally forces them to stay in sync. The module doc asserting "realisation is uniform … not a second realisation path" is aspirational — the code has two physical realisation paths in two crates.

### Daemon crate `orchestrator-runtime` still owns ~13 `"podman"` process literals — the adapter is not whole
- WHERE: `crates/orchestrator-runtime/src/spawner.rs:224,244,271`; `spawner/member.rs:107,148,172,193,326,347`; `spawner/command.rs:86`; `spawner/event_loop.rs:174,303`
- IS: The daemon-runtime crate directly invokes `Command::new("podman")` for: teardown (kill/stop, spawner.rs), member spawn + `rm -f` + `podman port` + inspect + logs (member.rs), the primary `podman run` (command.rs), and permit-violation `stop` (event_loop.rs). The `arch-ban-podman-outside-spawner` fence (`.cfdb/queries/arch-ban-podman-outside-spawner.cypher:46-49,84-85`) *exempts* `orchestrator-runtime/src/spawner(/<file>)?.rs` and labels the exemption **"TRANSITIONAL — relocates into `provisioning-podman` at the §722 S3 keystone, when this exemption retires."**
- VERDICT: layer-leak (fenced as transitional)
- WHY: SRP at the crate level says the daemon crate's reason-to-change is orchestration (FSM, sequencing, lifecycle), NOT "how podman spawns a container." Every `"podman"` literal here is a second reason-to-change leaking into the orchestration crate. The fence's own comment names this an in-flight migration with an explicit retirement trigger — so it is a *known* incomplete adapter boundary, not a stable design. The literal-count asymmetry (13 in the daemon crate vs the adapter's own surface) measures how much realization the daemon still owns.

### The `Executor` port is clean and infra-free — DIP holds at the port boundary
- WHERE: `crates/orchestrator-types/src/executor.rs:28-78`
- IS: `trait Executor` lives in the kernel crate. Its method signatures (`dispatch`/`events`/`signal`/`await_outcome`) and its `ExecutorError` (Dispatch/Signal/AwaitOutcome, each a `String` detail) carry NO podman/infra type. The doc explicitly notes the port "cannot depend on `orchestrator-infra`." The daemon holds the executor as `Arc<dyn Executor>` (`daemon.rs:58`, `brief_sequencer.rs:427,731`, `brief_execution_driver.rs:36`).
- VERDICT: correct
- WHY: DIP = depend on abstractions. The daemon's high-level policy depends on the `Executor` abstraction owned by the kernel; the concrete `LocalPodmanExecutor` is injected. The arrow points the right way. This is the one place the insulation is genuinely achieved.

### Composition root selects the executor from declared `substrate_class` — DIP composition is correct
- WHERE: `crates/orchestrator-runtime/src/bin/orchestratord.rs:165-193` (`build_executor`)
- IS: `build_executor` matches `cfg.substrate_class` (`SubstrateClass::Podman → LocalPodmanExecutor`); an undeclared or not-yet-wired class fails loudly ("substrate_class is undeclared … the executor is selected from declared data, never defaulted to a runtime"). No silent podman default. `SubstrateClass` is a `provisioning-model` enum (`provisioning-model/src/lib.rs:241`) re-exported through the kernel.
- VERDICT: correct
- WHY: The concrete adapter is chosen at the single composition root from data, satisfying DIP's "composition root wires concretes" rule and the no-hardcoded-default doctrine. A second backend is a new `match` arm fed the same declared value — the selection mechanism itself is open for extension.

### OCP partial: a `NomadExecutor` drops in at the port, but must re-implement realization scattered across two crates
- WHERE: would-touch sites — `orchestratord.rs:169` (`match` arm — additive ✓); but realization to port: `provisioning-podman/src/workload.rs` + `agent_lifecycle.rs` AND `orchestrator-runtime/src/spawner/{command,member,event_loop}.rs` + `spawner.rs`
- IS: Adding a `NomadExecutor` requires: (1) one additive `match` arm in `build_executor` — zero edits to existing arms ✓; (2) a new `impl Executor` ✓. BUT the per-brief realization a podman impl performs is NOT in one place to mirror — the agent argv/lifecycle is in `provisioning-podman`, while the primary `podman run` + teardown + member-spawn shelling is still in `orchestrator-runtime/src/spawner*`. There is no single "agent-realization surface" a sibling backend implements against.
- VERDICT: red-flag (OCP holds for selection; fails for realization locality)
- WHY: OCP = open for extension, closed for modification. The *selection* is closed-for-modification (good). But "could a NomadExecutor drop in with ZERO edits to daemon/engine/kernel code?" — the daemon crate (`spawner*`) still owns podman realization, so the daemon crate is NOT closed against the addition of a second backend; a real second backend forces the §722 S3 relocation first. The fence comment confirms this is the pending keystone.

### Substrate verify probes mixed into `lib.rs` alongside the crate's other concerns — ISP/SRP at the module level
- WHERE: `crates/provisioning-podman/src/lib.rs:73-452` (`RedisRoundTripProbe`, `RedisMarkerProbe`, `HttpMeiliProbe`, `PodmanNetworkProbe` impls inline in the crate root)
- IS: `lib.rs` is both the crate's module-wiring/re-export root AND the inline home of four distinct probe `impl`s (redis round-trip, redis marker, meili http, network getent) targeting four distinct engine ports (`RedisProbe`/`MarkerProbe`/`MeiliProbe`/`NetworkProbe`). `HttpMeiliProbe` shells nothing to podman (pure `reqwest`); `RedisRoundTripProbe`/`RedisMarkerProbe` are pure `redis-rs`. They sit in the same file as the podman-shelling `PodmanNetworkProbe`.
- VERDICT: cruft / SRP-at-module
- WHY: Four ports, four reasons to change, one file — and two of the four (`HttpMeiliProbe`, the redis probes) are not even podman-mechanism, so they don't share the crate's stated "local-podman" reason either. ISP at the consumer is satisfied (each port is separately small and segregated — `RedisProbe`, `MarkerProbe`, `MeiliProbe`, `NetworkProbe` are NOT one fat probe trait), so this is a module-cohesion symptom, not a fat-interface one.

### Engine ports (`Provisioner`/`Baker`/`*Probe`/`Executor`/`ReaperSink`) are segregated, not fat — ISP holds
- WHERE: `provisioning` engine ports (consumed by `provisioner.rs`/`baker.rs`/`lib.rs`); `crates/orchestrator-runtime/src/reaper_ports.rs:455` (`ReaperSink`)
- IS: Each concern is its own small trait: `Provisioner` (ensure_network/meili/redis), `Baker` (bake), `RedisProbe`/`MarkerProbe`/`MeiliProbe`/`NetworkProbe` (one verify each), `Executor` (run one role), `ReaperSink` (push_event/kill_containers/delete_orphan_keys/terminate_orphan). No single trait forces an implementor to satisfy unrelated methods.
- VERDICT: correct
- WHY: ISP = no client depends on methods it does not use. The probe family is the strongest case — four one-method traits rather than a `SubstrateProbe` god-trait. `ReaperSink` groups four genuinely-co-invoked reaper effects (one actor: the reaper), so it is cohesive, not fat.

### `ReaperSink` doc names `podman kill` in the port contract — a doc-level abstraction leak (signature clean)
- WHERE: `crates/orchestrator-runtime/src/reaper_ports.rs:451-453,465-468`
- IS: The `ReaperSink` trait method is named `kill_containers` (backend-neutral ✓) and its signature carries no podman type ✓. But the trait/method doc-comment specifies the contract as "Best-effort: kill any running **podman** containers labeled `agentry.brief={id}`" and "`podman kill` is best-effort."
- VERDICT: layer-leak (documentation only)
- WHY: DIP/insulation says the port's *contract* should be backend-neutral, not just its types. The method name achieves neutrality; the prose pins the contract to podman, so a `NomadReaperSink` implementor reads a contract written for the wrong backend. The `arch-ban-podman-outside-spawner` fence is literal-only (matches `l.value = 'podman'` string nodes, not doc text — fence comment lines 54-59), so doc-comment podman references are invisible to it. Low severity (no compile coupling), but it is the abstraction described in podman terms.

### Zone-of-Pain assessment: `provisioning-podman` is concrete + depended-upon = painful to change
- WHERE: dependency edges — `provisioning-podman` is depended on by `orchestrator-runtime`, `orchestrator-dashboard`, `provisioning-cli` (3 crates, per `Cargo.toml` grep); it depends on `provisioning` + `provisioning-model` + `orchestrator-types`
- IS: `provisioning-podman` is maximally **concrete** (zero abstract types — it is all `impl` blocks shelling to `podman`; instability-by-abstractness ≈ A=0) yet has **incoming dependencies** from 3 crates pulling concrete fns (`container_run_args`, `terminate_container`, `check_container_running`, `reap_brief_containers`, `stop_all_brief_containers` — the consumer grep). Consumers depend directly on its concrete fns, not on a re-exported port.
- VERDICT: red-flag (Zone of Pain)
- WHY: Main-Sequence: a concrete crate (A≈0) that others depend on (low I, "stable") sits in the Zone of Pain — rigid, hard to change without rippling. The 3 consumers reach *concrete functions* (`provisioning_podman::terminate_container` from the dashboard, from infra's `runtime_registry` doc, from the daemon's `reaper_redis`/`daemon_resume`/`localpodman`) rather than calling through the `Executor`/`ReaperSink` ports — so the concrete adapter is load-bearing in the dependency graph at points that bypass the ports. That a non-port concrete fn is reached from a dashboard route and from infra is the Zone-of-Pain symptom: stability + concreteness with port-bypassing edges.

### The adapter is consumed as crate-level FREE FUNCTIONS, not through a port — DIP defect at the consumer edge (the unifying root)
- WHERE: free-fn consumer edges — `orchestrator-dashboard/src/routes/briefs.rs` (`terminate_container`), `orchestrator-runtime/src/reaper_redis.rs` (`check_container_running`, `reap_brief_containers`), `daemon_resume.rs` (`check_container_running`), `bin/orchestrator.rs` (`stop_all_brief_containers`), `executor/localpodman.rs:187` (`container_run_args`),866 (`terminate_container`), `spawner/member.rs` (`container_run_args`)
- IS: Six+ call sites reach the podman adapter through **crate-level free functions** named on the concrete crate (`provisioning_podman::terminate_container` / `check_container_running` / `reap_brief_containers` / `stop_all_brief_containers` / `container_run_args`) rather than through the `Executor` / `ReaperSink` / `BriefInventory` ports. There is no `dyn` boundary at these edges, no injection seam, no substitutability. The dashboard carries a direct `provisioning-podman` path-dependency. The abort effect specifically exists at two altitudes: `Executor::signal(RunSignal::Abort)` (the clean port) AND the bare `provisioning_podman::terminate_container` the dashboard calls — two homes for "deliver SIGTERM to a brief container."
- VERDICT: red-flag / DIP-violation (the root the OCP + Zone-of-Pain findings above are symptoms OF)
- WHY: This is the unifying root that my OCP-realization-locality and Zone-of-Pain findings are each a face of (convergent with clean-arch's finding #8: "literal-containment was achieved; dependency-inversion was NOT"). The `"podman"` *string* was contained inside `provisioning-podman`, but the *callers* still name the concrete crate, not an abstraction — a `NomadExecutor` cannot satisfy `provisioning_podman::terminate_container`, because the caller bound to a free function, not a `dyn` port. So: (a) the crate sits in the Zone of Pain because these port-bypassing edges make it stable+concrete-and-depended-upon; (b) OCP fails for realization because a second backend has no port to implement these operational effects against; (c) the dashboard couples a UX delivery surface directly to the podman adapter. One defect — adapter-as-free-functions instead of adapter-behind-a-port — wearing three SOLID costumes.

---

## COVERAGE — podman sites examined

**Process-call `"podman"` literals (prod, all 32 accounted for):**
- `orchestrator-runtime/src/spawner.rs:224,244,271` (teardown kill/stop) — daemon-crate leak (transitional-fenced)
- `orchestrator-runtime/src/spawner/member.rs:107,148,172,193,326,347` (member spawn/rm/port/inspect/logs) — daemon-crate leak
- `orchestrator-runtime/src/spawner/command.rs:86` (primary `podman run`) — daemon-crate leak; the split-realization site
- `orchestrator-runtime/src/spawner/event_loop.rs:174,303` (permit-violation stop) — daemon-crate leak
- `provisioning-podman/src/network_probe.rs:15,27,40` — adapter (substrate verify)
- `provisioning-podman/src/container.rs:15,25,47` — adapter (substrate services)
- `provisioning-podman/src/baker.rs:162` — adapter (image bake)
- `provisioning-podman/src/image_probe.rs:30,64` — adapter (substrate verify)
- `provisioning-podman/src/agent_lifecycle.rs:57,93,121,143,155,169` — adapter (per-brief agent reap/liveness/terminate) — the SRP second-axis in the substrate crate

**`Podman*` identifiers (all 6):** `Podman`, `PodmanBaker`, `PodmanImageProbe`, `PodmanNetworkProbe`, `PodmanProvisioner`, `PodmanSpawner` — examined in `lib.rs`, `baker.rs`, `image_probe.rs`, `provisioner.rs`, `spawner.rs`.

**`provisioning_podman::` consumer edges (all 11 non-test, grep-enumerated):** `executor/localpodman.rs` (×3: `container_run_args`, `terminate_container`, doc), `spawner/member.rs` (doc ref to `container_run_args`), `reaper_redis.rs` (×2: `check_container_running`, `reap_brief_containers`), `daemon_resume.rs` (`check_container_running`), `bin/orchestrator.rs` (`stop_all_brief_containers`), `orchestrator-dashboard/routes/briefs.rs` (`terminate_container` — port-bypass), `orchestrator-infra/runtime_registry.rs` (doc ref), `provisioning-cli/main.rs` (battery/converge).

**Ports examined for ISP/DIP purity:** `Executor` (`orchestrator-types/src/executor.rs`) — clean; `ReaperSink` (`orchestrator-runtime/src/reaper_ports.rs:455`) — name-clean, doc-leaks podman; engine ports `Provisioner`/`Baker`/`RedisProbe`/`MarkerProbe`/`MeiliProbe`/`NetworkProbe` — segregated.

**Composition root:** `orchestratord.rs:165-193` (`build_executor`) — DIP-clean, data-selected.

**Kernel/engine purity:** `orchestrator-types` carries `podman` only in doc comments (no signature types); `provisioning` (engine) does NOT depend on `provisioning-podman` (Cargo edge confirmed absent).

**Fences read:** `arch-ban-podman-outside-spawner.cypher` (literal-containment, spawner exemption TRANSITIONAL), `arch-ban-nonpodman-runtime-literal.cypher` (every other brand).
