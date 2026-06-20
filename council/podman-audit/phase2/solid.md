# Podman insulation — SOLID lens (Phase 2 CONSTRUCTIVE target)

Lens: SRP / ISP / DIP / OCP + CCP/CRP + Main-Sequence / Zone-of-Pain.
Constructive — design the IaC-ideal toward which the RFCs must be corrected,
NOT a transcription of the accumulated cruft. The clean composition-root seam
(`build_executor`) and the surviving `render() -> Workload` + `Executor`-port
model (declarative-workloads §17) ARE implementation truths and become the
model; the architectural sins (split realization, free-fn operational edges,
two-context crate) are defects to design OUT.

---

## TARGET (the correct topology through the SOLID lens)

**One abstraction owns "run/observe/retire a per-brief container": the `Executor`
port (already in the kernel), with a small operational widening. Exactly one
adapter realizes it for podman. Every consumer depends on that abstraction —
none names the concrete crate.** Concretely:

1. **One per-brief Execution adapter crate — `execution-podman`** (name the
   *reason*, not the mechanism family). It owns the *entire* per-brief podman
   realization: `dispatch` argv (primary AND members — one base-args fn),
   `events`, `signal`, `await_outcome`, AND the operational effects
   (reap / liveness / terminate) the daemon's reaper and dashboard need. It is
   the *only* crate that shells per-brief `podman`. SRP: one reason to change —
   "how podman runs/observes/stops a per-brief agent container."

2. **`provisioning-podman` narrows to substrate-only** — `Provisioner`,
   `Baker`, the four `*Probe`s, `run_battery`/`converge_substrate`. One reason
   to change: "how podman assembles + verifies the durable substrate before
   work." The `agent_lifecycle.rs` + `workload.rs` modules MOVE OUT to
   `execution-podman`. (CCP: substrate and per-brief agents do not change
   together; CRP: their consumers are disjoint — `provisioning-cli` vs the
   daemon — so they must not be released as one unit.)

3. **The operational effects become a PORT, not free fns.** A small
   kernel-owned operational surface — the existing `Executor` widened with
   `observe(handle) -> Liveness` and a retire arm on `RunSignal` (`Retire`
   alongside `Abort`) — replaces the five crate-level free functions
   (`terminate_container`, `check_container_running`, `reap_brief_containers`,
   `stop_all_brief_containers`, `container_run_args`). Every consumer
   (dashboard, `reaper_redis`, `daemon_resume`, `bin/orchestrator`) holds a
   `dyn Executor` (or the reaper's `ReaperSink`, which itself delegates to the
   `Executor`), never a path-dep on the adapter crate. DIP: consumers depend on
   abstractions; the concrete adapter is injected once at the composition root.

4. **`ReaperSink` stays a port but its kill arm delegates to the `Executor`,
   not to a podman free fn.** `RedisReaperSink::kill_containers` calls
   `executor.signal(handle, Retire)` (or the batch reap through the executor),
   so the abort/retire effect has ONE home behind ONE abstraction —
   not the two it has today (`Executor::signal(Abort)` AND
   `provisioning_podman::terminate_container`).

This pulls the target OUT of the Zone of Pain: `execution-podman` becomes
maximally concrete (A≈0) BUT nothing depends on it concretely — all incoming
edges are `dyn Executor` / `dyn ReaperSink` resolved at the root, so its
instability rises (nothing is rigidly coupled to its internals) and it leaves
the painful stable+concrete+port-bypassed quadrant.

---

## The five questions — answers toward the ideal

### Q1 — Where does the per-brief Execution podman adapter live?

**Its own crate, `execution-podman`, which absorbs `agent_lifecycle.rs` +
`workload.rs` (out of `provisioning-podman`) AND the `spawner/*` realization
(`command.rs`/`member.rs`/`event_loop.rs` podman shelling + teardown) out of
`orchestrator-runtime`.** The `LocalPodmanExecutor` adapter (today a module in
`orchestrator-runtime`) moves here and becomes the crate's single `impl Executor`.

**WHY (SRP + the realization-locality root).** Phase-1's unifying root (F5 /
my Phase-1 "adapter-as-free-functions") is that the per-brief realization has
**no single coherent home** — it is forked across `provisioning-podman`
(members) and `orchestrator-runtime/spawner/*` (primary + teardown), and the
`Executor` impl itself is a daemon-crate module. SRP says one reason-to-change
lives in one place. "How podman runs a per-brief agent" is ONE reason; today it
edits in three crates. A dedicated crate makes the boundary a *thing* a second
backend can mirror, and removes the daemon crate's second reason-to-change.
This is the §722-S3 keystone, drawn once (Q5).

### Q2 — Is `provisioning-podman` one adapter or two?

**Two adapters today, illegitimately sharing one crate; the target is two
crates.** `provisioning-podman` keeps ONLY substrate (`Provisioner`/`Baker`/
`*Probe`/battery). Its name then matches its scope. The per-brief half leaves
for `execution-podman` (Q1).

**WHY (CCP + CRP).** The crate groups two change-axes by *implementation
mechanism* ("both shell podman"), which is exactly the anti-pattern: CCP
(Common Closure) groups by *reason to change*, and substrate-converge vs
per-brief-spawn do not change together. CRP (Common Reuse) is the sharper
violation: `provisioning-cli` reuses ONLY the substrate half; the daemon reuses
ONLY the per-brief half — two disjoint consumer sets forced into one release
unit. The crate's own `//! Distinct from container.rs` / `//! Distinct from
workload.rs` module docs are the code confessing it holds two concepts apart
inside one boundary. (Convergent with ddd's context-blur and clean-arch's
screaming-architecture findings — one defect, three lenses.)

### Q3 — What is the per-brief operational seam (so a `NomadExecutor` satisfies it)?

**Widen the existing `Executor` port for the RUN-scoped ops; the SET-scoped ops
ride the reconciler's RFC-blessed `FleetObserver` — split by SCOPE, verified
against the five free fns.** The five F5 free fns split cleanly:
- **Run-scoped** (a single pre-formed key the caller already holds):
  `check_container_running(name)`, `terminate_container(name, signal)` → the
  widened `Executor`:
  - `observe(handle) -> Liveness` (three-valued: `Live | Gone | Uncertain` — the
    `Uncertain` arm is the #1559 spawn-over guard, per reconciler RFC §9-H3),
    replacing `check_container_running`.
  - `RunSignal::Retire` added alongside `Abort` (reconciler RFC §9-H4(b) — the
    surviving retire need), so `signal(handle, Retire)` replaces
    `terminate_container`.
- **Set-scoped** (discovers a running set nobody handed it):
  `reap_brief_containers(label)` (one brief's N members) and
  `stop_all_brief_containers()` (the whole fleet — takes NO arg; it does
  `podman ps --filter label=agentry.brief -q` then stops each) → these CANNOT be
  `signal(handle)` because there is no handle. They ride the **`FleetObserver`**
  read port (reconciler RFC §9-H3, net-new but RFC-blessed — NOT a fresh
  CREATE): observe-the-set → `RunRef[]` → `signal(RunRef, Retire)` per member.
  The reaper's per-brief kill arm is `FleetObserver` scoped to one brief
  (enumerate the brief's members) + N×`signal(Retire)`, NOT a single
  handle-signal — a brief is N members, not one (clean-arch's verified
  sharpening). Still one-home-behind-ports, never a free fn.

So a `NomadExecutor`/`NomadFleetObserver` satisfies the seam by implementing the
SAME two traits — `observe` = `nomad alloc status`, `signal(Retire)` = `nomad
alloc stop`, `observe_set` = `nomad job allocs`. ZERO new daemon/engine/kernel
edits to add the second backend's operational behavior.

**WHY (DIP + ISP).** The reconciler RFC (§9-H4) already concluded the retire
need is "a SMALL `RFC-orchestration-substrate` amendment — NOT a converge/ensure
method (that re-mints `Provisioner`)." The operations are run-scoped (act on one
`RunHandle`), so they belong on the run-scoped `Executor`, NOT on a new fat
"OperationalBackend" trait — that would force every backend to satisfy a second
interface for what is the same lifecycle concern. ISP is preserved by keeping
`Executor` cohesive (all methods act on a run handle, one actor) rather than
splitting into two ports a backend must co-implement. The free fns are a DIP
defect precisely because they are NOT on any port — adding them to `Executor`
is the minimal correct fix.

**Contrast with the reconciler RFC's net-new observe port (§9-H3).** That RFC's
`ActualTopology` observe port reads the running *SET* (fleet headcount) — a
different altitude/oracle than per-brief `observe(handle)` (one known run's
liveness). They are siblings, not the same port; per-brief liveness rides
`Executor`, fleet-set observe rides the reconciler's net-new surface. Naming
both "observe" risks a homonym — pin `Executor::observe` to "this run's
liveness" and the reconciler's to "the fleet's running set."

**CONVERGED Q3 RESOLUTION (the council's 4-lens landing — splits MECHANISM from
PORT).** The lens split was: SOLID+DDD → widen `Executor`; clean-arch+rust-systems
→ a single net-new `FleetObserve` port for both. Ground truth decided it: the
per-brief ops are keyed by a single pre-formed key the caller already holds
(`check_container_running(NAME)`, `reap_brief_containers(brief_label)` —
`reaper_redis.rs:299/634`, handle-in/liveness-out), while the reconciler's
`FleetObserve` (H3) is `(fleet_scope, role_ref, spec_version) -> count + handles`
(scope-in/set-out). **Different queries → two ports**; but the shared `podman ps`
mechanism is real, so the convergence is **TWO PORTS, TWO CONTEXTS, ONE ADAPTER,
ONE MECHANISM**:
- `Executor::observe(handle) -> Liveness` + `RunSignal::Retire` — per-brief,
  **Execution context**, takes the brief-keyed `RunHandle` the reaper already has.
- `FleetObserve::observe_set(scope) -> {count, RunRef[]}` — fleet,
  **topology_reconciler context** (its own port, RFC §9-H3), enumerates instances
  with no brief, so it yields a `RunRef` (backend-opaque address) distinct from
  `RunHandle` (clean-arch's value-object point — RIGHT, scoped to the fleet read).
- `execution-podman` implements BOTH off ONE private `podman ps` helper — the
  single podman realization clean-arch/rust-systems wanted, without the
  ownership inversion (the reaper never depends on the reconciler's port).

This is the homonym made structural: same shell-out, two ports, two owners.
SOLID's "widen `Executor`, don't fold per-brief reap into the fleet port" holds;
clean-arch/rust-systems' "single realization + `FleetObserve` + `RunRef`" holds —
they were never in conflict once mechanism and port are separated.

### Q4 — How does the abstraction stop speaking podman (the doc/contract leaks, F6)?

**The contracts are rewritten to backend-neutral prose, and the prose lives in
`specs/concepts/` (no code fence), so a `NomadExecutor` implementor reads a
backend-neutral contract.** Specifically:
- `ReaperSink::kill_containers` doc drops "kill any running **podman**
  containers" → "best-effort retire of the run's containers via the
  `Executor`." Since the impl now delegates to `executor.signal(Retire)`, the
  contract is literally backend-neutral, not just nominally.
- `DnsResolution::NetworkMissing` / `NetworkProbe` ("the podman network") →
  "the substrate network" (the network is a substrate concept the backend
  realizes; podman is one realization).
- Kernel `executor.rs:8-9` migration-plan doc and `workspace.rs`/`role.rs`
  "the podman backend" references → drop the brand; speak `Executor` /
  `substrate_class`.

**WHY (DIP at the contract layer).** DIP says the abstraction's *contract*, not
just its types, must be backend-neutral — an abstraction that absorbed its first
implementor's mental model (DDD's ubiquitous-language contamination) is a
half-inverted dependency. The literal fence is blind to prose (`l.value =
'podman'` matches only string nodes), so the SOLID-actionable prevention is to
extend the fence family with a doc-token rule that scans comment/doc text for
`podman` outside the adapter crates (clean-arch + rust-systems will detail the
predicate; the SOLID point is that the contract is part of the interface and
must be inverted too).

### Q5 — What retires the §722-S3 transitional state (F7)?

**The Q1 move IS the keystone — performed once, the three confessions delete
together.** When `execution-podman` exists and owns all per-brief realization:
- the `arch-ban-podman-outside-spawner` spawner exemption RETIRES (no per-brief
  podman literal remains in `orchestrator-runtime`);
- `orchestrator-runtime/src/executor.rs:5-6` "moves to provisioning-podman in
  Phase 2" deletes (it moved to `execution-podman`, done);
- kernel `executor.rs:8-9` migration-plan doc deletes (Q4).

**WHY (OCP closed-for-modification).** Today OCP holds for *selection*
(`build_executor` adds a `match` arm additively) but FAILS for *realization*: a
real second backend forces the keystone relocation FIRST because the daemon
crate still owns podman realization, so the daemon crate is NOT closed against a
second backend. Drawing the boundary once (one adapter crate, all realization
inside it) makes the daemon/engine/kernel genuinely closed: adding
`NomadExecutor` is a new crate + one `match` arm, zero edits to existing code.
The transitional state exists *because* the boundary was confessed-not-drawn;
drawing it is what retires it. The keystone is behavior-neutral (a MOVE, not a
rewrite — `feedback_iac_declare_dont_express`: realize through the one generic
container path, never reproduce the legacy spawn path).

---

## RFC IMPACT

**1. `RFC-orchestration-substrate` (§722) — the primary edit.**
- **§6 / §7 (sequencing):** replace the confessed "S3 keystone … relocates into
  `provisioning-podman`" with the drawn boundary: the per-brief adapter is its
  OWN crate `execution-podman` (NOT folded into `provisioning-podman`, which is
  substrate-only). The "`LocalPodmanExecutor` moves to provisioning-podman in
  Phase 2" plan (kernel doc + this RFC) is CORRECTED — it moves to
  `execution-podman`.
- **§4 port contract:** WIDEN the `Executor` port with `observe(handle) ->
  Liveness` (three-valued) and add `RunSignal::Retire`. Record this as the
  RFC-substrate amendment the reconciler RFC §9-H4(b) already anticipated. Pin
  the homonym callout: `Executor::observe` = this-run liveness, distinct from
  the reconciler's fleet-set observe.
- **§5 anti-drift:** add the doc-token fence (Q4) to the predicate family — the
  contract prose, not just literals, must be backend-neutral.

**2. `RFC-declarative-workloads` — small reconciliation.**
- §17 already retired `WorkloadBackend` and made `render() -> Workload` +
  `Executor` the model — KEEP. Add a note that the `Executor` adapter that
  consumes `render()`'s `Workload` lives in `execution-podman`, and that
  `render` emits ONE `Workload` whose members (primary + sidecars) are realized
  by ONE base-args path in that adapter (closes F4 — the primary/member
  split-realization). The "realisation is uniform across members" doctrine
  becomes TRUE by construction (one crate, one base-args fn), not aspirational.

**3. `RFC-topology-reconciler` — homonym reconciliation + the `FleetObserve`
realization home.** Its §9-H3 fleet-set observe port (`FleetObserve`) and §9-H4(b)
retire `RunSignal` are CONSISTENT with this target: H4(b)'s retire variant IS the
`RunSignal::Retire` edit above (co-landed in RFC-substrate, as that RFC says). Per
the converged Q3, `FleetObserve` is the reconciler's OWN net-new port (its
context owns it), realized in `execution-podman` (`FleetObservePodman`) off the
same private `podman ps` helper the per-brief `Executor::observe` uses — one
adapter, two ports. Add the cross-RFC homonym note so per-brief
`Executor::observe` (Execution context, `RunHandle`-keyed) and `FleetObserve`
(reconciler context, `RunRef`-keyed, set-returning) stay distinct surfaces and a
future slice does not fold the per-brief reap into the fleet read.

**The two-port split is the right ISP/context call, NOT a CREATE in the SOLID
target's own scope.** SOLID's deliverable REUSES the existing `Executor` port
(widened with `observe`/`Retire`) + a crate split (`execution-podman`); the
`FleetObserve` port is net-new but it is the *reconciler context's* concept (RFC
§9-H3 already mandates it), not a new Execution-context abstraction. The rarest
decision (a new Execution port) is avoided; the per-brief operational seam is the
abstraction we already own (`Executor`), made whole — and the fleet read is the
reconciler's port, realized by the same adapter.
