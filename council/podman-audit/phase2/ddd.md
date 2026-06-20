# Podman insulation — DDD lens (Phase 2: CONSTRUCTIVE — design the correct target)

Constructive, not diagnostic. The ground ledger says what to FIX; this designs what
SHOULD exist for clean IaC. Accumulated cruft has no vote. The two RFCs I correct against
are the **authority to reorganize toward the ideal**, not to preserve: where the tree has
outgrown them (the §17 `WorkloadBackend` retirement is exactly this), the code is ground
truth and the RFC reconciles.

---

## TARGET — the correct bounded-context map

### The two contexts, named, with their adapter homes

There are **two bounded contexts** that touch the podman surface, and each owns **exactly
one** runtime adapter. The disease is that today one context (Provisioning) owns its
adapter cleanly while the other (Execution) owns *none* — its realisation is smushed into
the Provisioning adapter AND forked into the daemon monolith. The target draws ONE adapter
per context.

```
CONTEXT 1 — Provisioning  (specs/concepts/provisioning.md)
  owns: assemble + verify the durable substrate BEFORE work runs
        (redis trio / meili / net / images / bake / battery)
  ports (in the `provisioning` engine): Provisioner, *Probe×9, Baker
  ADAPTER HOME: crate `provisioning-podman`
        — { provisioner, container, network_probe, image_probe, baker, battery,
            converge, redis_*, lock_probe, runner }.rs
        — scoped to ONE context's ports. No Execution code.

CONTEXT 2 — Spawner / Execution  (specs/concepts/spawner.md)
  owns: run + reap one in-flight brief's agent container(s)
        (dispatch, stdin bundle, event stream, permit enforcement, reap/liveness/abort)
  port (in the kernel `orchestrator-types`): Executor  (+ RoleSpec/RunHandle/RunSignal/…)
  ADAPTER HOME: a NEW crate `execution-podman` (name argued below)
        — LocalPodmanExecutor + PodmanSpawner + the per-brief argv build
          (workload.rs::container_run_args) + the reap/liveness/terminate ops
          (agent_lifecycle.rs) + the spawner-tree literals
          (spawner.rs / command.rs / member.rs / event_loop.rs)
        — the ONE coherent podman realisation of the Execution context, below
          the Executor port.

KERNEL  orchestrator-types  →  provisioning-model  (one edge, today)
ENGINE  provisioning         →  types + model  (no -podman edge — clean)
ADAPTERS  provisioning-podman → engine+model   |   execution-podman → kernel(Executor)+model+engine(render)
CONSUMERS  daemon + dashboard  →  the PORTS (Executor / a new Execution operational port),
           NEVER a concrete adapter crate by name.
```

The **shared declarative kernel** (`provisioning-model`: `Workload`, `ContainerSpec`,
`Volume`, `VolumeSource`, `ContainerProbe`, `SubstrateClass`) stays exactly where it is —
both adapters *reference* it, neither redefines it. That is a Shared Kernel, not
duplication (ground ledger's clean seam; my Phase-1 `Workload`/`Container*` findings).

### The render seam is the context map (already correct in the specs)

`provisioning::render(role, topology, brief) -> Workload::Batch` is the **upstream-publishes,
downstream-conforms** relationship between the two contexts: Provisioning (the engine)
publishes the declared `Workload` as data; Execution (the adapter) consumes it and realises
it. This arrow already points the right way in the spec (`provisioning.md ## ContainerSpec`,
`spawner.md ## PodmanSpawner`). The target does NOT move `render` — it leaves the *declared*
language in the engine and homes the *realisation* in the Execution adapter. The defect was
never the seam; it was that the realisation had no single home.

---

## The 5 questions — answer + WHY (toward the ideal)

### Q1 — Where does the per-brief Execution podman adapter live?

**Its own crate, `execution-podman`, owned by the Spawner/Execution context.** It folds
ALL per-brief realisation that is forked across three homes today:
- FROM `provisioning-podman`: `agent_lifecycle.rs` (reap/liveness/terminate) + `workload.rs`
  (member argv build). These have **zero Provisioning callers** (F3) — context membership
  follows the consumer, and the consumer is uniformly Execution.
- FROM `orchestrator-runtime`: the `executor::localpodman` module (`LocalPodmanExecutor`) +
  the whole `spawner/*` tree (`PodmanSpawner`, `command.rs`, `member.rs`, `event_loop.rs`,
  `spawner.rs` teardown). These are the literal-bearing exec + the port adapter.

**WHY (DDD):** a bounded context's runtime adapter should be **one place**. Today Execution
owns *no single coherent podman adapter* — the realisation of one concept (run/reap a
per-brief container) is sawn across two crates by two code paths (F2/F4). A crate is the
unit of context-realisation ownership; the Execution context must have one, and it does
not. The primary-vs-member argv divergence (F4: `command.rs::apply_base_args` vs
`workload.rs::container_base_args`, no shared base fn) is the smoking gun — two argv homes
for "every member's `podman run`" can only be reconciled once they live in one crate. The
spec already asserts the end-state verbatim (`spawner.md ## PodmanSpawner`: "the primary
container is realised through the one generic declarative container path … with `podman` as
one `Executor` adapter selected from `substrate_class` — never a special spawn mechanism")
— the crate is what makes "one path" structurally true instead of aspirationally narrated.

**Does it fold the spawner tree?** Yes — entirely. The spawner tree IS the Execution
context's literal-bearing realisation; it is in the daemon monolith only by history, not by
context membership. **Does it become its own crate (vs a module)?** Its own crate — because
a *module* inside `orchestrator-runtime` (where `executor::localpodman` sits today) gives
the Execution adapter no crate identity and leaves it interleaved with the daemon, which is
F5's root: consumers reach it by reaching into the daemon's own modules instead of through a
port. The crate boundary is what forces the port.

### Q2 — Is `provisioning-podman` one adapter or two? What is its scope/name?

**One adapter, after the Execution code leaves.** Today it is *two* (F1: the crate name +
`lib.rs` H1 advertise Provisioning; the contents hold Provisioning's probes AND Execution's
`agent_lifecycle`/`workload`). The target removes the second — `agent_lifecycle.rs` and
`workload.rs` MOVE to `execution-podman` (Q1). What remains is exactly the substrate adapter
the crate's own `lib.rs` H1 already claims to be: "the local-podman-substrate adapter for
the **Provisioning** bounded context."

**Name stays `provisioning-podman`.** Its scope then *matches* its name — one context, one
adapter, name-honest. No rename is needed once the contents are corrected; renaming a
correctly-scoped crate would be churn. (The naming defect was never the crate's name — it
was that the contents didn't match it. Fix the contents, the name is already right.)

**WHY (DDD):** "screaming architecture" — the name should advertise the one concern the
contents hold. `provisioning-podman` screams Provisioning; once `agent_lifecycle`/`workload`
leave, it tells the truth. A DDD adapter crate realises the ports of **one** context; the
target makes that literally so.

### Q3 — What is the per-brief operational seam (the reap/liveness/terminate port)?

**Extend the existing `Executor` port — do NOT mint a new "ReaperSink"/"observe" port for
the per-brief reads.** The operations the daemon + dashboard reach by crate-name today (F5) —
`terminate_container`, `check_container_running`, `reap_brief_containers`,
`stop_all_brief_containers` — are **per-brief Execution operations**, and the Execution
context already owns a port for per-brief operations: `Executor` (`spawner.md ## Executor`:
`dispatch` / `events` / `signal` / `await_outcome`). The seam is (port shape pinned with
SOLID + clean-arch at cross-challenge):

The five F5 free fns dissolve **three ways, partitioned by SCOPE and LABEL VOCABULARY** — the
deciding evidence, verified in `agent_lifecycle.rs` + `command.rs:129` (this is sharper than a
two-way split; the brief-set reads are NOT a fold over `signal(handle)` — they have no handle):

- **run-scoped** — `check_container_running(name)` and `terminate_container(name, signal)`
  act on **one known container name**. → the existing `Executor`: liveness via
  `Executor::observe(handle) -> Liveness{Live|Gone|Uncertain}` (`Uncertain` excluded from the
  spawn-over decision — the #1559 double-spawn guard, `RFC-topology-reconciler §9-H3`); abort
  via `Executor::signal(handle, RunSignal::Abort)`. Both take the brief-keyed `RunHandle` the
  Execution context already holds. The dashboard's `provisioning_podman::terminate_container`
  call is the bypass; route it through `signal`, so the abort effect has **one home** — not
  the port AND a bare free fn (F5: "the abort effect has two homes").
- **brief-set-scoped** — `reap_brief_containers(brief_label)` and `stop_all_brief_containers()`
  are **set DISCOVERY reads**: they `podman ps --filter label=agentry.brief…` then kill each.
  There is **no handle** to hand to `signal` (they discover containers the daemon may not
  track — `INV-spawner-cleanup-independent-of-fsm`: the kill paths act "on the label filter
  alone"). → an **Execution-context reap surface** (an `Executor`-sibling that takes the brief
  label / no arg, returns the stopped set). Set-scoped, but discovers by **`agentry.brief`** —
  the Execution context's **own** spawn-time label — so it is **Execution-owned**, NOT the
  reconciler's. (Adopted from clean-arch: these are set-reads, not a `signal(handle)` fold as
  my first pass had it; the refinement DDD holds is that the *brief*-set read stays Execution.)
- **fleet-set-scoped** — the topology-reconciler's `FleetObserver` (`RFC-topology-reconciler
  §9-H3`) discovers by **`agentry.fleet`/`agentry.role`/version** — a **net-new** label set
  (`agentry.fleet` does not exist in the tree today, verified) marking *which standing roles at
  what headcount*. → the **topology_reconciler context's own port**, with `RunSignal::Retire` +
  the `RunRef` addressing handle (clean-arch's value object, homed in the reconciler context).
  NOT a second binding of the Execution reaper read.

So a `NomadExecutor` satisfies the per-brief seam by implementing the SAME `Executor` (+ the
Execution reap sibling) it already must implement (`observe` = `nomad alloc status`,
`signal(Abort)` = `nomad alloc stop`, reap = a brief-label set stop) — and a separate
`NomadFleetObserver` satisfies the reconciler port. All three surfaces are **realised in
`execution-podman`** (the `podman ps`/`kill`/`stop` shapes live there regardless), so the crate
axis is untouched — the three-way split is purely about which **port + context** each caller
binds to.

**`ReaperSink` stays an Execution-context port — its kill arm DELEGATES to the Execution
adapter, not to a bare podman free fn.** `ReaperSink`'s *contract* is "terminate a brief's
containers by label" (backend-neutral); the podman-ness was only its *realisation*. It is the
**brief-set-scoped** surface above (it discovers by `agentry.brief`, not by handle), so its
kill arm routes through the Execution reap surface, NOT `signal(handle)`. `ReaperSink` becomes
a **domain consumer** of the one Execution-owned reap home, not a second realiser — and the
dashboard's bare `terminate_container` (run-scoped) routes through `Executor::signal`. This is
how F5's "two homes for the abort effect" collapses (resolved with SOLID + clean-arch).

**WHY (DDD) — the homonym this resolves, and the contested fork DDD ruled on:** the
topology-reconciler RFC's §9-H3 "backend-neutral observe PORT" is a **different concept** at
a **different altitude** — it observes the *standing fleet set* (`ActualTopology`, shape
`(fleet_scope, role_ref, spec_version) → live_count`: which roles at what headcount, no
brief), owned by the *new* `topology_reconciler` bounded context (RFC §8, UNANIMOUS
NEW-CONTEXT). The per-brief `observe` here reads *one known brief's container* (keyed by the
`RunHandle` the Execution context holds) and is owned by the **Spawner/Execution** context.
H3 says this verbatim: *"the reaper is per-known-brief liveness, **NOT** a running-SET
read."* They are a **homonym** ("observe the running thing") over **two oracles** — one reads
*a brief*, one reads *the fleet*. **Clean-arch proposed unifying them into one `FleetObserver`
"at two call sites"; DDD ruled against it** — that would re-blur the very boundary the
topology-reconciler §8 council drew (its R0 dependency-cone + verb-closure test made
fleet-composition a separate context *precisely because* the running-SET read is outside the
Execution context's verb closure). Two resolvers of two-verbs-that-share-a-word is the
split-brain the statute exists to prevent. So: per-brief liveness rides `Executor::observe`
(Execution context, kernel); the fleet-set observe is the **reconciler context's own**
net-new port — NOT a second call site of the per-brief read.

**Adopted from clean-arch — `RunRef` distinct from `RunHandle`, homed in the RIGHT context.**
clean-arch correctly observed that a *surplus/observed* instance the reconciler retires has
**no brief** (it may predate any brief the daemon tracks), so the brief-keyed `RunHandle`
(`{brief_id, agent_id, container_name}` — verified) cannot address it. The fix is a
port-addressable `RunRef` that the fleet-observe port yields and `signal(Retire)` accepts.
**DDD home ruling:** `RunRef` belongs to the **topology_reconciler context's** fleet-observe→
retire path, NOT to per-brief `Executor::observe` (which already has the `RunHandle`). The
`RunSignal::Retire` variant lands as the small co-landing `RFC-orchestration-substrate`
amendment H4-(b) names; whether `RunRef` is a kernel type or reconciler-context type is
rust-systems' value-object call — the DDD constraint is only that it is the *reconciler's*
addressing handle, distinct from the per-brief `RunHandle`.

**The decisive DDD principle for the whole seam:** a context's **published language to its
consumers is its ports, never its adapter's crate identity** (F5). `provisioning_podman::
terminate_container` makes a *concrete crate* the integration boundary — a `NomadExecutor`
cannot satisfy it. The target makes the **port** the only thing daemon/dashboard name. The
`MemberGuard` spec already shows the correct pattern in prose (`spawner.md ## MemberGuard`:
"`provisioning_podman::container_run_args`, **behind the `Executor` port** — the declared
`ContainerSpec → podman` translation is the adapter's, never the daemon core's") — the target
generalises that one good seam to all six bypass sites.

### Q4 — How does the abstraction stop speaking podman (the doc/contract leaks, F6)?

**The contexts' ubiquitous language is re-expressed backend-neutrally; podman vocabulary is
confined to the adapter crates' prose.** Concretely, per leak:
- **kernel `executor.rs:8-9`** ("moves to provisioning-podman in Phase 2") and
  **`orchestrator-runtime/executor.rs:5-6`** — these are F7 relocation confessions; they
  **delete** when Q1's move lands (the relocation they describe is *done*).
- **engine `DnsResolution::NetworkMissing`** doc ("the **podman** network does not exist")
  and **`NetworkProbe`** doc ("the podman-network boundary") — re-prose to "the container
  network" (the spec already says this: `provisioning.md ## DnsResolution` reads "the
  container network itself does not exist", `## NetworkProbe` reads "container-network I/O
  boundary"). The **code is already neutral**; the *correction* is to make the kernel/engine
  source docs match the already-neutral spec. This is a transcription fix, not a redesign.
- **`ReaperSink` (`reaper_ports.rs`)** "kill any running **podman** containers" — re-prose
  to "kill any running brief containers." `ReaperSink` is an Execution-context port; its
  contract is *terminate a brief's containers*, backend-neutrally. The podman-ness is the
  adapter's realisation, not the port's contract.

**WHY (DDD — ubiquitous-language contamination):** a bounded context's ubiquitous language
**must be backend-neutral** — that neutrality *is* what makes it the abstraction. When the
Provisioning engine's own port docs reason about "the podman network," the abstract context
is thinking in its first adapter's dialect; a K3s adapter resolving the same `NetworkProbe`
has no "podman network." The fix is not new types — it is correcting the **prose** of the
existing ports so the context's language describes the *concept* (a container network, a
brief's containers) and never the *first implementor's mechanism*. The `arch-ban-podman`
literal fence is blind to prose (F6), so this is caught by the **spec layer**, not cfdb: the
neutral spec prose is the ground truth the kernel/engine doc-comments must reconcile to (the
two-way rule — the spec is already neutral, the code-comments outgrew nothing, they just
never got transcribed).

### Q5 — What retires the §722 S3 transitional state (F7)?

**Q1's move IS the retirement.** The §722 S3 "keystone" was always: *one adapter owns all
per-brief Execution realisation, below the Executor port.* That is precisely the
`execution-podman` crate. When `agent_lifecycle`/`workload` move out of `provisioning-podman`
and the spawner tree + `localpodman` move out of `orchestrator-runtime` into it, the boundary
is **drawn once** instead of confessed thrice:
- the `arch-ban-podman-outside-spawner` fence's "TRANSITIONAL — relocates into
  `provisioning-podman` at the §722 S3 keystone" exemption **retires** — replaced by a
  single exemption scoped to the **`execution-podman` crate** (the one legal Execution-podman
  home), mirroring how `provisioning-podman` is the one legal Provisioning-podman home.
- the two `executor.rs` "moves to … in Phase 2" doc confessions **delete** (Q4).

**WHY (DDD):** F7's three confessions all name the *same destination* (one coherent adapter)
and the *same keystone* (§722 S3 / "Phase 2") that was never cut. The boundary is **declared
but undrawn**. Drawing it once — a crate per context — is what lets every confession retire
together. The fence then encodes the *finished* boundary (podman literals live in exactly two
adapter crates, one per context) instead of an *in-flight* one (literals legal in two crates
of *one* context plus the daemon). The transitional state retires because the thing it was
transitioning *to* finally exists.

---

## RFC IMPACT — which RFC + section must change

The tree has **already partly outgrown the RFCs** (§17 retired `WorkloadBackend`); these
edits finish reconciling the RFC layer to the IaC-ideal the code is converging on.

1. **`RFC-orchestration-substrate.md` §6 ("Net-new vs deleted")** — currently says
   "`LocalPodmanExecutor` adapter (a refactor of `spawner.rs`)" with the legacy `PodmanSpawner`
   path coexisting and the move "outstanding." **CHANGE:** declare the **`execution-podman`
   crate** as the single home of the Execution context's podman adapter (`LocalPodmanExecutor`
   + the folded `PodmanSpawner` tree + the relocated `agent_lifecycle`/`workload`), and that
   the §6 deletions land *as* that crate absorbs them. This is where Q1+Q5 are ratified.

2. **`RFC-orchestration-substrate.md` §4 / §9 (the port contract; R5 anti-drift predicate)** —
   the **three-way per-brief operational seam** (Q3). **CHANGE:** add (a) `Executor::observe(handle)
   -> Liveness{Live|Gone|Uncertain}` (run-scoped liveness) to the §4 contract sketch; (b) an
   **Execution-context reap surface** (brief-set-scoped — discovers by `agentry.brief`, returns
   the stopped set), as an `Executor`-sibling — NOT folded onto `signal(handle)` (it has no
   handle); plus a council resolution (an "R9") pinning that per-brief liveness/abort/reap is
   Execution-owned, **distinct from** the topology-reconciler's fleet-set observe port
   (`RFC-topology-reconciler §9-H3`, which discovers by the net-new `agentry.fleet`/role/version)
   — the homonym callout, with the `RunHandle` (per-brief, kernel) vs `RunRef` (fleet-observe→
   retire, reconciler context) split named. `RunSignal::Retire` belongs to the **reconciler**
   path (H4-b), not the per-brief seam. R5's carve-out updates from
   `orchestrator_runtime::executor::*` to the **`execution-podman` crate** qname.

3. **`RFC-declarative-workloads.md` §8 ("FINISH vs SUPERSEDE") + §17** — §17 already retired
   `WorkloadBackend` and said S3 "proceeds directly in `Executor.dispatch` … retiring
   `build_run_command` behind the declared-member realization." **CHANGE:** add that the S3
   keystone also **relocates** the per-brief realisation into the `execution-podman` crate
   (not "stays in `provisioning-podman`/`orchestrator-runtime`"). §8's row "§7 spawner fold
   (MOVE podman code …)" updates its destination from `provisioning-podman` to
   `execution-podman`. This is the spec-side home for the F1/F3 un-smush.

4. **`RFC-topology-reconciler.md` §5 (homonym fences) + §9-H3/H4** — add the per-brief
   reap/liveness↔fleet-observe homonym as a **fifth fence** (Q3): the Execution context's
   `Executor` per-brief reap is **distinct from** this RFC's `ActualTopology` fleet-observe
   port. No change to the reconciler's design — this is a defensive callout so a future slice
   does not fold the per-brief reap into the fleet observe surface and re-blur the boundary
   §8's R0 just drew.

5. **`specs/concepts/provisioning.md` (kernel/engine doc neutrality) + `spawner.md`
   (`ReaperSink`, `Executor` reap method, `LocalPodmanExecutor` crate home)** — the
   transcription that follows ratification (Q4): correct the kernel/engine source doc-comments
   to the already-neutral spec prose; add the `Executor` reap method's prose contract; update
   `## LocalPodmanExecutor` to name the `execution-podman` crate home. (Captain-authored, the
   intent layer — not in scope for the RFC edits themselves, but the cascade target.)

**Crate naming note (for the lead + rust-systems):** I argue `execution-podman` (mirrors the
context name in `spawner.md` H1). rust-systems owns the final crate-topology call (its Q
covers "whether the per-brief Execution adapter is its own crate" and the Cargo edges); the
DDD requirement is only that it be **one crate, owned by the Execution context, named for that
context** — `execution-podman` / `spawner-podman` / `localpodman` are all DDD-acceptable; the
disqualified option is "a module inside `orchestrator-runtime`" (no crate identity → F5
recurs) and "stays inside `provisioning-podman`" (two contexts in one crate → F1 recurs).
