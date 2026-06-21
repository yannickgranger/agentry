# IaC hexagon map (candidate)

> **The authoritative clean design is `docs/rfc/RFC-unifying-iac.md`** (designed
> top-down from the domain). This map is the **migration tracker** — it maps the
> *legacy* code homes onto the RFC's clean contexts. Its node list is re-cut to
> the RFC's contexts (which add the Reconciliation kernel and Release, and fold
> Spawn into Execution) once the RFC is council-ratified. Read the RFC first.

Pass-1 candidate decomposition of the IaC layer. **Provisional** — the node set
and its granularity are hardened by Pass 2 (lens fan-out) and ratified by Pass 3
(council). See `README.md`.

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

Each workflow gets one BDD slice against real infra (Podman); each hexagon is
tested alone with fakes for its ports.

## Hexagon edges (graph)

DDD relationship detail lives in `docs/context-map.md ## IaC Layer — hexagon
edges`. Summary: all hexagons share-kernel on #0 (desired-state model) and on
`orchestrator-types`; Render bridges the role/brief domain into #0; the workflows
above are the only legitimate cross-hexagon composition points (at the binary).
Cross-hexagon *adapter* imports are forbidden (the planned cfdb fences).
