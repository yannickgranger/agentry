# IaC hexagon map (candidate)

> **The authoritative clean design is `docs/rfc/RFC-unifying-iac.md`** (designed
> top-down from the domain). This map is the **migration tracker** — it maps the
> *legacy* code homes onto the RFC's clean contexts. Its node list is re-cut to
> the RFC's contexts (which add the Reconciliation kernel and Release, and fold
> Spawn into Execution) once the RFC is council-ratified. Read the RFC first.

Pass-1 candidate decomposition of the IaC layer. **Provisional** — the node set
and its granularity are hardened by Pass 2 (lens fan-out) and ratified by Pass 3
(council). See `README.md`.

> **Pass-3 re-identification (2026-06-21).** The enumerated, cited use-case
> register across all seven roadmaps —
> [`PASS3-USECASE-REGISTER.md`](./PASS3-USECASE-REGISTER.md) — re-opened the
> boundaries at the use-case level. It confirms the thesis (no use-case breaks
> it) but adds **CB-5..CB-12** below, dominated by the **event-stream taxonomy**
> and **multi-tenant isolation**, plus the grounded **member-characteristic** and
> **event-stream** surfaces at the foot of this file. The Pass-3 council convenes
> on CB-1..CB-12 against the register's objectives O1–O7. **RATIFIED 2026-06-21**
> ([`RFC-unifying-iac.md ## 15`](../rfc/RFC-unifying-iac.md)): holding its standing
> mandate to revise the RFC entirely, the four-lens council **declined** — the
> six-hexagon RFC stands, two additive first-class promotions (event seam +
> co-tenancy invariant), no new hexagon; CB-7's resolution also closed the pass-1 CB-1.

## Status legend

| `status` | meaning |
|---|---|
| `candidate` | Pass-1 first-pass guess (Captain only) |
| `lens-reviewed` | Pass-2 lenses scored it; agreement noted |
| `ratified` | Pass-3 council ruled the boundary |
| `insulated` | carved-by-move + isolation-tested + fenced |

| `insulation-state` | meaning |
|---|---|
| `isolated` | already a clean leaf (port/adapter on opposite sides) |
| `veneer-near` | port already abstracted (e.g. in shared kernel); adapter separate; needs tests + fence |
| `fused-pure` | a pure unit buried in a megacrate; lift is trivial (no adapter) |
| `legacy-fused` | port + domain + adapter tangled in one crate/file |
| `unbuilt` | drafts only |

## Overview

| # | Hexagon | status | insulation-state | port home (today) | adapter home (today) |
|---|---|---|---|---|---|
| 0 | Desired-state model *(shared kernel — not a hexagon)* | n/a | isolated | — | — |
| 1 | Render | candidate | fused-pure | `provisioning/render.rs` (pure fn) | none |
| 2 | Secrets | candidate | legacy-fused | `provisioning/secrets.rs` | `provisioning-secrets` |
| 3 | Image | candidate | legacy-fused | `provisioning/lib.rs` | `provisioning-podman` |
| 4 | Substrate-Provision | candidate ⚠ | legacy-fused | `provisioning/lib.rs` | `provisioning-podman` |
| 5 | Substrate-Verify | candidate ⚠ | legacy-fused | `provisioning/lib.rs` | `provisioning-podman` |
| 6 | Execution | candidate | veneer-near | `orchestrator-types/executor.rs` + `role_spec.rs` | `execution-podman/localpodman.rs` |
| 7 | Agent-Spawn | candidate ⚠ | legacy-fused | `execution-podman/spawner.rs` | `execution-podman/spawner/*` |
| 8 | Topology-Reconciler | candidate | unbuilt | `specs/drafts/topology_reconciler.md` | — |

⚠ = boundary contested; see ## Contested-boundary register.

---

## Nodes

### 0 — Desired-state model *(shared kernel)*

Not a hexagon: pure data, the lingua franca every IaC hexagon speaks. Already a
clean leaf (`provisioning-model`, no deps). The "declare the desired state as
data" layer (`feedback_iac_declare_dont_express`).

- **Types:** `SubstrateSpec`, `ImageManifest`, `BuilderRecipe`, `PackageManager`,
  `RedisInstance`, `RedisPolicy`, `RedisRole`, `NetworkSpec`, `MeiliManifest`,
  `Workload`, `ServiceSpec`, `BatchSpec`, `ContainerSpec`, `Volume`,
  `VolumeSource`, `ContainerProbe`, `SccacheSpec`, `SubstrateClass`, `MountSpec`,
  `ImageRef`, `Digest`.
- **Spec:** `provisioning.md` (the model headings).
- **Edge:** published-language / shared-kernel to every hexagon below.

### 1 — Render

The legality seam: a declared `Workload` (a role + brief) → a realizable
`ContainerSpec`/`Batch`. "Substitute, never infer" (RFC-declarative-workloads
§6). The heart of declare-don't-express.

- **Port:** `render()` — a pure function, no port/adapter needed.
- **Pure domain:** `render` (`provisioning/render.rs:55`).
- **Model deps:** consumes `AgentRole` + `Brief` (`orchestrator-types`), produces
  `Workload`/`VolumeSource` (`provisioning-model`) — bridges the role/brief domain
  to the desired-state model.
- **Spec:** `provisioning.md ## Workload`; RFC-declarative-workloads §6.
- **In-isolation test:** pure input→output table; no fakes needed.

### 2 — Secrets

Resolve + redact substrate secrets; never carry a bare value (RFC §6.1).

- **Port:** `SecretSource` (`provisioning/secrets.rs:108`).
- **Adapters:** `KeepassxcSecretSource` (`provisioning-secrets`), `FileSource`.
- **Pure domain:** `RedactedPassword` (redaction invariant), `SecretError`.
- **Spec:** `provisioning.md ## SecretSource/RedactedPassword/SecretError/FileSource/KeepassxcSecretSource`; drafts `secret_resolver.md`, `secrets.md`.
- **In-isolation test:** redaction with a fake `SecretSource`; contract test fake + keepassxc.

### 3 — Image

Bake an image-class glibc-safe + verify the built image. Owns the
"a binary that cannot link there is never installed" rule (RFC §5).

- **Ports:** `Baker` (`provisioning/lib.rs:945`), `ImageProbe` (`lib.rs:876`).
- **Adapters:** `PodmanBaker` (`baker.rs:28`), `PodmanImageProbe` (`image_probe.rs:25`).
- **Pure domain:** `BakeOutcome`/`BakeStage`, `ImageDigestResult::evaluate`,
  `ToolSmokeResult::classify`, `commit_digests`, `run_i1`/`run_i2`.
- **Spec:** `provisioning.md ## Baker/PodmanBaker/ImageProbe/PodmanImageProbe/BakeOutcome/BakeStage/ImageDigestResult/ToolSmokeResult/ImageManifest/BuilderRecipe/PackageManager`; RFC-prov-bc §5.
- **In-isolation test:** classify/evaluate tables; fake `Baker`/`ImageProbe`.
- **Note:** `ImageProbe` (I1/I2) is *shared* with the verify battery today — a
  boundary question between Image and Substrate-Verify.

### 4 — Substrate-Provision ⚠

Converge the durable substrate (redis trio, network, meili) toward
`SubstrateSpec`. Idempotent; owns the three-separate-redis-instances invariant
(#1268/#1270) on the **mutate** side.

- **Port:** `Provisioner` (`provisioning/lib.rs:988`) — `ensure_network`/`ensure_meili`/`ensure_redis`.
- **Adapter:** `PodmanProvisioner` (`provisioner.rs:26`) + `converge.rs`/`container.rs`/`redis_conf.rs`/`redis_trio.rs`.
- **Pure domain:** `ConvergeOutcome`.
- **Spec:** `provisioning.md ## Provisioner/PodmanProvisioner/ConvergeOutcome`; RFC-prov-bc §6.
- **⚠ Shares the redis-policy rule with #5** (`ensure_redis` sets policy; `R2` checks it) — see register.

### 5 — Substrate-Verify ⚠

The deep behavioural battery: observe the live substrate and verdict it. Owns
the redis-policy + redis-isolation rules on the **observe** side.

- **Ports:** `RedisProbe` (`lib.rs:216`), `NetworkProbe` (`486`), `MeiliProbe`
  (`543`), `RunnerProbe` (`607`), `LockProbe` (`680`), `MarkerProbe` (`756`)
  (+ `ImageProbe`, shared with #3).
- **Adapters:** `RedisRoundTripProbe`, `RedisMarkerProbe`, `PodmanNetworkProbe`,
  `HttpMeiliProbe`, `HostLockProbe`, `HostRunnerProbe` (all `provisioning-podman`).
- **Pure domain:** `CheckOutcome`, `ProvisionCheck`, `ProvisionVerdict` +
  `derive_outcome`, and per-check `classify`/`evaluate`:
  `RedisProbeResult`/`RedisConfigResult`/`CrossWriteResult`/`DnsResolution`/
  `MeiliHealth`/`RunnerProvenanceResult`/`LockProbeResult`/`MarkerProbeResult`;
  `run_r1`/`r2`/`r3`/`n1`/`m1`/`u1`/`d1`.
- **Spec:** `provisioning.md` (the probe + result + `ProvisionCheck`/`ProvisionVerdict` headings); RFC-prov-bc §9.
- **⚠ Layer-vs-resource granularity** — see register. Already the most
  isolation-test-ready (every rule is a pure function by design).

### 6 — Execution

The backend-agnostic execution port: run / observe / abort a workload, whatever
the substrate (podman today; Nomad/k3s/ECS tomorrow). The kernel-level abstraction.

- **Port:** `Executor` (`orchestrator-types/executor.rs:73`) — **already in the
  shared kernel.**
- **Value types (kernel):** `RunningCheck`, `ExecutorError` (`executor.rs`);
  `RoleSpec`, `RunSignal`, `RunHandle`, `RunOutcome`, `Locality`, `ResourceClass`
  (`role_spec.rs`).
- **Adapter:** `LocalPodmanExecutor` (`execution-podman/localpodman.rs:26`).
- **Spec:** `spawner.md ## Executor/ExecutorError/EventStream/RoleSpec/RunHandle/RunOutcome/RunSignal/RunningCheck/Locality/ResourceClass/LocalPodmanExecutor`.
- **Insulation:** port + adapter already on opposite sides → `veneer-near`.
  Closest to a real hexagon; finalization is its own concept doc + isolation
  tests + dependency-direction fence, not a carve.

### 7 — Agent-Spawn ⚠

The agent-container lifecycle: build the run, pipe the bundle to a member, drive
the event loop, attribute exit, tear down. The most complex node — expected to
**shrink** once the uniform-member dissolve lands (every member a uniform
`ContainerSpec`; the spawner just pipes to one member — RFC-uniform-workload-members).

- **Port:** `Spawner` (`execution-podman/spawner.rs:153`).
- **Adapter:** `PodmanSpawner` (`spawner.rs:318`) + `spawner/{command,env,event_loop,member,mounts,provisioning}.rs` + `agent_lifecycle.rs` + `workload.rs`.
- **Pure domain:** `AgentOutcome`, `AgentExitAttribution` (`event_loop.rs:657`),
  `MemberGuard` (`member.rs:91`), `ContainerTeardownUrgency`.
- **Supporting:** `RunAgentCtx`, `TraceWriterFactory`, `AgentStartup`,
  `AgentHandle`, `ContainerHandle`, `TeamContext`, `RoutedMessage`.
- **Spec:** `spawner.md ## Spawner/PodmanSpawner/AgentStartup/...`; RFC-uniform-workload-members.
- **⚠ Hexagon, or application-service over #6 Execution?** — see register.

### 8 — Topology-Reconciler *(to-be)*

The actuated control loop: declared `DeclaredTopology` → observe
`ActualTopology` → rich `TopologyDiff` (converged/missing/surplus/mismatched) →
spawn/scale/retire **intents** to the executor → re-observe. agentry =
controller, executor = actuator; agentry never actuates infra or names a backend
(`feedback_topology_reconciler_actuated`).

- **Consumes:** #6 Execution (`observe`), #5 Substrate-Verify (liveness).
- **Emits:** spawn/scale/retire intents via #6/#7.
- **Spec:** drafts `topology_reconciler.md`, `reconciler.md`; RFC-topology-reconciler.
- **⚠ New bounded context, or a facet of Provisioning?** — RFC-topology-reconciler
  §4 is an explicit open statute. See register.

---

## Contested-boundary register *(the Pass-3 council agenda)*

Granularity is **not** Captain's to pre-decide (operator: "let the lens-council
decide"). Each entry is `resolution: PENDING` until Pass 3 rules it with a
written contested-item ledger.

CB-1..CB-4 are the pass-1 granularity questions; CB-5..CB-12 the pass-3 use-case-level
boundaries. **All RATIFIED by the Pass-3 council ([`RFC-unifying-iac.md ## 15`](../rfc/RFC-unifying-iac.md),
2026-06-21)** — RFC stands, two additive promotions, no new hexagon; CB-7's resolution
also resolved the pass-1 **CB-1** (the resource/member-type owns the converge↔verify
invariant once). The leans below stand with the council's sharpenings (InfraBlocker
two-referent homonym; the B8 WAL owned by a named **Governance** control-plane context;
co-tenancy a `TenantId` newtype, Render the sole `target_repo`→`tenant` bridge). Per-CB
rulings + citations in [`PASS3-USECASE-REGISTER.md ## 5`](./PASS3-USECASE-REGISTER.md).

### CB-1 — Is a hexagon's unit the LAYER or the RESOURCE? *(governs #4/#5)*

- **Layer reading:** keep Substrate-Provision (#4, all converge) and
  Substrate-Verify (#5, all observe) separate. Matches RFC-declarative-workloads
  §7 ("verify is an engine pass, not a backend method"). Risk: the redis-policy
  rule lives in both `ensure_redis` and `R2::evaluate` → latent split-brain.
- **Resource reading:** Redis / Network / Meili / Image / Daemon / Runner each
  own rule + converge + verify. Co-locates the shared rule; maximally small +
  testable. Risk: ~6 tiny hexagons.
- **Lenses to weigh:** ddd (aggregate boundary, homonym), clean-arch (cohesion),
  solid (CRP/CCP — do converge and verify change together?), rust-systems
  (crate granularity / compile cost).
- **resolution: PENDING**

### CB-2 — Is Agent-Spawn a hexagon, or a service over Execution? *(governs #6/#7)*

- **Peer-hexagon reading:** Spawn (#7) owns its own port + lifecycle, beside
  Execution (#6).
- **Service reading:** with the uniform-member dissolve, Spawn becomes a thin
  application service orchestrating the #6 `Executor` port — not a peer hexagon.
  `Executor` is already kernel-level; `Spawner` is not.
- **resolution: PENDING** (depends on the uniform-member realization landing).

### CB-3 — Topology-Reconciler: new context, or Provisioning facet? *(governs #8)*

- Pre-existing open statute in RFC-topology-reconciler §4; homonym fences in §5
  hold under either reading.
- **resolution: PENDING** (carry RFC §4/§8 resolutions into Pass 3, do not re-litigate settled items).

### CB-4 — `ImageProbe` ownership: Image (#3) or Substrate-Verify (#5)?

- I1/I2 are both an Image-bake concern (smoke at bake) and a verify-battery
  concern (smoke at verify). One owner; the other consumes.
- **resolution: PENDING** (likely resolved as a corollary of CB-1).

### CB-5 — Event-stream taxonomy: how many durable streams, which are IaC-owned? *(O4 — dominant)*

Pass-2 ratified **two** streams; the sweep surfaces a third (the B8 governance
write-ahead ledger — signed/ordered/written-before-effect) plus unassigned
cross-cutting signals (`agentry:verdicts`, per-role metrics, `InfraBlocker`). The
question: is the IaC seam *exactly* `agentry:topology:events` (IaC owns + emits),
with `brief:trace` + the B8 WAL + the rest being control-plane streams reducers
fold? Invariant to keep: single-concern streams or stateless replay is poisoned
(`TFC-15`). **resolution: PENDING** — register §5 CB-5 + §8.

### CB-6 — Reconciler scope: Topology container-reconcile vs control-plane FSM/registry reduction *(O3)*

`role-boundary-cut`'s "daemon reconciling" Reconciler fuses container-headcount
reconcile (Topology) with brief-FSM repair + registry-heal + terminal-monotonicity
(control-plane reduction). The ratified design separates them. Is the Reconciler
the Topology loop, a control-plane reducer, or fused? **resolution: PENDING**.

### CB-7 — A Provisioner `verify` GATE concern, distinct from per-member probes + FleetObserver observe? *(O2)*

`ProvisionCheck` (whole-environment bootstrap-verify GATE) vs `SubstrateProbe`
(mid-flight single-container) vs `FleetObserver` (fleet-wide observe). Does the
seam need a fourth `verify` concern? **resolution: PENDING**.

### CB-8 — Container concurrency: headcount (IaC) vs QoS reservation/preemption (control-plane) *(O3)*

B11's container-concurrency dimension straddles. Who owns "preempt a running
container to free a lane slot"? **resolution: PENDING** (lean: control-plane
decides target headcount per lane, IaC converges, kill via the Executor port).

### CB-9 — Declared control-plane capability: kill-switch / trust-tier in the deployment manifest *(O5)*

A control-plane primitive asked to live in the declarative manifest (NSF-17).
Topology-level declared field, or where the operator wires a policy?
**resolution: PENDING**.

### CB-10 — `engine-core` placement: below the Topology hexagon, or beside it? *(map gap)*

`role-boundary-cut`'s generic step-chaining engine (zero domain deps — the
"name no domain" mirror of "name no backend"). The Topology loop runs *on* it.
**resolution: PENDING** (lean: substrate the reconcile vertical composes on,
outside the IaC hexagon set — note, do not absorb).

### CB-11 — Substrate compute as a declared member? *(minor)*

The intelligence substrate's one LLM-judge step (INT-4): in-process, or a declared
`per_brief` member? **resolution: PENDING** (lean: a member like any verifier).

### CB-12 — Multi-tenancy: co-tenant cross-member isolation vs composition-above (multi-fleet) *(O5 — first-class)*

agentry's product runs **multiple projects, multi-tenant**. Two models pass-2
collapsed: separate-backend (multi-fleet, settled) and **co-tenant on one backend**
— isolated by per-tenant Render characteristics + a **Topology cross-member
invariant** ("brief A cannot touch brief B's state", *asserted by the B7 spawner
contract*), the three-store-isolation shape generalized on a `tenant`/`target_repo`
key. **resolution: PENDING** (lean: co-tenancy is a first-class Topology invariant,
the B7 contract its bisect-test). Register §5 CB-12 + §9.

---

## Vertical-slice incidence matrix

Workflows (vertical slices) thread hexagons; each is a thin application service
composed at a binary, never a god-function. `X` = the slice exercises that hexagon.

| Workflow | 1 Render | 2 Secrets | 3 Image | 4 Provision | 5 Verify | 6 Exec | 7 Spawn | 8 Reconcile |
|---|---|---|---|---|---|---|---|---|
| `provisioning up` (bootstrap) | | X | X | X | X | | | |
| `redeploy` (verified superset) | | X | X | X | X | | | |
| spawn agent for a brief | X | | | | | X | X | |
| reconcile fleet topology | | | | | X | X | X | X |
| verify fleet | | | | | X | | | |
| **portfolio dispatch** (N-variant fan-out → select → kill) | X | | | | | X | X | |
| **bootstrap-verify gate** (`ProvisionCheck`, before brief work) | | X | X | X | X | | | |
| **kill-switch / freeze** (drain to headcount 0, SHA-fenced) | | | | | | X | X | X |
| **engagement rescue** (per-tenant Captain, foreign substrate) | X | X | X | X | X | X | X | X |
| **multi-host failover** (reconcile-by-replay, 2nd backend) | | | | | X | X | X | X |

Each workflow gets one BDD slice against real infra (Podman); each hexagon is
tested alone with fakes for its ports.

**Multi-tenancy is a cross-cutting property of the matrix, not a row** (CB-12, O5):
every spawn/reconcile vertical carries a per-tenant isolation invariant — realized
by Render-per-tenant characteristics (target_repo mount / cfdb keyspace / memory
slice / network scope) and **verified by the B7 spawner contract** — the highest-
value contract obligation in the design. `portfolio dispatch`, `engagement rescue`,
and `multi-host failover` are the new verticals; the last two are the strongest
**backend-agnostic** proof obligations (a declared Member on a substrate agentry
does not host).

## Member characteristics — grounded against the real envelope *(pass 3 — register §6)*

The Member model's characteristics, grounded against the fields the roadmaps name.
All are **data on a Member** (declare-don't-express); none is a new structural axis.

- `lifecycle ∈ {service | per_brief | context_bounded}` · `headcount` (scale) ·
  `placement: Option<Locality>` (reuse existing enum) · `resources` (mem ceiling +
  PSI) · `store_role` tag (state|sccache|test) · `store_endpoint` override
  (`container_redis_url`, per-tenant) · `permits`/allowed-tools.
- `image` + **`image_digest`** — carried on `MemberCreated` so deploy-provenance
  drift (N8) is observable from the seam, no side channel.
- `mounts` incl. `BriefWorkspace` (`:ro` recon → write flip) + per-tenant
  `target_repo` tree.
- **`bootstrap`/`binaries`/`entrypoint` — BINDING:** `bootstrap` and binary-
  provisioning MUST resolve to **Image bake-in**, never spawn-install
  (`feedback_iac_declare_dont_express`); a Render verb naming apt/install-at-spawn
  is the anti-pattern.
- `target_repo` is a **Render-from-payload input**, not a new structural field.

## Event-stream taxonomy *(pass 3 — CB-5, O4; register §8)*

The priority refinement. Pass-2's "two streams" becomes an explicit taxonomy with
open assignments; each stream is **single-concern** or stateless-reducer replay is
poisoned.

```
  agentry:topology:events   IaC EMITS — the ONLY IaC-owned stream (in topology-ports).
     (IaC seam)             MemberCreated{image_digest} | MemberLivenessChanged |
                            ContainerExited{attrib} | ContainerSignalled | MemberRetired
        → reduce: fold(initial, topology_events) → ActualTopology
  ───────────────────────────────────────────────────────────────────────────────
  agentry:brief:{id}:trace  CONTROL-PLANE. per-brief NDJSON. I1 state + I2 escalation
     (control-plane)        + I4 failover are facets of THIS log, NOT topology:events.
  ───────────────────────────────────────────────────────────────────────────────
  governance / amendment WAL  CONTROL-PLANE — owned by the GOVERNANCE context (RATIFIED).
     (B8)                     signed, ordered, write-AHEAD (officer promotion, doctrine
                             + memory-tier transitions). Must NOT bleed onto topology:events.
  ───────────────────────────────────────────────────────────────────────────────
  resolved (RFC §15):  verdicts = reduction of brief:trace · metrics (B6) = reducer output
                       InfraBlocker = HOMONYM, two types/two crates:
                         substrate-fact → TopologyEvent (topology:events)
                         agent-report   → EventKind::infra_blocker (brief:trace)
```

IaC **emits**; control-plane **reduces**. The dreaming feature (O7) extends as a
pure reducer over these streams — the seam *is* its extensibility guarantee.

## Hexagon edges (graph)

DDD relationship detail lives in `docs/context-map.md ## IaC Layer — hexagon
edges`. Summary: all hexagons share-kernel on #0 (desired-state model) and on
`orchestrator-types`; Render bridges the role/brief domain into #0; the workflows
above are the only legitimate cross-hexagon composition points (at the binary).
Cross-hexagon *adapter* imports are forbidden (the planned cfdb fences).
