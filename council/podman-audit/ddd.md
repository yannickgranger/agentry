# Podman insulation — DDD lens (Phase 1: ground evaluation)

Diagnostic only. Facts + per-finding verdict. No cure.

## The two contexts the specs declare (the ruler I measure against)

- **Provisioning** (`specs/concepts/provisioning.md` H1): owns *assembling and
  verifying the per-brief execution environment at bootstrap / redeploy / spawn,
  **before** work runs* — the durable substrate (redis/meili/net/images/bake),
  expressed infra-agnostic. Explicitly **"owns no running-state repair"** and is
  **"Distinct from the Reconciler"** (running-state) and from any per-brief work.
- **Spawner** (`specs/concepts/spawner.md` H1, renamed from `execution.md`): owns
  *running a single role inside a container substrate* — spawn, stdin bundle, event
  stream, permit enforcement, inter-role messaging, outcome collection. Customer of
  briefing/registry/permits; supplier of outcome.

These are **two distinct bounded contexts by the specs' own H1 prose + "Distinct
from" callouts.** Provisioning = *assemble the environment before work*. Spawner =
*run the work*. The reap/liveness/abort of an in-flight brief's agent container is
running-state management of work — Spawner-side by the H1 definitions, NOT
Provisioning (which "owns no running-state repair").

The whole audit reduces to one question: **does the code's podman surface respect
that line, or does it smush the two contexts into one crate and split one context
across two crates?** It does both.

---

### `provisioning-podman` crate houses TWO bounded contexts' adapters
- WHERE: `crates/provisioning-podman/src/` — `{provisioner,container,network_probe,image_probe,baker,battery,converge,redis_*,lock_probe,runner}.rs` (Provisioning) **vs** `{agent_lifecycle,workload}.rs` (per-brief Execution)
- IS: The crate's `lib.rs` self-declares *"the local-podman-substrate adapter for the **Provisioning** bounded context"*. Yet `agent_lifecycle.rs`'s own module docstring says it realises *"the per-brief AGENT-container OPERATIONAL surface … the daemon names brief/container INTENT through the **reaper + executor ports**"*, and `workload.rs` realises *"a per-brief `Batch`'s declared member … behind the **Executor** port."* Reaper + Executor are Spawner/Execution-context ports (`spawner.md ## Executor`, `brief_lifecycle.md ## ReaperSink`), not Provisioning ports (`Provisioner`/`*Probe`/`Baker`).
- VERDICT: context-blur
- WHY: One crate is the realisation home for **two** bounded contexts. The crate name + `lib.rs` H1 name only one (Provisioning); the second (per-brief Execution) is a silent stowaway. A DDD adapter crate should realise the ports of **one** context. The `agent_lifecycle.rs` docstring even has to *narrate* the boundary it is violating ("Distinct from container.rs … Distinct from workload.rs") — the prose is doing the work the crate boundary should.

### `agent_lifecycle.rs` is consumed exclusively by the Execution context
- WHERE: consumers of `reap_brief_containers` / `check_container_running` / `terminate_container` / `stop_all_brief_containers` — `reaper_redis.rs:299,634`, `daemon_resume.rs:547`, `orchestrator-dashboard/routes/briefs.rs:264` (kill), `executor/localpodman.rs:866` (abort), `bin/orchestrator.rs:315` (abort-all)
- IS: Every caller is a daemon per-brief-lifecycle site (reaper, boot reattach, dashboard kill, executor abort signal, shutdown sweep). **Zero** Provisioning-context caller. The module lives in the Provisioning adapter crate but no Provisioning code calls it.
- VERDICT: mis-homed
- WHY: A DDD context owns the concepts its own behaviour needs. The owning context of "reap/probe/terminate a brief's running agent container" is whichever context *consumes* it — here, uniformly Execution/Spawner (`reaper` + `executor` ports). It is physically located in a context that never uses it. Context membership follows the consumer, and the consumer is one context away.

### Per-brief container *realisation* is split across two crates — the "uniform" claim is crate-fractured
- WHERE: argv built in `provisioning-podman/src/workload.rs::container_run_args` (member) + `orchestrator-runtime/src/spawner/command.rs::build_run_command` (primary worker); argv **executed** in `orchestrator-runtime/src/spawner/member.rs` (`podman run`/`rm -f`/`port`/`inspect`/`logs`) and `spawner.rs`/`event_loop.rs` (`podman stop`/`kill`)
- IS: `workload.rs` builds *everything after the leading `podman`* but **holds no `podman` literal** — the literal is prepended by `member.rs` in the *other* crate. The primary worker's argv is built entirely in `command.rs` (other crate) with its own `Command::new("podman")`. `workload.rs`'s docstring asserts *"realisation is uniform … the only real distinction is interaction"* — yet the member realisation and the primary realisation live in **different crates**, and the member's argv-build and argv-exec live in different crates.
- VERDICT: context-blur (one concept — "realise a declared ContainerSpec on podman" — fractured across the Provisioning-named crate and the Spawner module)
- WHY: A single bounded-context concept ("realise a per-brief declared container on the substrate") is the published language of one context, but its realisation is sawn in half: the *pure argv transform* sits in `provisioning-podman`, the *process invocation* sits in `orchestrator-runtime/spawner`. The doctrine the workload.rs comment cites ("realisation is uniform") is contradicted by the crate topology — primary and member are NOT realised uniformly; they are realised in two crates by two code paths that merely happen to agree on flags.

### The `reconcile` homonym across the two contexts
- WHERE: `provisioning-podman/src/provisioner.rs` `PodmanProvisioner::ensure_*` ("reconciles the durable substrate toward the declared `SubstrateSpec`") **vs** `orchestrator-runtime/src/executor/localpodman.rs:149` `reconcile_members` ("reconcile the role's declared members")
- IS: "reconcile" names two different operations in two contexts: Provisioning reconciles long-lived **substrate services** (idempotent converge-to-declared-state at bootstrap/redeploy); Execution `reconcile_members` reconciles **per-brief members** (render the Batch, spawn each member, await readiness, tear down on drop) for the lifetime of one dispatch.
- VERDICT: red-flag (homonym — same verb, two contexts, no "Distinct from" callout binding them)
- WHY: DDD treats a word used by two contexts as a homonym requiring an explicit boundary callout, else readers conflate them. Provisioning's `reconcile` is the steady-state substrate loop ("owns no running-state repair" only in the sense of brief-state — substrate services it DOES keep); Execution's `reconcile_members` is a one-shot per-brief assembly+teardown. They share only the word. Today nothing in the specs marks them distinct.

### The `Container*` declared family is clean; `ContainerHandle` is correctly-placed shared infra (REVISED — clean-arch challenge accepted)
- WHERE: `provisioning-model/src/lib.rs` `ContainerSpec` (1025), `ContainerProbe` (1220) — declared, owned by Provisioning model. **vs** `spawner.md ## ContainerHandle` (a dashboard-facing running-container ref the spec lists) **vs** `orchestrator-infra/src/runtime_registry.rs:19-23` `pub struct ContainerHandle { container_name, workspace_path }`
- IS: `ContainerSpec`/`ContainerProbe` are pure declarative value objects in `provisioning-model`, consumed by both the Provisioning adapter and the Execution member-spawn — a shared **declared** language, correctly homed in the model leaf. `ContainerHandle` (infra) carries NO podman/runtime type — backend-neutral `{ container_name, workspace_path }`. Its module doc (`runtime_registry.rs:3-4`) states the infra placement is DELIBERATE: *"Lives in infra (not runtime) so the dashboard can address running containers without dragging in the daemon monolith"* — daemon writes via `RegistrationGuard`, dashboard reads via `registered_container_name`.
- VERDICT: `ContainerSpec`/`ContainerProbe` = correct (declared value objects, shared kernel of the provisioning model). `ContainerHandle` = low-severity ownership tension, NOT a podman leak (resolved with clean-arch — two compatible lens-truths).
- WHY: The declarative `Container*` family is doctrine-correct: a value object in the model leaf, referenced (not redefined) by both adapters — a Shared Kernel, not duplication. For `ContainerHandle`, clean-arch and I converged on a non-contested two-truth reading (both verified against the tree): **(DDD truth)** `spawner.md ## ContainerHandle` (line 61) explicitly assigns the concept to the **Spawner** bounded context ("held in a process-wide registry inside the spawner"), yet the struct is *defined* in `orchestrator-infra` — so the owning context does not define its own type; that is a real ownership/home tension. **(clean-arch truth)** the infra *placement* is dependency-rule-correct: the type carries no runtime token and is homed low precisely so neither high-level crate (daemon, dashboard) depends on the other — Shared-Kernel-in-the-lower-ring. Both hold; they do not collide. **Crucially, both lenses agree it carries no podman/runtime literal, so it is ADJACENT to the podman charter, not a podman-insulation leak** — it is logged as the resolved cross-challenge, not as a podman finding, and is NOT one of the code-confessed relocations (its doc carries no "moves to" note; the doc *justifies* the infra home). The genuine `Container`-family observation that survives: the WORD "Container" spans the declared model (`ContainerSpec`/`ContainerProbe`), the infra registry (`ContainerHandle`), and the Execution classifier (`ContainerLiveness`, `reaper_ports.rs`) — three contexts, but each names a DISTINCT concept (declared shape / running-handle / liveness verdict) with no redefinition, so it is disambiguated-homonym, not blur.

### The `Workload` declared language is owned by Provisioning model and correctly referenced by Execution
- WHERE: `provisioning-model/src/lib.rs:763` `pub enum Workload { Service, Batch }`; produced by `provisioning/src/render.rs::render` → `Workload::Batch`; consumed by `executor/localpodman.rs:166` and `spawner.rs:376`
- IS: `Workload` (Service vs Batch) is a declarative value object in the model leaf. `render` (the Provisioning engine) produces a `Batch`; the Executor consumes it to spawn members. The producer is Provisioning, the consumer is Execution, across the `render` seam.
- VERDICT: correct
- WHY: This is the one clean context-map relationship in the whole surface: Provisioning (upstream) publishes `Workload` as declared data; Execution (downstream) is a **Conformist/Customer** consuming `render`'s output. The arrow points the right way (Execution depends on the provisioning model, not the reverse). The blur is NOT here — it is that the *realisation* of that consumed `Workload` is the thing split across crates (finding 3).

### Provisioning's legitimate podman surface is internally coherent
- WHERE: `provisioner.rs` (composes), `container.rs` (service containers), `network_probe.rs`, `image_probe.rs`, `baker.rs`, `battery.rs`, `converge.rs`, `redis_conf.rs`, `redis_trio.rs`, `lock_probe.rs`, `runner.rs`
- IS: These realise the engine ports `Provisioner` / `NetworkProbe` / `MeiliProbe` / `RedisProbe` / `MarkerProbe` / `Baker` for the *durable substrate*. `provisioner.rs` carries no `"podman"` literal (composes the sibling surface files); `container.rs`'s docstring explicitly distinguishes itself from the agent-container lifecycle.
- VERDICT: correct (this subset IS the Provisioning bounded context's podman adapter, properly scoped)
- WHY: This is what `provisioning-podman` *claims* to be in its `lib.rs` H1 — the local-podman adapter for Provisioning. Bootstrap/redeploy substrate assembly, infra-agnostic ports realised by one runtime. No context-blur within this subset. The disease is that the crate ALSO contains the Execution-context `agent_lifecycle.rs` + `workload.rs` that do not belong to this context.

### Consumers reach the adapter by CRATE NAME, not through a port — the published-language boundary is wrong (cross-lens: solid, clean-arch)
- WHERE: `orchestrator-dashboard/routes/briefs.rs:264` (`provisioning_podman::terminate_container`), `reaper_redis.rs:299,634`, `daemon_resume.rs:547`, `bin/orchestrator.rs:315`, `executor/localpodman.rs:187,866`
- IS: Six daemon + dashboard call sites reach the per-brief lifecycle ops as **crate-level free functions** (`terminate_container` / `check_container_running` / `reap_brief_containers` / `stop_all_brief_containers` / `container_run_args`), naming the concrete `provisioning_podman` crate — NOT going through the `Executor` / `ReaperSink` ports. The dashboard even carries a direct `provisioning-podman` path dep. clean-arch's frame: "literal-containment was achieved; dependency-inversion was not."
- VERDICT: context-blur (context-mapping defect)
- WHY: A bounded context's published language to its consumers should be its **ports**, not its adapter's crate identity. Here the consumers' integration seam IS the adapter crate name — `provisioning_podman::terminate_container`. A `NomadExecutor` cannot satisfy a call that names `provisioning_podman::*`. So the Execution context's running-state ops are coupled to one backend's crate at the call site, regardless of the clean `Executor` port existing one layer over. From DDD this is the same disease as the smush, seen from the consumer side: the wrong thing (a concrete crate) is the integration boundary. The dashboard reaching `terminate_container` directly *also* means "deliver SIGTERM to a brief's container" has two homes — the `Executor::signal(Abort)` port path AND the bare concrete fn — with no single owning context. (Surfaced independently by solid §abort-bypass + clean-arch §port-bypass.)

### The Provisioning engine's ports speak the adapter's dialect — ubiquitous-language contamination (cross-lens: clean-arch)
- WHERE: `provisioning/src/lib.rs:451,471,478-483` (`DnsResolution::NetworkMissing` doc "The podman network itself does not exist"; `NetworkProbe` doc "podman-network I/O boundary"), `render.rs:16-19` ("the podman spawn path"); kernel `orchestrator-types/src/{executor,workspace,role,role_precondition}.rs` (~9 doc tokens reasoning about "the podman backend")
- IS: The engine (`provisioning`) and kernel (`orchestrator-types`) carry NO podman code or dependency edge — but their abstract ports are *documented* in podman vocabulary. `DnsResolution::NetworkMissing` is a backend-neutral port variant whose doc says it means the *podman* network is absent; `NetworkProbe` is named in prose as "the podman-network boundary."
- VERDICT: context-blur (ubiquitous language)
- WHY: A bounded context's ubiquitous language must be backend-neutral — that is what makes it the *abstraction*. When the Provisioning engine's own port docs reason about "the podman network," the abstract context is thinking in its first adapter's dialect. A K3s adapter resolving the same `NetworkProbe` has no "podman network," yet the engine's type tells it there is one. The dependency rule holds (no edge); the *ignorance* the boundary exists to protect does not — the abstraction has absorbed one implementor's mental model into its identity. This is the prose-altitude twin of the structural smush. (clean-arch surfaced this first; from the DDD lens it is a ubiquitous-language defect, not only a doc-hygiene one.)

### Two code-confessed unfinished relocations — the boundary is declared but the keystone never landed
- WHERE: (a) `arch-ban-podman-outside-spawner.cypher` — spawner exemption "TRANSITIONAL … relocates into `provisioning-podman` at the §722 S3 keystone"; (b) `orchestrator-runtime/src/executor.rs:5-6` — "The podman adapter `LocalPodmanExecutor` still lives here; it moves to `provisioning-podman` in Phase 2"
- IS: Two separate sites in the tree each document an intended-but-unexecuted relocation toward a single coherent adapter: the spawner podman literals (→ provisioning-podman), and the `LocalPodmanExecutor` adapter (→ provisioning-podman). Neither has landed. (My first pass listed `ContainerHandle`-in-infra as a third; clean-arch's challenge corrected that — its infra home is deliberate and its doc carries no "moves to" confession, so it is NOT an unfinished relocation.)
- VERDICT: red-flag (the pattern itself)
- WHY: Individually each is a transitional note; together they are one diagnosis — the *intended* bounded-context boundary (one podman adapter owning all per-brief Execution realisation) is described twice by the code itself and realised zero times. Both confessions name the same destination crate and the same keystone (§722 S3 / "Phase 2") that was never cut. The smush is not an oversight the council discovered — it is a known, multiply-documented, in-flight state the tree has been sitting in.

### The `arch-ban-podman-outside-spawner` fence ratifies the blur as "transitional"
- WHERE: `.cfdb/queries/arch-ban-podman-outside-spawner.cypher` exemptions
- IS: The fence exempts BOTH `provisioning-podman/src/` AND `orchestrator-runtime/src/spawner(/<file>)?.rs`, and its own prose admits the spawner exemption is *"TRANSITIONAL — relocates into `provisioning-podman` at the §722 S3 keystone, when this exemption retires."* So the code itself records that the `podman` literal is currently in two crates and the consolidation is unfinished.
- VERDICT: red-flag (the boundary is declared-but-unfinished; the fence encodes the smush as a known-transitional state)
- WHY: From the DDD lens the fence is an honest confession: there is no single adapter that owns "podman." There are two literal-bearing homes (the Provisioning adapter crate and the Spawner module), and the rule keeps both legal. A bounded context's runtime adapter should be one place; the fence's own comment says it is two, pending a keystone that has not landed.

---

## Context-map summary (who depends on whom)

```
provisioning-model (declared VOs: Workload, ContainerSpec, ContainerProbe, SubstrateClass)
        ▲                                   ▲
        │ (declares)                        │ (declares)
provisioning (engine: render→Batch,    provisioning (ports: Provisioner, *Probe, Baker)
   ports)                                    ▲
        ▲                                    │ realises (Provisioning context — CORRECT)
        │ consumes render output      provisioning-podman/{provisioner,container,
orchestrator-runtime (Execution):       network_probe,image_probe,baker,…}
   executor::localpodman, spawner/*          │
        │                              …AND ALSO realises (Execution context — MIS-HOMED):
        │ calls into ───────────────▶  provisioning-podman/{agent_lifecycle, workload}
        │
   holds its OWN podman literals (spawner.rs, command.rs, member.rs, event_loop.rs)
   for the SAME per-brief realisation → the Execution context's podman surface is
   SPLIT between provisioning-podman (argv build, lifecycle ops) and
   orchestrator-runtime/spawner (argv exec, teardown).
```

**The disease in one sentence:** there are two bounded contexts (Provisioning =
assemble-substrate-before-work; Execution/Spawner = run-the-brief), but only one is
named on the crate; the second context's podman realisation is smushed *into*
`provisioning-podman` (`agent_lifecycle.rs`, `workload.rs`) **and simultaneously
split back out** into `orchestrator-runtime/spawner` (the literal-bearing exec +
teardown), so the Execution context owns no single coherent podman adapter and the
Provisioning crate owns code no Provisioning caller uses.

---

## COVERAGE

Every podman site examined, by file:

**provisioning-podman/src/ (10 prod literal-bearing or Podman-identifier files):**
- `lib.rs` — crate H1 ("Provisioning adapter"), re-exports both contexts' surfaces; SENTINEL consts (Provisioning). [substrate-correct re-exports + blur via agent_lifecycle/workload re-export]
- `agent_lifecycle.rs` — `check_container_running`/`reap_brief_containers`/`terminate_container`/`stop_all_brief_containers` (podman ps/kill/stop). [MIS-HOMED — Execution context]
- `workload.rs` — `container_run_args`/`container_base_args` (member argv, no literal). [context-blur — Execution realisation in Provisioning crate]
- `provisioner.rs` — `PodmanProvisioner` (composes, no literal). [correct — Provisioning]
- `container.rs` — `container_exists`/`container_start`/`run_detached` (service containers). [correct — Provisioning]
- `network_probe.rs` — network create/exists. [correct — Provisioning]
- `image_probe.rs` — `PodmanImageProbe`, i1/i2 image verify. [correct — Provisioning]
- `baker.rs` — `PodmanBaker`, `containerfile_for`, `run_bake_all`. [correct — Provisioning]
- `battery.rs`/`converge.rs`/`redis_conf.rs`/`redis_trio.rs`/`lock_probe.rs`/`runner.rs` — verify battery + converge + redis trio + host probes. [correct — Provisioning]

**orchestrator-runtime/src/ (Execution context podman literals + identifiers):**
- `spawner.rs` — `teardown_container` (podman kill/stop, lines 224/244/271), `PodmanSpawner`, `container_name`; consumes `Workload::Batch`. [Execution literal home — the unfinished keystone]
- `spawner/command.rs` — `build_run_command` `Command::new("podman")` (line 86) for the primary worker argv. [Execution — split realisation, primary path]
- `spawner/member.rs` — `podman run`/`rm -f`/`port`/`inspect`/`logs` (107/148/172/193/326/347), `spawn_member`, `MemberGuard::drop`. [Execution — split realisation, member exec path]
- `spawner/event_loop.rs` — `podman stop` on permit-violation (174) + wall-clock (303). [Execution]
- `executor/localpodman.rs` — `LocalPodmanExecutor` (Executor port adapter), `reconcile_members` (reconcile homonym), `terminate_container` abort (866). [Execution — the port adapter that calls into provisioning-podman]
- `reaper_redis.rs` — consumes `check_container_running`/`reap_brief_containers` (299/634). [Execution consumer]
- `daemon_resume.rs` — consumes `check_container_running` (547). [Execution consumer]
- `bin/orchestrator.rs` — consumes `stop_all_brief_containers` (315). [Execution consumer]
- `reaper_ports.rs` — `ContainerLiveness` enum (the classified verdict over `RunningCheck`). [Execution — port]

**orchestrator-infra/src/:**
- `runtime_registry.rs` — `ContainerHandle` struct + `registered_container_name`. [correct — backend-neutral shared infra, deliberately low-homed; REFERENCED by Spawner, not a mis-home. Verdict revised per clean-arch challenge.]

**orchestrator-dashboard/src/:**
- `routes/briefs.rs` — consumes `terminate_container` (264, kill). [Execution consumer]
- `routes/views.rs` — `<option value="podman">` form value (fence structural false-positive). [not a process call]

**provisioning-model/src/lib.rs:**
- `Workload` (763), `ContainerSpec` (1025), `ContainerProbe` (1220), `DeclaredContainerSpec` (685), `SubstrateClass`, `ImageRef`, `MountSpec` — declared value objects. [correct — Provisioning model leaf; shared-kernel declared language]

**provisioning/ (engine) + orchestrator-types/ (kernel) — DOC-only podman tokens (no code, no edge):**
- `provisioning/src/lib.rs` (`DnsResolution::NetworkMissing`, `NetworkProbe` docs), `render.rs` — ~25 doc tokens reasoning about "the podman network / spawn path". [context-blur — ubiquitous-language contamination]
- `orchestrator-types/src/{executor,workspace,role,role_precondition,event,recon}.rs` — ~9 doc tokens reasoning about "the podman backend". [context-blur — ubiquitous-language; dependency edge clean]
- `orchestrator-runtime/src/executor.rs:5-6` — module doc confesses `LocalPodmanExecutor` "moves to provisioning-podman in Phase 2". [red-flag — confessed relocation #2]

**Fences:**
- `arch-ban-podman-outside-spawner.cypher` — two-crate exemption, self-declared transitional. [red-flag — confessed relocation #1]
- `arch-ban-nonpodman-runtime-literal.cypher` — disjoint sibling banning other brands. [correct — closes the asymmetry]
