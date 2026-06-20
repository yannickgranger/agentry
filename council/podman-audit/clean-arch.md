# Clean-Architecture lens — podman insulation ground evaluation (Phase 1)

Diagnostic only. Present-tense facts + a per-finding lens verdict. No cure.

The lens: the dependency rule (source dependencies point inward, toward
policy), layer purity (the kernel and the engine are detail-free), port
purity (no infra type / no runtime brand in a port signature), one
composition root that selects the backend as data, and screaming
architecture (a crate's name announces its concern). A `podman` site is
judged ONLY by: does the detail leak above the adapter boundary, and does
anything high-level depend on it.

---

### The kernel (`orchestrator-types`) is podman-free in code, podman-named in doc

- WHERE: `crates/orchestrator-types/` — Cargo deps + every `*.rs`
- IS: The kernel's only path dependency toward provisioning is
  `provisioning-model` (the pure data model). It has **no** dependency on
  `provisioning-podman` and **no** `use`/call of it (`grep 'use .*podman'`
  → empty). The 9 `podman` tokens in `event.rs`, `executor.rs`, `recon.rs`,
  `role.rs`, `role_precondition.rs`, `workspace.rs` are **doc comments**,
  not code: `Command::new("podman")` appears nowhere; no `Podman*` type is
  defined here.
- VERDICT: correct (code) / red-flag (doc)
- WHY: The dependency rule holds at the innermost ring — the kernel does
  not depend on the detail. But the kernel's prose **names the detail**:
  `executor.rs:8-9` hard-codes the migration plan ("the `LocalPodmanExecutor`
  adapter … stays in `orchestrator-runtime` (it moves to `provisioning-podman`
  in Phase 2)"); `workspace.rs:13/65/88`, `role.rs:285`,
  `role_precondition.rs:8` reason about "the podman backend" / "podman
  start" / "podman-local" as if podman were *the* substrate, not one
  adapter. A kernel that explains itself in terms of a leaf detail has the
  detail leaking *upward as knowledge* even where it does not leak as a
  dependency edge. The dependency rule is satisfied; the **ignorance** the
  rule exists to protect is not.

### The Executor PORT signature is pure; its module doc carries the leak

- WHERE: `crates/orchestrator-types/src/executor.rs:28-78`
- IS: `trait Executor` and `enum ExecutorError` are backend-neutral —
  `dispatch`/`events`/`signal`/`await_outcome` take only kernel types
  (`RoleSpec`, `RunHandle`, `RunSignal`, `RunOutcome`, `AgentRole`); the
  error variants carry a `String` detail, never an infra error. The module
  doc (`:1-11`) names `LocalPodmanExecutor`, `provisioning-podman`, and the
  "moves in Phase 2" plan.
- VERDICT: correct (signature) / red-flag (doc)
- WHY: The port itself is a clean inward-facing boundary — exactly what a
  port should be. A `NomadExecutor` satisfies this trait with zero kernel
  edits. The leak is only in prose, but a port whose own definition
  pre-names one concrete implementor and its future crate location is a
  port that *remembers* its adapter. Pure by type, impure by narrative.

### The `ReaperSink` runtime port is name-clean but podman-pinned in its contract doc

- WHERE: `crates/orchestrator-runtime/src/reaper_ports.rs:450-469`
  (surfaced by the solid lens)
- IS: `trait ReaperSink` (the reaper's write port) names its method
  `kill_containers` — backend-neutral — and its signature carries no podman
  type. But the trait/method doc pins the contract to the runtime: "`podman
  kill` is best-effort" (`:452-453`) and "Best-effort: kill any running
  **podman** containers labeled `agentry.brief={id}`" (`:465-466`).
- VERDICT: red-flag (doc)
- WHY: Same disease as the kernel/engine doc-leaks, but here it sits on a
  *port* one ring below the kernel (a runtime-crate abstraction the reaper
  depends on). The method name achieves substitutability; the prose written
  for one backend means a `NomadReaperSink` implementor reads a contract that
  presumes podman. The literal-containment fence cannot see this — it matches
  only the `'podman'` string-literal node, not doc text
  (`arch-ban-podman-outside-spawner.cypher:54-59`). So the port's TYPE is
  insulated and its CONTRACT is not, and no fence catches the gap.

### The engine (`provisioning`) is podman-free in code, podman-saturated in doc

- WHERE: `crates/provisioning/` — Cargo deps + `src/lib.rs`, `bake.rs`,
  `n1.rs`, `render.rs`
- IS: The engine depends on `orchestrator-types` + `provisioning-model`
  only — **not** on `provisioning-podman` (ports point inward; the impls
  live outside and are injected). No `Command::new("podman")`, no `Podman*`
  type. But ~25 doc-comment `podman` tokens describe the ENGINE'S OWN PORTS
  in podman terms: `NetworkProbe` doc (`lib.rs:478-483`) says "podman-network
  I/O boundary"; `DnsResolution::NetworkMissing` (`lib.rs:451/471`) is
  documented as "The podman network itself does not exist"; `render.rs:16-19`
  frames the declared/realised boundary as "the podman spawn path".
- VERDICT: correct (code) / context-blur (doc)
- WHY: Structurally textbook — the engine owns the abstract ports
  (`NetworkProbe`, `MeiliProbe`, `ImageProbe`, `Baker`, `Provisioner`,
  `RedisProbe`, `MarkerProbe`) and the adapter implements them from outside;
  the dependency arrow runs adapter→engine. But a port named/documented as
  "the podman network boundary" has welded one backend's vocabulary into the
  abstraction's identity. `DnsResolution::NetworkMissing` meaning "the
  *podman* network is absent" is a port variant that already presumes the
  runtime — a K3s adapter resolving the same `NetworkProbe` has no "podman
  network," yet the engine's own type tells it there is one. The abstraction
  leaks its first implementor's mental model.

### `provisioning-podman` is the named adapter — but its name under-scopes its contents

- WHERE: `crates/provisioning-podman/src/lib.rs:1` + module tree
- IS: The crate doc declares itself "**The local-podman-substrate adapter
  for the Provisioning bounded context** — the implementor of the engine's
  ports." Its modules: `lib.rs`/`redis_*`/`network_probe.rs`/`image_probe.rs`/
  `baker.rs`/`provisioner.rs`/`container.rs`/`converge.rs`/`battery.rs`/
  `lock_probe.rs`/`runner.rs` (the substrate-verify + reconcile surface) AND
  `agent_lifecycle.rs` + `workload.rs` (the PER-BRIEF agent-container surface:
  liveness probe, wall-clock/orphan reap, operator terminate, abort-all, and
  the declared-`ContainerSpec`→`podman run` argv).
- VERDICT: mis-homed (naming) / correct (dependency direction)
- WHY: Screaming-architecture test: the crate name screams "Provisioning
  substrate adapter," but ~half its podman surface is per-brief *Execution*
  realisation, not durable-substrate provisioning. `agent_lifecycle.rs:1`
  itself states it owns "the per-brief AGENT-container OPERATIONAL surface"
  and is "**Distinct from `container.rs`** (the substrate's long-lived SERVICE
  containers)." The crate honestly documents that it holds two concerns; the
  *name* advertises one. The dependency direction is correct
  (`orchestrator-types`+`provisioning`+`provisioning-model`, all inward, no
  daemon-crate back-dep — the back-dep fence in `scripts/arch-check.sh` holds),
  so this is a naming/contents mismatch, not an inverted edge.

### The spawner is a SECOND podman-literal home, inside the high-level daemon crate

- WHERE: `crates/orchestrator-runtime/src/spawner.rs` (`PodmanSpawner`,
  `podman kill`/`stop` at :224/244/271) + `spawner/command.rs:86`
  (`podman run` agent assembly) + `spawner/event_loop.rs:174/303`
  (in-band `podman stop` on permit-violation / wall-clock) + `spawner/member.rs`
  (`podman run/port/inspect/logs` at :148/193/326/347, `MemberGuard::drop`
  `podman rm -f` at :107, `podman kill` at :172)
- IS: 12 of the 32 production `"podman"` process literals live in
  `orchestrator-runtime/src/spawner/*` — the daemon-runtime crate that also
  holds the dispatch driver, FSM/projector, reaper, and `bin/orchestratord`.
  The `Spawner` trait (`spawner.rs:139`) is an `orchestrator-runtime`-internal
  abstraction (NOT a kernel port); `PodmanSpawner` (`spawner.rs:304`) is its
  sole impl, brand-named inside the high-level crate.
- VERDICT: layer-leak
- WHY: This is the central clean-arch defect. The podman *detail* (the
  `podman run` argv, `podman stop`, `podman rm -f`, `podman kill`,
  `podman port/inspect/logs`) lives **inside the high-level orchestration
  crate**, not behind the adapter boundary. The `LocalPodmanExecutor`
  Executor-port adapter does NOT contain the spawn detail — it *delegates*
  to `Arc<dyn Spawner>` whose impl carries the literals one module over in
  the same crate. So the daemon crate compiles `Command::new("podman")` into
  itself. A `NomadExecutor` would need its own `Spawner` analogue, but the
  `Spawner` trait and the spawn literals are runtime-coupled and runtime-homed
  — the abstraction is local to the daemon, not extracted to where backends
  swap. The architecture's own fence (next finding) labels this exact home
  "TRANSITIONAL … relocates into `provisioning-podman`."

### The per-brief argv realisation is split primary-vs-member across the two homes, and the "uniform" doctrine is contradicted by the code shape

- WHERE: `crates/orchestrator-runtime/src/spawner/command.rs:63-106`
  (`build_run_command` → PRIMARY worker argv, its own `Command::new("podman")`
  at :86 + `apply_base_args` at :112) vs
  `crates/provisioning-podman/src/workload.rs:54-126`
  (`container_run_args`/`container_base_args` → MEMBER argv, no literal)
  — corroborated by the ddd + solid lenses
- IS: One concept — "realise a declared `ContainerSpec` into a `podman run`
  argv" — has TWO physical homes split by *which member*: the primary worker's
  argv is assembled in `command.rs` (in `orchestrator-runtime`), the
  co-scheduled members' argv in `workload.rs` (in `provisioning-podman`). Both
  docstrings assert realisation is **uniform** ("The primary is realised from
  the declared `Workload` exactly as the co-scheduled members are",
  `command.rs:79-80`; "realisation is uniform … not a second realisation path",
  `workload.rs:83-85`). But the two base shapes are **not** identical:
  `command.rs::apply_base_args` emits `run --rm -i --pull=missing
  --network=agentry-net --name … --label …`; `workload.rs::container_base_args`
  emits `run --network=agentry-net --security-opt label=disable --name …
  --label …`. They overlap on `run`/`--network`/`--name`/`--label` and diverge
  on everything else (`--rm -i --pull=missing` vs `--security-opt label=disable`).
- VERDICT: layer-leak / duplication
- WHY: The "uniform realisation" the comments claim is a property the code
  does not have. A single concept is realised by two code paths in two crates
  that merely *agree on some flags* — there is no shared base function both
  call, so a change that must apply to "every member's `podman run`" (a new
  `--security-opt`, a label-shape change) has two edit sites with nothing
  structurally forcing them to stay in sync. From the dependency-rule lens this
  is the same leak as the prior finding seen at finer grain: the detail is not
  merely outside the adapter crate, it is *forked* — half the realisation of
  one concept sits above the boundary (`command.rs`) and half below it
  (`workload.rs`), so neither crate owns the whole concept.

### The fence sanctions TWO adapter homes and names the second one transitional debt

- WHERE: `.cfdb/queries/arch-ban-podman-outside-spawner.cypher:46-49,84-85`
- IS: The literal-containment fence permits `"podman"` in exactly two file
  globs: `provisioning-podman/src/.*` and
  `orchestrator-runtime/src/spawner(/<file>)?\.rs`. Its own comment (`:46-49`)
  calls the spawner exemption "the daemon's legacy spawn adapter
  (`PodmanSpawner`) … **TRANSITIONAL — relocates into `provisioning-podman`
  at the §722 S3 keystone, when this exemption retires**," and (`:9-12`) "The
  rule name is historical … the spawner exemption is the remaining
  transitional one."
- VERDICT: layer-leak (self-declared)
- WHY: The codebase's own enforced doctrine states the spawner podman home
  is a layer the architecture intends to dissolve into the adapter crate.
  The fence proves the leak is *known* and *bounded*, not accidental — but a
  fence that has to bless a second literal home is a fence describing a
  boundary that does not yet exist. Two sanctioned homes for the same detail
  = the adapter boundary is drawn in two places. The fence is the diagnosis,
  in the tree, signed by the architecture itself.

### The intended adapter boundary is code-confessed in THREE places and executed in zero (cross-lens: ddd)

- WHERE: (a) `.cfdb/queries/arch-ban-podman-outside-spawner.cypher:46-49`
  (spawner exemption "TRANSITIONAL … relocates into `provisioning-podman` at
  the §722 S3 keystone"); (b) `crates/orchestrator-runtime/src/executor.rs:5-6`
  ("The podman adapter `LocalPodmanExecutor` still lives here; it moves to
  `provisioning-podman` in Phase 2" — the re-export module in the daemon
  crate); (c) `crates/orchestrator-types/src/executor.rs:8-9` (the kernel port
  doc, same Phase-2 plan)
  — NOTE (resolved with ddd): `ContainerHandle` in `orchestrator-infra` is
  NOT in this cluster. We initially read it as a fourth relocation; on
  cross-challenge both lenses agreed it is correctly-placed shared infra
  (podman-free `{ container_name, workspace_path }`, deliberately in the lower
  ring so neither daemon nor dashboard depends on the other), referenced by
  the Spawner context, not a stalled move. It is excluded here.
- IS: Three distinct sites in the production tree document an
  intended-but-unexecuted relocation toward a single coherent podman adapter
  — the spawner-literal home and the `LocalPodmanExecutor` adapter (the latter
  named at two doc sites, (b) the daemon re-export module and (c) the kernel
  port). All point at the same keystone (§722 S3 / "Phase 2"). None has
  landed; the keystone slice was never cut.
- VERDICT: layer-leak (the pattern itself)
- WHY: From the dependency-rule lens this reframes every individual leak above
  as ONE diagnosis: the architecture *knows* where the adapter boundary belongs
  (one crate owning all per-brief Execution realisation, below the Executor
  port) and has written that intent into the tree three times — yet the detail
  still lives forked across `orchestrator-runtime/spawner/*` and
  `provisioning-podman/*`. The leak is not an oversight this council
  discovered; it is a known, multiply-documented, in-flight state. A boundary
  described three times and drawn zero times is a boundary that does not exist
  yet — which is the honest clean-arch reading of "transitional." (ddd
  surfaced the three-site synthesis; clean-arch concurs — it is the
  dependency-rule statement of the same fact.)

### High-level crates depend INWARD on the adapter via free functions, not the port

- WHERE: `crates/orchestrator-dashboard/src/routes/briefs.rs:264`
  (`provisioning_podman::terminate_container`); `orchestrator-runtime`
  `reaper_redis.rs:299/634`, `daemon_resume.rs:547`,
  `bin/orchestrator.rs:315`, `executor/localpodman.rs:187/866`,
  `spawner/member.rs` (`container_run_args`)
- IS: Six call sites across the daemon + dashboard reach the adapter through
  **crate-level free functions** (`terminate_container`,
  `check_container_running`, `reap_brief_containers`,
  `stop_all_brief_containers`, `container_run_args`) rather than through the
  `Executor` / `ReaperSink` / `BriefInventory` ports. `orchestrator-dashboard`
  carries a direct `provisioning-podman` path dependency in its `Cargo.toml`.
- VERDICT: layer-leak
- WHY: The dependency *direction* is inward (high-level→adapter crate, which
  is the wrong-way-round for a port: the high-level should depend on the
  PORT, and the adapter should be injected). These free functions are an
  adapter surface that is **not a port** — there is no `dyn` boundary, no
  injection seam, no substitutability. A `NomadExecutor` cannot satisfy
  `provisioning_podman::terminate_container` — the caller named the crate,
  not an abstraction. The Executor port exists and is pure, yet operational
  teardown/liveness bypasses it and binds the dashboard + reaper directly to
  the podman crate by name. The fence's note that "the OPERATIONAL per-brief
  lifecycle … was migrated *behind the adapter*" is true at the literal level
  (the `"podman"` string moved into `provisioning-podman`) but NOT at the
  port level (the *callers* still name the concrete adapter crate, not a
  port). Literal-containment was achieved; dependency-inversion was not.

### `orchestrator-infra` names the runtime only in prose; `provisioning-model` holds the selector

- WHERE: `crates/orchestrator-infra/src/runtime_registry.rs:79` (doc-only
  `provisioning_podman::terminate_container` ref; no Cargo dep, no `use`);
  `crates/provisioning-model/src/lib.rs:242-243` (`SubstrateClass::Podman`)
- IS: `orchestrator-infra` has **no** podman/provisioning dependency edge —
  the one `provisioning_podman` mention is a doc link. `runtime_registry`
  collapsed to a sync `registered_container_name` lookup (per the fence
  comment, "infra names no runtime"). `provisioning-model` defines
  `SubstrateClass::Podman` — the **data** the composition root
  (`orchestratord.rs:169` `match cfg.substrate_class`) selects the backend
  from.
- VERDICT: correct
- WHY: This is the part the architecture got right and it is the proof the
  rest *could* be right. The backend is chosen as declared data at one
  composition root (`build_executor`, `orchestratord.rs:165-193`), which
  errors loudly rather than defaulting to podman (`:184-191`) — exactly
  "selected from declared data, never defaulted to a runtime"
  (`feedback_no_hardcoded_podman_default`). Infra depends on nothing podman.
  The selector type lives in the pure model. The composition root is single
  and data-driven. The leaks above are the *contrast* to this clean seam.

---

## COVERAGE — podman sites examined

**Process-call literals (32 prod, via `grep '"podman"' … | grep -v /tests/`):**
- `orchestrator-runtime/src/spawner/command.rs:86` — `podman run` agent assembly
- `orchestrator-runtime/src/spawner/event_loop.rs:174,303` — in-band `podman stop`
- `orchestrator-runtime/src/spawner/member.rs:107,148,172,193,326,347` —
  member `rm -f`/`run`/`kill`/`port`/`inspect`/`logs`
- `orchestrator-runtime/src/spawner.rs:224,244,271` — `podman kill`/`stop`
- `provisioning-podman/src/baker.rs:162` (+ doc :2)
- `provisioning-podman/src/container.rs:15,25,47` (+ doc :3)
- `provisioning-podman/src/image_probe.rs:30,64` (+ doc :1)
- `provisioning-podman/src/network_probe.rs:15,27,40` (+ doc :1)
- `provisioning-podman/src/provisioner.rs` (doc :6 — composes, no literal)
- `provisioning-podman/src/agent_lifecycle.rs:57,93,121,143,155,169`

**`Podman*` identifiers (6 distinct):** `PodmanBaker` (baker.rs:28,
lib.rs:40, cli main.rs:36/279/314), `PodmanImageProbe` (image_probe.rs:25,
lib.rs:43, baker.rs:19/190, cli), `PodmanNetworkProbe` (lib.rs:338-352, cli),
`PodmanProvisioner` (provisioner.rs:26, lib.rs:45, cli), `PodmanSpawner`
(spawner.rs:304, executor/localpodman.rs:53, all spawner/* docs),
`Podman` (`SubstrateClass::Podman`, provisioning-model lib.rs:243).

**`provisioning_podman` consumer refs (who depends on the adapter crate):**
dashboard `routes/briefs.rs:264`; infra `runtime_registry.rs:79` (doc-only);
runtime `bin/orchestrator.rs:315`, `executor/localpodman.rs:8/187/866`,
`reaper_redis.rs:299/634`, `daemon_resume.rs:547`, `spawner/member.rs:6`;
cli `main.rs:34`.

**Crates with podman tokens in DOC only (no literal, no `Podman*` type):**
`orchestrator-types` (kernel — 9 doc tokens), `provisioning` (engine — ~25
doc tokens), `provisioning-model` (`Podman` variant + doc), `provisioning-secrets`
(lib.rs:8 doc), `agentry-role-runtime` (5 doc tokens), `orchestrator-infra`
(1 doc link).

**Cargo dependency edges checked:** `orchestrator-types`→provisioning-model
only; `provisioning`→types+model (no -podman); `provisioning-podman`→types+
provisioning+model+redis+reqwest (all inward, no daemon back-dep);
`orchestrator-runtime`→provisioning+model+-podman;
`orchestrator-dashboard`→-podman (direct); `orchestrator-infra`→none podman.

**Fences read:** `arch-ban-podman-outside-spawner.cypher` (two-home
containment), and the existence of `arch-ban-nonpodman-runtime-literal`,
`arch-ban-execution-tokens-outside-executor`, `arch-ban-inline-brief-label`,
`arch-ban-inline-container-name`.

**Composition root:** `orchestrator-runtime/src/bin/orchestratord.rs:165-193`
(`build_executor`, data-driven `match cfg.substrate_class`).
