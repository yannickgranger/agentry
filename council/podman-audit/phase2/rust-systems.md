# Phase 2 — rust-systems lens: the correct CRATE topology (constructive)

Constructive target through the crate-granularity / Cargo-edge lens. Designed toward the
IaC-ideal, NOT to match accumulated cruft. Every edge below was verified against the actual
`Cargo.toml` files in this worktree (see **Verified ground truth** at the end); no edge is
asserted unchecked.

---

## TARGET — the correct crate topology

The defect, restated in crate terms: **the per-brief Execution adapter has no crate identity.**
It is forked across three homes — `provisioning-podman/{agent_lifecycle,workload}.rs` (a
substrate crate it does not belong to), `orchestrator-runtime/src/spawner/*` (12 literals inside
the high-level daemon crate), and `orchestrator-runtime/src/executor/localpodman.rs` (a *module*,
not a crate). The `Executor` port is clean and kernel-resident; its *realisation* is scattered.

The target gives the per-brief podman Execution adapter **one crate**, draws **one** podman
boundary per concern, and makes every consumer reach it **through a port**, never by crate name.

```
                       ┌─────────────────────────────────────────────┐
KERNEL (no infra)      │ orchestrator-types                          │
                       │   Executor (+ observe + RunSignal::Retire)  │
                       │   FleetObserve (reconciler's H3 fleet read) │  ← ports + domain types
                       │   RoleSpec + RunHandle + RunRef + RunOutcome │
                       │   EventStream  (RunRef = brief-free ref)     │
                       │   ReaperSink / lifecycle ports (backend-neutral, F6)
                       └───────────────┬──────────────┬──────────────┘
                                       │              │
                          ┌────────────┘              └─────────────┐
                          ▼                                          ▼
              provisioning-model  (zero-dep leaf: ContainerSpec,    (kernel deps only)
                                   Workload, SubstrateClass, …)
                          ▲   ▲
                          │   │
ENGINES (pure, ports)     │   └──────────────┐
                  provisioning                │
                  (Provisioner, render(),     │
                   ProvisionCheck; NO -podman) │
                          ▲                    │
                          │                    │
ADAPTERS (concrete, one   │                    │
podman boundary each)     │                    │
        ┌─────────────────┴───────┐   ┌────────┴────────────────────────────┐
        ▼                         ▼   ▼                                     │
  provisioning-podman      execution-podman  (NEW)                          │
  SUBSTRATE adapter only:  per-brief EXECUTION adapter:                     │
  PodmanProvisioner,       LocalPodmanExecutor (impl Executor:             │
  PodmanBaker, redis_*,      dispatch/events/signal/await + observe)        │
  network/image/lock       + the spawner tree (command/member/env/         │
  probes, battery,           mounts/event_loop/provisioning members)        │
  converge_substrate       + agent_lifecycle/workload realisation          │
  Implements substrate     + a FleetObserve impl (the reconciler's H3      │
  ports only.                fleet-set read)                               │
                           Implements TWO ports — Executor (per-brief) +   │
                           FleetObserve (fleet-set, reconciler ctx) +       │
                           ReaperSink — sharing ONE private `podman ps`    │
                           helper. Two ports, two contexts, one mechanism. │
        │                         │                                        │
        └──────────┬──────────────┘                                        │
                   │                                                       │
COMPOSITION ROOTS  ▼                                                       ▼
        provisioning-cli                          orchestrator-runtime (daemon core)
        (substrate root: battery,                 (per-brief root: build_executor selects
         converge — substrate-podman)              execution-podman from substrate_class;
                                                    daemon names NO concrete adapter)

        orchestrator-dashboard  → depends on orchestrator-types ONLY for the abort path
                                   (consumes Executor::signal, NOT provisioning_podman::*)
```

**Two podman adapter crates, by REASON-TO-CHANGE, not by mechanism:**

- **`provisioning-podman`** — the *substrate* adapter. Assembles + verifies the durable
  pre-work substrate (redis trio / meili / network / images / bake / battery / converge).
  Changes when the substrate model changes. Implements the substrate-side ports
  (`Provisioner`, the `*Probe` family). **No per-brief Execution code.**
- **`execution-podman`** (NEW) — the *per-brief Execution* adapter. Realises one in-flight
  brief's role container: dispatch → tail → permit → reap. Owns ALL per-brief podman
  literals (`podman run`/`stop`/`kill`/`rm`/`port`/`inspect`/`ps`). Changes when the
  Execution model changes. Implements the (widened) `Executor` port, the `ReaperSink`/
  liveness ports, AND the podman realisation of the topology-reconciler's `ActualTopology`
  observe read. **This is the crate the ledger says does not exist today.**

Both shell `podman`, but that is *mechanism*, not *reason* — SRP at crate granularity (the
F1 finding) is satisfied only by splitting on reason. A future `provisioning-nomad` and a
future `execution-nomad` would be two crates for the same two reasons.

---

## The five questions — answered toward the ideal

### Q1 — Where does the per-brief Execution podman adapter live?

**A NEW crate, `execution-podman`, that folds the `spawner/*` tree out of
`orchestrator-runtime` AND pulls `agent_lifecycle.rs`/`workload.rs` out of
`provisioning-podman`.** It owns `LocalPodmanExecutor` (today a *module* in the daemon, with
no crate identity — ledger crate-axis), the whole `spawner/*` tree
(`command/member/env/mounts/event_loop/provisioning`), the per-brief realisation
(`agent_lifecycle`, `workload`), and the daemon-operational ops (reap/liveness/terminate).

**WHY (crate-systems):**
- **Crate identity = test-scoping + change-reason granularity.** `quality-mech` scopes
  compile+test to the closure of CHANGED CRATES (RFC-runtime-crate-topology §1 P-2). With
  the Execution adapter smushed into `provisioning-podman`, an Execution-only change recompiles
  the substrate crate AND every substrate dependent; with it inside `orchestrator-runtime`, an
  Execution-only change recompiles the 25.9k-LOC daemon + 4 binaries + 145 test files. A
  dedicated crate makes the Execution adapter the unit of compile and change it actually is.
- **It removes the daemon→`provisioning-podman` Execution coupling.** Today
  `orchestrator-runtime → provisioning-podman` exists (`Cargo.toml:34`) *only* because the
  daemon reaches the Execution free fns and `container_run_args`. Folding Execution into its
  own crate lets the daemon depend on `execution-podman` for the *adapter selection at the
  root only*, and (per Q3) reach it through a port everywhere else.
- **It is a true workspace leaf** below `orchestrator-runtime`, so the move removes no dep
  edges from the daemon's own compile — it only *adds* a leaf the root wires. Same shape the
  topology-reconciler RFC confirmed for its own crate (H6: "a new leaf crate … below
  `orchestrator-runtime`, consumed by the daemon at its composition root").

The OBSOLETE provisioning RFC's §3.5/§7 move ("`LocalPodmanExecutor` + `PodmanSpawner` +
spawner tree MOVE → `provisioning-podman`") is the **wrong target** — it folds Execution INTO
the substrate crate, re-committing F1. The IaC-ideal separates them.

### Q2 — Is `provisioning-podman` one adapter or two? What does its scope/name become?

**It is TWO adapters today, and the target makes it ONE.** After the Q1 fold,
`provisioning-podman` keeps only `{provisioner, container, network_probe, image_probe, baker,
battery, converge, redis_conf, redis_trio, lock_probe, runner}.rs` — the substrate adapter,
one reason to change. `agent_lifecycle.rs` + `workload.rs` leave for `execution-podman`.

**Name:** `provisioning-podman` is then **correct and screaming** — it is exactly the podman
realisation of the `provisioning` engine's substrate ports, nothing more. No rename needed
(the name was never wrong; it was over-stuffed). The scope contracts to match the name.

**WHY:** SRP at crate granularity (F1) is the binding rule. A crate with two change-reasons
grouped by shared *mechanism* (both shell podman) is the textbook CCP violation. The substrate
adapter and the Execution adapter version, compile, and ship on independent clocks; they must
be independent compilation units.

### Q3 — What is the per-brief operational seam (so a NomadExecutor satisfies it)?

**Widen the existing `Executor` kernel port with a run-scoped `observe(handle) -> Liveness`
method + a `RunSignal::Retire` variant; do NOT mint a new per-brief operational port — and
EVERY consumer binds to that port, never to a crate.** F5 is the root defect: six+ sites call
crate-level free fns (`terminate_container`, `check_container_running`, `reap_brief_containers`,
`stop_all_brief_containers`, `container_run_args`) — verified at `dashboard/routes/briefs.rs:264`,
`reaper_redis.rs:299/634`, `daemon_resume.rs:547`, `bin/orchestrator.rs:315`,
`executor/localpodman.rs:187/866`. None is a `dyn` boundary; a `NomadExecutor` cannot satisfy
`provisioning_podman::terminate_container`.

The crate-systems translation of the fix:
- **Abort/terminate/retire** rides `Executor::signal(RunSignal)` — `Abort` exists; add
  `Retire` (the surviving H4-(b) need). The dashboard's bare
  `provisioning_podman::terminate_container` call is replaced by the injected
  `Arc<dyn Executor>`; the dashboard's **direct `provisioning-podman` path dep is deleted**
  (the F5 verified `orchestrator-dashboard → provisioning-podman` edge goes away — dashboard
  depends on `orchestrator-types` for the port + gets the `Arc<dyn Executor>` handle).
- **Per-brief liveness/reap** rides `Executor::observe(handle) -> Liveness` (three-valued:
  `Live | Gone | Uncertain`). `check_container_running`/`reap_brief_containers` become its
  podman realisation inside `execution-podman`; the batch reap is a fold-over-handles loop in
  the daemon over single-run `observe`/`signal(Retire)` calls, not a port method (keeps the
  port single-run-shaped per RFC-substrate R2).
- **Brief-free addressable identity — a NEW kernel type `RunRef` (clean-arch's catch,
  verified).** `RunHandle = {brief_id, agent_id, container_name}` is **brief-keyed**
  (`role_spec.rs:52`, verified), but two sweep/surplus paths act on containers the daemon
  holds NO `RunHandle` for: the operator `abort --all` (`bin/orchestrator.rs:315`,
  `stop_all_brief_containers` — "stop every container labelled `agentry.brief`", verified) and
  the reconciler's `ActualTopology` surplus retire (an instance predating any tracked brief).
  So `signal(Retire)` (and the reconciler's observe port) must accept a brief-free,
  backend-opaque **`RunRef`** the observe surface yields — a new top-level `pub` type in
  `orchestrator-types`, distinct from `RunHandle`. It rides the **`execution-podman →
  orchestrator-types`** edge (the adapter realises both `RunHandle`-keyed and `RunRef`-keyed
  retire). This is a kernel TYPE addition, not a new crate or edge.

**The resolution (lead synthesis in `target.md`, which I adopt): the 5 free fns split by SCOPE
into THREE surfaces, TWO contexts, ONE adapter crate, ONE private `podman ps` helper.** This
is sharper than my draft's two-port framing — the brief-set reap is a distinct third scope, not
the run-scoped bucket. Verified signatures decide the split:

- **Run-scoped** (caller holds one pre-formed key) → **widen `Executor`**.
  `check_container_running(name: &str) -> RunningCheck` (`agent_lifecycle.rs:56`, verified —
  the reaper passes `container_name(agent_id)` at `reaper_redis.rs:299`) → `observe(handle) ->
  Liveness`; `terminate_container(name, sig)` → `signal(handle, Abort|Retire)`. Execution
  context, `RunHandle`-keyed.
- **Brief-set-scoped** (discovers a SET by the Execution context's OWN `agentry.brief` label,
  no handle) → an **Execution-context reap surface**, NOT the reconciler's port.
  `reap_brief_containers(brief_label: &str) -> Vec<String>` (`agent_lifecycle.rs:92`, verified —
  enumerates one brief's N members) and `stop_all_brief_containers() -> Vec<String>`
  (`agent_lifecycle.rs:154`, the operator `abort --all` at `bin/orchestrator.rs:315`, verified).
  Shape: discover → `RunRef[]` → `signal(RunRef, Retire)` per member.
- **Fleet-set-scoped** (the standing-role headcount by `agentry.fleet`/`agentry.role`/version —
  does not exist today) → the reconciler's OWN §9-H3 `FleetObserve::observe_set(scope) ->
  {count, RunRef[]}`, UNCHANGED. Reconciler context.

**Why the brief-set reap stays Execution-owned (the DDD line that holds):** it reads the
Execution context's own `agentry.brief` label, NOT `agentry.fleet`/`agentry.role`. Folding it
onto the reconciler's `FleetObserve` would invert ownership (Execution depending on the
reconciler's port) AND conflate two label vocabularies. This honors topology-reconciler §9-H3
verbatim ("the reaper is per-known-brief liveness, NOT a running-SET read"). I **withdraw my
draft's two-port framing** — the brief-set scope is a real third surface, Execution-owned.

**One adapter, one mechanism:** all three surfaces realise in `execution-podman` off ONE
private `podman ps` helper — so the crate-graph instinct ("one podman realisation") is
preserved at the *mechanism* level while the *port* boundaries stay split by scope/context.
The reaper (Execution) NEVER depends on the reconciler's port — no ownership inversion, and my
Cargo graph is unaffected (all ports in `orchestrator-types`, all realised in
`execution-podman`).

**WHY (crate-systems):** literal-containment (#2187) put the literals in one place but left
the *crate-name* dependency — the callers still name the concrete crate, so the back-edge
`{dashboard, daemon} → provisioning_podman::<free fn>` is a hard Cargo+API coupling no second
backend can satisfy. Inverting it to the (widened) `Executor` port means the only crate that
names `execution-podman` is the **composition root** (`build_executor` in `orchestratord.rs`),
which constructs the `Arc<dyn Executor>` from `substrate_class` and injects it. Every other
consumer depends on `orchestrator-types` (the port), not on any `*-podman` crate. That is the
Zone-of-Pain exit at the dependency-graph level: the concrete crate stops being depended-upon
by 3 crates via concrete edges. A `NomadExecutor` satisfies the operational seam by
implementing the SAME `Executor` trait it must already implement (`observe = nomad alloc
status`, `signal(Retire) = nomad alloc stop`) — zero new daemon/engine/kernel edges.

### Q4 — How does the abstraction stop speaking podman (F6)?

This is a kernel/engine *crate-content* question, not a new-crate question: the leak is doc/
contract tokens inside crates that must stay backend-neutral.
- **Kernel `orchestrator-types`** (`executor.rs:8-9`) must carry zero migration-plan / podman
  prose; the `ReaperSink` contract (`reaper_ports.rs`, one ring below the kernel) must say
  "the configured Executor backend kills the run", not "kill any running **podman**
  containers"; lifecycle ports drop podman vocabulary.
- **Engine `provisioning`** ports (`DnsResolution::NetworkMissing`, `NetworkProbe`) must
  describe "the substrate network", not "the **podman** network".

**WHY (crate-systems):** the `arch-ban-podman-outside-spawner` fence matches only the
`'podman'` *string literal*, so doc tokens slip through — and a doc token inside the kernel
crate is a latent coupling: it tells the next coder the kernel *knows* the backend, which
licenses a real edge later. The crate-level fix is a **second fence keyed on the crate**: any
`podman|nomad|kube` token (literal OR doc-comment) inside `orchestrator-types`/`provisioning`/
`provisioning-model` is a violation, with the carve-out by qname-prefix for the two `*-podman`
adapter crates + `execution-podman`. The token-fence belongs to the kernel/engine crates *as
crates*; that is where backend-neutrality is a compile-time-checkable invariant.

### Q5 — What retires the §722 S3 transitional state (F7)?

**The `execution-podman` crate cut IS the retirement** — drawing the boundary once retires
the three confessions that describe it thrice. F7's three sites all say the same thing: the
adapter "moves to `provisioning-podman` in Phase 2" / the spawner exemption is "TRANSITIONAL …
relocates at the §722 S3 keystone." The keystone is **the crate move** — but to
`execution-podman`, not `provisioning-podman` (the OBSOLETE RFC's target re-committed F1).

Concretely, the transitional state is retired when:
1. `execution-podman` exists and owns every per-brief podman literal (the `spawner/*`
   exemption regex in `arch-check.sh` collapses to one `execution-podman/src/` regex).
2. `orchestrator-runtime/src/executor/localpodman.rs` and `src/spawner/*` are **gone** from
   the daemon crate (moved, not copied — F4's two unsynchronised `podman run` base-arg sites
   collapse to one inside `execution-podman::workload`).
3. The migration-plan prose in both `executor.rs` headers (kernel + runtime) is **deleted**,
   not updated — there is no "Phase 2" left to point at.

**WHY (crate-systems):** "described three times, drawn zero times" is precisely a *crate
boundary that was specced but never cut*. The cure for a deferred crate split is to cut it;
every doc that *anticipates* the cut is dead the instant the cut lands. Leaving it half-cut
(the option-B-partial state) is what produces the two podman surfaces bridged by the
daemon→adapter edge — the exact shape the ledger's crate axis names.

---

## Cargo edges — the exact target graph (acyclic, minimal, fence-clean BY CONSTRUCTION)

Delta from the verified current graph (only the edges that change):

| Edge | Now | Target | Why |
|---|---|---|---|
| `orchestrator-types → provisioning-model` | yes | **yes** (unchanged) | kernel needs `SubstrateClass`/`ContainerSpec` |
| `provisioning → types + model` | yes | **yes** (unchanged) | engine, no `-podman` — the clean seam holds |
| `provisioning-podman → types + provisioning + model` | yes | **yes** (unchanged) | substrate adapter implements substrate ports |
| **`execution-podman` → types + provisioning + model** | — | **NEW** | Execution adapter: `Executor` (widened) from `types`; `render`/`ContainerSpec` from `provisioning`/`model` |
| `orchestrator-runtime → provisioning-podman` | yes (`:34`) | **REMOVE** | daemon no longer reaches substrate-adapter free fns directly |
| **`orchestrator-runtime → execution-podman`** | — | **NEW (root-only)** | `build_executor` constructs the adapter; wired at the composition root, then held as `Arc<dyn Executor>` |
| `orchestrator-dashboard → provisioning-podman` | yes | **REMOVE** | dashboard consumes `Executor::signal` via injected handle; depends on `orchestrator-types` only |
| `provisioning-cli → provisioning-podman` | yes | **yes** (unchanged) | substrate composition root — legitimately names the substrate adapter |
| `provisioning-cli → execution-podman` | — | **none** | the substrate root runs no per-brief Execution |

**Acyclicity:** every new edge points *inward* (adapter → engine → model/kernel; root →
adapter). `execution-podman` is a leaf depended on ONLY by the daemon root. No crate depends
on `orchestrator-runtime`; the back-dep fence (`provisioning* ↛ orchestrator-runtime`)
extends verbatim to `execution-podman ↛ orchestrator-runtime` — **clean by construction**
because the Execution adapter takes the daemon's needs (verifying key, workspace root, redis
conn) as **constructor parameters** injected at the root, never by importing the daemon.

**Minimality:** the only NET-NEW crate is `execution-podman`. `provisioning-podman` is not
renamed or re-created — it loses two modules. The kernel/engine crates gain no edges; they
*lose* the implicit "daemon knows podman" coupling. The diamond
`provisioning → types → model` ← `provisioning → model` already exists and is unchanged.

**Composition roots (two, correct):** `provisioning-cli` (substrate root → `provisioning-podman`)
and `orchestratord` (per-brief root → `execution-podman` via `build_executor`/`substrate_class`).
Two roots is correct — they bring up two different things (the durable substrate vs in-flight
briefs) and must be independently runnable (the substrate bootstraps with no daemon). They
are NOT two podman *entry points* in the bad sense once each names exactly one adapter crate
selected as data.

---

## RFC IMPACT (which RFCs must change, and the exact contract/section)

1. **`RFC-orchestration-substrate` (#722)** — the home for the per-brief Execution seam:
   - **§6 "Net-new vs deleted":** record that the `LocalPodmanExecutor` adapter + the
     `spawner/*` tree relocate to a NEW **`execution-podman`** crate (NOT into
     `provisioning-podman`), retiring the legacy `PodmanSpawner` coexistence noted in §6 as
     "not yet deleted." Delete §3/§6/§7's "moves to provisioning-podman in Phase 2" framing
     — the target crate is `execution-podman`.
   - **Widen the `Executor` port** with a run-scoped `observe(handle) -> Liveness` method and
     a **`RunSignal::Retire`** variant (the surviving H4-(b)) in the §4/§9 contract — this is
     the per-brief operational seam (Q3) so the daemon stops naming the concrete crate (F5).
     Pin the homonym callout: `Executor::observe` = this-run liveness, **distinct from** the
     topology-reconciler's fleet-set `ActualTopology` observe. NO new per-brief observe port.

2. **`RFC-runtime-crate-topology`** — the crate-cut authority. Its §4 target topology and §3
   non-goals currently scope the daemon split (observe/memory/materialization/captain) and do
   **not** mention extracting the Execution adapter. Add **`execution-podman`** to §4 as a
   net-new leaf below `orchestrator-runtime`, with the §8 dependency-direction fence extended:
   `execution-podman → {orchestrator-types, provisioning, provisioning-model}` only; nothing
   depends on `execution-podman` except the daemon root; `execution-podman ↛
   orchestrator-runtime`. This RFC's §1 P-2 (verifier-scope = crate-scope) is the load-bearing
   justification for the extraction — cite it.

3. **`RFC-declarative-workloads` §17 + §8 SUPERSEDE row** — §17 retired `WorkloadBackend` and
   landed per-brief realisation on `Executor.dispatch` calling `render() -> Workload`. It
   leaves the *adapter crate home* implicit ("the `LocalPodmanExecutor` impl (in
   `provisioning-podman`)" in the now-superseded §5). Correct §17 to name the home:
   `LocalPodmanExecutor` + the realisation it drives (`render`'s output) live in
   **`execution-podman`**, not `provisioning-podman`. The §8 SUPERSEDE row for "§7 spawner
   fold" should target `execution-podman` as the destination of `build_run_command` /
   `maybe_spawn_sidecar` / `materialize_mcp_config`.

4. **`RFC-topology-reconciler`** — already correct on the crate axis (H6: reconciler is its
   own leaf, "cannot be a `provisioning*` crate"; H3 net-new `FleetObserve`/`ActualTopology`
   observe port; H4-(b) retire variant). No contract change needed; add the cross-RFC
   **homonym note**: the reconciler's `FleetObserve::observe_set(scope) -> {count, handles}`
   (scope-in / count+set-out, ENUMERATES) is **distinct from** the per-brief
   `Executor::observe(handle) -> Liveness` (handle-in / liveness-out, never enumerates) — two
   ports, two contexts. Confirm the H3 port's podman realisation (the `podman ps` label read)
   lands in **`execution-podman`**, sharing ONE private `podman ps` helper with the per-brief
   `observe` (mechanism split from port — one realisation crate, two port boundaries). The
   reconciler crate depends on `orchestrator-types` (the `FleetObserve` port) and the daemon
   root injects the `execution-podman` realisation — keeping the reconciler backend-neutral,
   as H6 requires. `RunRef` is the H4 port-addressable handle `FleetObserve` yields and
   `signal(Retire)` accepts.

5. **`RFC-provisioning-bounded-context` (OBSOLETE)** — no edit (do-not-cite). But its §7
   "option B (partial)" line — only the spawner tree moves; daemon-op podman calls stay — is
   the *origin* of the F7 transitional state; the corrected RFCs above must explicitly
   supersede it: the daemon-op calls (reap/liveness/terminate) move to `execution-podman`
   behind ports (the deferred "option A"), drawing the boundary once.

**Fence edits the cut lands with** (one rule per PR, zero existing violations):
- Collapse the four `spawner*` exemption regexes in `arch-check.sh` into one
  `execution-podman/src/` regex; the daemon-op regexes retire (those calls move).
- Add the kernel/engine **token-fence** (Q4): `podman|nomad|kube` literal OR doc-comment
  inside `orchestrator-types`/`provisioning`/`provisioning-model` is a violation; carve-out by
  qname-prefix for `provisioning-podman` + `execution-podman` only.
- Extend the back-dep fence: `execution-podman ↛ orchestrator-runtime`.

---

## Verified ground truth (read from the actual Cargo.toml + source, this worktree)

- `orchestrator-types/Cargo.toml` → `provisioning-model` (only provisioning edge).
- `provisioning/Cargo.toml` → `orchestrator-types` + `provisioning-model` (**no** `-podman`).
- `provisioning-podman/Cargo.toml` → `orchestrator-types` + `provisioning` + `provisioning-model`.
- `orchestrator-runtime/Cargo.toml` → `orchestrator-types`, `orchestrator-fsm`,
  `orchestrator-infra`, `orchestrator-memory`, `orchestrator-observe`, `provisioning`,
  `provisioning-model`, **`provisioning-podman` (the edge EXISTS — confirming the ledger
  correction; the earlier "no edge" claim was false)**.
- `orchestrator-dashboard/Cargo.toml` → `orchestrator-types` + `orchestrator-infra` +
  **`provisioning-podman` (direct, the F5 edge)** + `trace-query`.
- `provisioning-cli/Cargo.toml` → `provisioning` + `provisioning-model` +
  `provisioning-podman` + `provisioning-secrets`.
- F5 free-fn consumer sites (verified by grep): `dashboard/routes/briefs.rs:264`,
  `reaper_redis.rs:299/634`, `daemon_resume.rs:547`, `bin/orchestrator.rs:315`,
  `executor/localpodman.rs:187/866` — all call `provisioning_podman::<free fn>`, no `dyn`.
- `provisioning-podman/src/lib.rs` exports the Execution free fns
  (`agent_lifecycle::{check_container_running, reap_brief_containers,
  stop_all_brief_containers, terminate_container}`, `workload::container_run_args`) that the
  target relocates to `execution-podman`.
- `orchestrator-runtime/src/executor/localpodman.rs` is a MODULE (no crate identity); the
  `spawner/*` tree (`command/member/env/mounts/event_loop/provisioning.rs`) is in the daemon
  crate — both fold into `execution-podman`.
