# Clean-Architecture lens — PHASE 2 target design (constructive)

Constructive, toward the IaC-ideal. The Phase-1 ground ledger is the problem
statement; this is the corrected boundary. The dependency rule must hold **by
construction** — not by a fence that blesses two homes, not by three confessed
relocations, but because the source-dependency graph *makes the wrong edge
impossible to write*.

The lens: source dependencies point inward toward policy; the kernel and engine
are detail-free in CODE **and CONTRACT**; a port names nothing backend-specific
in its *type* or its *prose*; one composition root selects the backend as data;
a crate's name screams its single concern. Phase-1 found the seam already
half-right (the Executor port is pure, the backend is chosen as data at
`build_executor`). The target finishes it.

---

## TARGET — the corrected boundary (one sentence)

**Every per-brief execution effect — dispatch, the live event stream, abort,
liveness, terminate, reap, the running-set observe — crosses ONE inward-facing
port surface owned by the kernel (`Executor` + a read-only observe sibling), and
the podman realisation of all of it lives in ONE adapter crate below that port;
no high-level crate names a concrete adapter, and no port (kernel or runtime)
speaks podman in its type OR its prose.**

Concretely, the target topology through the dependency-rule lens:

```
   KERNEL (orchestrator-types)         — Executor port (per-brief: dispatch/
        ▲          ▲                      events/observe/signal/list_runs),
        │          │                      RoleSpec/RunHandle/RunSignal/RunOutcome,
        │          │                      FleetObserve port (reconciler ctx:
        │          │                      fleet read) + RunRef. Detail-free in
        │          │                      code AND prose.
   ENGINE        RUNTIME (daemon)       — provisioning engine: ports only,
 (provisioning)  orchestrator-runtime     podman-free prose. daemon: dispatches
        ▲          ▲                      THROUGH ports, holds Box<dyn Executor>
        │          │                      (+ Box<dyn FleetObserve> for the
        │          │                      reconciler), injected. ReaperSink
        │          │                      contract backend-neutral.
        └──────────┴───────────────┐
                                   │ (injected at the ONE composition root)
                          ADAPTER (execution-podman)
                          — the SINGLE podman per-brief execution adapter:
                            dispatch argv (primary + members, one base fn),
                            events, abort, liveness, terminate, per-brief reap,
                            abort-all. Implements Executor + the reaper
                            write-port; ALSO realises the reconciler's
                            FleetObserve (FleetObservePodman) as the per-backend
                            home of the fleet read.
```

The defining property: **the only crate that contains `Command::new("podman")`
for per-brief execution is `execution-podman`, and it is depended upon by NO
high-level crate — it is constructed once at the composition root and injected
as `dyn` behind the kernel ports.** The back-dep fence that today has to *bless
two homes* becomes a fence with *nothing to bless*: there is one home, and it
sits below every consumer.

This separates cleanly from the **substrate** adapter (`provisioning-podman`,
the durable redis/meili/net/image/bake surface), which keeps its own port set
(`NetworkProbe`/`ImageProbe`/`Baker`/`Provisioner`/…) owned by the engine. Two
adapters, two port sets, two composition roots — but each adapter is ONE
concern, named for it, below its ports. (DDD owns *which context* owns each;
clean-arch owns *that the boundary is a port, drawn once, with the arrow inward*.)

---

## The five questions — answers + WHY (toward the ideal)

### Q1 — Where does the per-brief Execution podman adapter live?

**A new leaf adapter crate, `execution-podman`** (name per the DDD lens'
Execution context; clean-arch is agnostic on the exact string, binding on the
*shape*). It owns **all** per-brief execution realisation, and nothing else:

- the dispatch argv assembly (today forked between `spawner/command.rs`'s
  primary and `provisioning-podman/workload.rs`'s members — **F4**),
- the live-event tail / stream plumbing,
- abort / terminate / liveness / reap (today the free-fn surface in
  `provisioning-podman/agent_lifecycle.rs` — **F1/F3**),
- the running-set observe realisation (the new H3 surface).

**WHY a crate, not a module:** the dependency rule is enforced by the
*compiler's crate graph*, not by discipline. `executor::localpodman` is a
**module inside `orchestrator-runtime`** today (ground ledger crate axis), so
the daemon crate physically compiles `Command::new("podman")` into itself and
delegates to an `Arc<dyn Spawner>` whose impl carries the literals one module
over (**F2**). A module cannot be "below" its own crate — the only altitude a
module has is its crate's altitude. To make the adapter genuinely *below* the
daemon (arrow inward), it must be its **own crate** the daemon depends on, never
the reverse. Then "no podman in the high-level crate" is true *because the
literal lives in a crate the high-level one imports as a trait object* — by
construction, not by fence.

**WHY one crate for primary + members:** F4 is a clean-arch duplication defect —
one concept (declared `ContainerSpec` → `podman run` argv) realised by two code
paths in two crates that merely agree on some flags, with no shared base fn. The
"realisation is uniform" doctrine (`feedback_iac_declare_dont_express`: a member
and the primary are the *same* declared-container path) becomes TRUE only when
both argv assemblies are one function in one crate. The single adapter crate is
where that uniformity is structurally forced.

### Q2 — Is `provisioning-podman` one adapter or two?

**Today it is two contexts smushed into one crate (F1); the target is two
crates, each one concern.** `provisioning-podman` *retains* exactly the
substrate-provisioning surface its name screams — `{provisioner, container,
network_probe, image_probe, baker, battery, converge, redis_*, lock_probe,
runner}.rs`, the engine's port implementors. It **sheds** `agent_lifecycle.rs` +
`workload.rs` to the new `execution-podman` crate.

**WHY:** screaming-architecture — a crate's name must announce its *single*
concern. `provisioning-podman` advertises "Provisioning substrate adapter" yet
holds per-brief Execution realisation that **zero Provisioning callers use** and
whose own docstrings say it rides "the reaper + executor ports" (F1/F3). The
contents narrate the boundary the name violates. Splitting makes each crate's
name true: `provisioning-podman` = the substrate adapter (engine ports);
`execution-podman` = the execution adapter (kernel ports). The fix is a MOVE,
not new code — the same realisation, re-homed below the ports it already claims
to serve.

### Q3 — What is the per-brief operational seam (the F5 root)?

**The seam is a PORT, not a crate name.** F5 is the unifying defect: six+ sites
(`dashboard/briefs.rs`, `reaper_redis.rs`, `daemon_resume.rs`,
`bin/orchestrator.rs`, `executor/localpodman.rs`, `spawner/member.rs`) reach the
adapter through **crate-level free functions** (`terminate_container`,
`check_container_running`, `reap_brief_containers`, `stop_all_brief_containers`,
`container_run_args`). Literal-containment (#2187) was achieved; **dependency-
inversion was not** — the callers name the concrete crate, so a `NomadExecutor`
cannot satisfy `provisioning_podman::terminate_container`.

The target collapses these free fns into **ports, partitioned by BOUNDED
CONTEXT, not by call site.** (This section corrects a first-pass error: I
initially routed the per-brief reap onto the reconciler's observe port, calling
the reaper's per-brief liveness and the reconciler's fleet read "the same
observe port at two call sites." The DDD/SOLID cross-challenge — checked against
the two callers — showed that crosses the boundary the topology-reconciler
council drew on its R0 dependency-cone test. The reap caller is the reaper, an
**Execution-context** concern keyed by a brief the daemon already tracks; only
the reconciler's `ActualTopology` is the fleet-headcount read. Two contexts, two
oracles, two ports — even though both prose-describe "observe a running thing"
(a homonym). The corrected partition:)

1. **The EXISTING `Executor` port (Execution context) absorbs ALL per-brief
   operational verbs** — run-scoped AND per-brief-set. A `NomadExecutor`
   satisfies them as the same trait it already implements:
   - **run-scoped liveness** (`check_container_running(name)`) →
     `Executor::observe(handle) -> Liveness`, three-valued
     (`Alive`/`Dead`/`Uncertain`, the last excluded from any spawn-over
     decision).
   - **run-scoped terminate** (`terminate_container(name, signal)`) →
     `Executor::signal(handle, Abort/Retire)`. The dashboard's bare
     `terminate_container` free fn is a SECOND home for an effect the port
     already owns (Phase-1 finding: "the abort effect has two homes"); it is
     **deleted** and the dashboard calls `Executor::signal`.
   - **per-brief-set reap** (`reap_brief_containers(brief_id)`, called by the
     reaper) → an Execution-context **list-then-signal**: the brief is the key
     the daemon already holds, so this is `Executor`-side — a
     `list_runs(brief_scope) -> Vec<handle>` capability (or the reaper retains
     its member-handle list), then N×`signal`. The Execution context owns its
     **own** liveness/reap read on the port it already owns; it does NOT borrow
     the reconciler's.
   - **operator abort-all** (`stop_all_brief_containers()`, the `abort --all`
     CLI sweep) → the same Execution list capability, unscoped
     (`list_runs(all)`), then N×`signal`. Still Execution context — it aborts
     briefs; it does not read fleet headcount.

   The H4-(b) **`RunSignal::Retire`** variant is added so `signal` covers
   retiring an instance, not only `Abort`.

2. **The reconciler's net-new `FleetObserve` port (topology_reconciler context,
   RFC §9-H3) — NOT `Executor` — owns ONLY the fleet-headcount read.**
   `ActualTopology` ("which roles at what count across the fleet") is read here,
   shape (prose, per spec discipline — no fence): given a fleet scope, a role
   ref, and a spec version, return a live count + a port-addressable handle,
   three-valued on liveness. This read is R0-owned by the reconciler context (its
   authoritative input is out of the Execution context's cone); folding it onto
   `Executor` would make the run-scoped port fleet-aware — the ISP violation in
   the other direction.

   The **`RunRef` this forces (H4-b, structural) — scoped to the reconciler's
   read, NOT to per-brief reap.** Today `RunHandle = {brief_id, agent_id,
   container_name}` is **brief-keyed**; a handle the reconciler gets from
   observing the running set has **no brief** (a surplus instance may predate any
   brief the daemon tracks). So `FleetObserve` yields, and `signal(Retire)`
   accepts, a **`RunRef`** — backend-opaque address — *distinct from* the
   brief-keyed `RunHandle` that `dispatch` returns. Clean-arch reading: a handle
   reconstructible only from a brief is not addressable for a fleet read that has
   no brief; the observe→retire path needs its own value object. **`RunRef` lives
   ONLY on the reconciler's read** — the per-brief Execution reap (point 1) keys
   off the brief and needs no `RunRef`. This is a kernel type addition
   (DDD/rust-systems own its exact shape); the clean-arch invariant is that the
   port speaks only this kernel-owned ref, never a `container_name: String` the
   caller built.

3. **`ReaperSink::kill_containers` stays a runtime write-port but its
   *realisation* moves to the adapter and its *contract prose* goes
   backend-neutral** (see Q4). The reaper keeps its port; the podman *how* moves
   below it into `execution-podman`, delegating to the Execution-context
   list-then-`signal(Retire)` of point 1 (one home behind a port, not a free fn).

**WHY a port, not a free fn:** a free fn `provisioning_podman::terminate_
container` is an adapter surface that is **not a port** — no `dyn` boundary, no
injection, no substitutability. The dependency *direction* is inward
(high-level → adapter crate) which is exactly wrong: the high-level must depend
on the PORT and the adapter must be injected. Converting the six call sites to
`Executor` (per-brief) + `FleetObserve` (fleet read only) makes the dashboard and
reaper depend on **kernel ports** and drops the `orchestrator-dashboard →
provisioning-podman` path dependency entirely. A `NomadExecutor` /
`NomadFleetObserve` then satisfies the same seam with zero caller edits — the
litmus the free fns fail. **The context split is load-bearing:** per-brief
operational reads stay in the Execution context on `Executor`; only the fleet
headcount read is the reconciler's, keeping the R0 boundary intact.

### Q4 — How does the abstraction stop speaking podman (F6)?

**By the same rule that governs port TYPES extending to port CONTRACTS: a port
names nothing backend-specific in its prose, and the dependency rule protects
*ignorance*, not just *edges*.** Phase-1 found the leak is purely in prose, but a
port whose own definition pre-names one implementor is a port that *remembers*
its adapter — pure by type, impure by narrative. Three concrete corrections:

- **Kernel `executor.rs:8-9` doc** — delete the "`LocalPodmanExecutor` … moves
  to `provisioning-podman` in Phase 2" migration plan from the port doc. A
  kernel port must not name a concrete adapter or its future crate. Replace with
  backend-neutral prose: the port runs one role; adapters are selected as data
  at the composition root. (This *retires F7* too — see Q5.)

- **Engine `provisioning/src/lib.rs` + `render.rs` doc** — `DnsResolution::
  NetworkMissing` documented as "the **podman** network does not exist" and
  `NetworkProbe` as "the **podman-network** I/O boundary" weld one backend's
  vocabulary into the abstraction's identity. A K3s adapter resolving the same
  `NetworkProbe` has no "podman network," yet the engine's own type tells it
  there is one. **Correction:** the variant means "the declared network does not
  exist"; the probe observes "the declared-network boundary." The *concept* is
  "a declared network the substrate must realise" — backend-neutral; podman is
  one realiser of it. `render.rs`'s "the podman spawn path" → "the realised
  execution path."

- **Runtime `ReaperSink` doc (`reaper_ports.rs:452-466`)** — "Best-effort: kill
  any running **podman** containers labeled `agentry.brief={id}`" pins a runtime
  port's contract to podman one ring below the kernel. **Correction:** "kill any
  running containers for the brief" — the *how* (`podman kill` vs `nomad alloc
  stop`) is the adapter's, named only inside `execution-podman`.

**WHY this matters structurally (not cosmetics):** the literal-containment fence
matches only the `'podman'` string-literal node, so **none of this is caught**
(F6) — the type is insulated, the contract is not, and no fence sees the gap.
The clean-arch principle the fence implements imperfectly is *ignorance*: the
kernel and engine must not *know* what realises their ports. A doc that explains
an abstraction in terms of its first implementor has the detail leaking *upward
as knowledge* even where no dependency edge exists. The durable enforcement is
the same compiler guard R4 already mandates (every `RoleSpec`/`RunRef`/port type
compiles with zero references to any adapter) **plus** extending the doc-token
discipline to ports — the RFC IMPACT section names where.

### Q5 — What retires the §722 S3 transitional state (F7)?

**The MOVE in Q1 + Q2 IS the keystone — landing it deletes all three
confessions.** F7 is one diagnosis: the architecture *knows* where the boundary
belongs (one crate owning all per-brief execution realisation, below the
Executor port) and has written that intent into the tree three times —
(a) the fence's "TRANSITIONAL … relocates into `provisioning-podman` at §722
S3", (b) `orchestrator-runtime/executor.rs:5-6`'s "moves to provisioning-podman
in Phase 2", (c) the kernel `executor.rs:8-9` repeat — yet drawn it zero times.

**The correction is that the confessed *destination was wrong*, and the
IaC-ideal target supersedes it.** The three confessions all point the per-brief
execution realisation at **`provisioning-podman`** — i.e. they would dissolve
the Execution adapter INTO the substrate adapter, deepening F1 (two contexts in
one crate) rather than curing it. The accumulated-cruft destination has no vote
(charter binding rule). The ideal destination is a **separate `execution-podman`
crate** (Q1), so:

- the spawner literals (`orchestrator-runtime/spawner/*`) **MOVE OUT of the
  daemon crate** into `execution-podman` — retiring confession (a)'s premise (it
  said they go to `provisioning-podman`; they go to the execution adapter
  instead);
- `LocalPodmanExecutor` **moves out of `orchestrator-runtime` into
  `execution-podman`** as a real crate, not the module it is today — retiring
  confessions (b) and (c);
- the fence's two-home exemption collapses to **one** sanctioned home
  (`execution-podman`), and the daemon-crate exemption is **deleted** (there is
  no podman in the daemon crate to bless). A fence that no longer blesses a
  second home is a boundary that finally exists.

**WHY this draws the boundary "once":** the keystone is not a fourth document; it
is the single MOVE that makes the dependency graph match the three documents'
intent — corrected to the right destination. After it lands, "where is the
per-brief execution adapter?" has exactly one answer (`execution-podman`, below
the kernel ports), and the question the three confessions kept open is closed in
the *graph*, not in prose.

---

## RFC IMPACT — which RFCs must change, and the specific contract/section

The lead authors these edits; this lens proposes the reorganization.

1. **`RFC-orchestration-substrate.md` (§722) — §6 "Net-new vs deleted" and §0.1
   adapter-boundary row.**
   - **Correct the relocation destination.** §6 says `LocalPodmanExecutor` is "a
     refactor of `spawner.rs`" and the deletions are "absorbed by adapters" but
     leaves the *home* implicit; the tree's three confessions (F7) read that as
     "→ `provisioning-podman`." Add an explicit clause: **the per-brief execution
     adapter is its OWN crate (`execution-podman`), NOT folded into
     `provisioning-podman`** (which is the *substrate* adapter). State that the
     spawner-literal home in `orchestrator-runtime` and the `LocalPodmanExecutor`
     module both relocate INTO `execution-podman`, retiring the §6 "legacy
     `PodmanSpawner` path" line as the keystone, not a loose end.
   - **Add the `RunRef` / retire amendment (H4-b).** §4 port contract + R2: add
     that the observe→retire path needs a **port-addressable `RunRef`** distinct
     from the brief-keyed `RunHandle`, and a **`RunSignal::Retire`** variant
     (RFC-topology-reconciler §9-H4 already mandates this as "a small
     `RFC-orchestration-substrate` amendment that co-lands"). Cross-link H4-(b).
   - **Strike the port-doc adapter-naming (F6/Q4).** §4/§5 should state the
     invariant that **the kernel `Executor` port doc names no concrete adapter
     and no relocation plan** — the migration-plan prose in `executor.rs:8-9` is
     a port remembering its adapter; the RFC's own §5 anti-drift should extend
     from *types* to *port prose*.

2. **`RFC-topology-reconciler.md` — §9-H3 (observe port) + §9-H4 (retire).**
   - These already carry the correct target (backend-neutral observe port;
     retire `RunSignal` + port-addressable handle). **No reversal needed —
     ratify the cross-link + the context boundary:** the H3 `FleetObserve` port
     and the H4 `RunRef` are the reconciler context's **fleet-headcount** read
     (NOT the per-brief operational reads, which stay on `Executor` in the
     Execution context — see Q3's corrected partition). The reconciler crate
     (`topology-reconciler`, a leaf in the daemon-runtime cone per H6) consumes
     `FleetObserve` (its fleet read) + `Executor` (to dispatch/retire), and the
     **podman realisation of the fleet observe read lives in `execution-podman`**
     as `FleetObservePodman` (where H3 puts the `podman ps` label read). Add the
     per-brief-vs-fleet observe **homonym fence** (DDD's callout): the Execution
     context's per-brief liveness/reap on `Executor` is distinct from this RFC's
     `ActualTopology` fleet read — a future slice must not fold one into the
     other and re-blur the R0 boundary.

3. **Engine + runtime port-prose neutrality (F6) — a `specs/concepts/` transcript
   item, NOT an RFC reversal.** The `DnsResolution::NetworkMissing` /
   `NetworkProbe` / `ReaperSink::kill_containers` doc-neutralisations are
   contract-prose corrections; they land in `specs/concepts/{provisioning,
   spawner}.md` when the RFC cascade transcribes (Phase 3), and the RFC IMPACT is
   only to **state the invariant**: *a port's prose, like its type, names no
   backend* — add this one line to `RFC-orchestration-substrate §5` (anti-drift)
   so it has an authority to cascade from. The fence extension (doc-token
   discipline on port items, not just `'podman'` literals) is the cfdb input that
   makes it enforceable, landing one-per-PR with the slice that first makes it
   expressible.

**Net RFC reorganization:** §722 gains the `execution-podman` crate-home
decision + the `RunRef`/`Retire` amendment + the port-prose-neutrality
invariant; topology-reconciler needs only a cross-link ratifying that its H3/H4
ports ARE the §722 seam realised in the execution adapter. No RFC is reversed —
the cruft destination (`→ provisioning-podman`) was never an RFC decision, it
was the tree's own confession; the RFC simply names the *right* destination the
ledger's clean seam already implies.

---

## Convergence note (for cross-challenge)

The clean-arch target rests on three load-bearing claims, two of which the
cross-challenge confirmed and one it sharpened: (1) the execution adapter is a
**separate crate** `execution-podman`, NOT folded into `provisioning-podman`
(rust-systems confirmed the edges are acyclic + minimal; DDD owns the context
name) — **converged**; (2) the F5 free-fn seam splits by **bounded context**:
ALL per-brief operational verbs (run-scoped liveness/terminate AND per-brief-set
reap AND operator abort-all) ride the **existing `Executor`** port in the
**Execution context**; ONLY the reconciler's fleet-headcount read is the net-new
`FleetObserve` port (topology_reconciler context) with the `RunRef` distinct from
the brief-keyed `RunHandle` — **converged after the DDD/SOLID challenge** (my
first pass wrongly routed per-brief reap onto the reconciler's port, crossing the
R0 boundary; corrected in Q3); (3) port *prose* neutrality is a first-class
invariant, enforced by a fence keyed **by crate** on `podman|nomad|kube`
literal-OR-doc-token (rust-systems' form, stronger than literal-only) —
**converged**. All three are toward the ideal; none preserves cruft.
