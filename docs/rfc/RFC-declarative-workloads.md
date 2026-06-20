# RFC: Declarative Workloads — completing IaC with an orchestrator-agnostic backend

- **Status:** **RATIFIED** — 4-lens agent-team council returned UNANIMOUS
  RATIFY-WITH-AMENDMENTS (round 1) + UNANIMOUS CONFIRMED on re-validation (round 2),
  and the **6-slice dry-run-coder hardening pass** (round 3, 2026-06-17) found **no
  blocker** (all slices IMPLEMENTABLE / -WITH-NOTES). All amendments + the dry-run
  findings folded, and the **final council re-pass** (round 4) returned **no residual
  contest**. **Pending only operator ack** before transcription. Council ledger §13;
  re-validation §14; dry-run hardening §15; final re-pass §16.
- **Date:** 2026-06-17 (v1 draft → v2 council-folded)
- **Author:** Captain, with a 4-lens ratification council.
- **Supersedes (in part):** `RFC-provisioning-bounded-context` — see §8 (the
  finish/supersede statute). This RFC **completes** that work; four of its five
  pieces are the foundation this builds on.
- **Relates to / composes with:** `RFC-orchestration-substrate` (the `Executor`
  port — GENERALIZED here), `RFC-runtime-crate-topology` (Phase 1 landed),
  `RFC-ra-query-sidecar-semantic-index` (the sidecar — RE-HOMED from code to
  data, §8), `specs/concepts/{provisioning,brief_workspace,target_repo,repo_materialization}.md`.
- **Pipeline:** Design authority. On ratification → transcribed into
  `specs/concepts/provisioning.md` (the `Workload` family) + the fences (§7, §11).
  Specs pre-exist slices.
- **Naming note (per `RFC-provisioning §8` discipline):** the bounded context
  stays **`Provisioning`** (extend, do not re-home). New aggregate **`Workload`**;
  new port **`WorkloadBackend`** (avoids the taken symbols
  `Executor`/`Provisioner`/`Reconciler`/`Orchestrator`) — **lives in the
  `provisioning` engine crate** (port-in-engine, as `Provisioner`/`Baker`/the 9
  probes do), not in `orchestrator-types`. The container-readiness declaration is
  **`ContainerProbe`** (renamed from `Probe` to avoid colliding with the engine's
  `*Probe` verify-battery port family — ddd).

---

## 0. Summary

`RFC-provisioning-bounded-context` modeled the **durable substrate** (redis trio,
network, meili) as declarative data reconciled against declared state — real IaC.
But it left the **per-brief workload** (agent container + sidecar + workspace) as
imperative code, and bolted the ra-query sidecar onto the substrate aggregate
where a per-brief container has no home. The result is a **hybrid**: a container's
image is *data* when it is the coder (`seed/roles/*.json`) and *code* when it is
the sidecar (`const RA_QUERY_SIDECAR_IMAGE = "rust:1.96"` +
`ra_query_sidecar_run_args(...)` in `spawner/sidecar.rs`); a workspace is a host
bind-mount because that is the only mechanism wired, never a declared volume.

This RFC closes the hybrid. It introduces the concept the provisioning RFC left as
a hole — the **`Workload`**: an orchestrator-agnostic, declared unit of
co-scheduled containers sharing a network and volumes — and unifies the
`Provisioner` (standing) and `Executor` (per-brief) ports into one
**`WorkloadBackend`**. Substrate and per-brief unit become the **same kind of
thing** discriminated by a declared `Workload = Service | Batch`. podman-today is
the degenerate backend that hand-rolls the reconcile loop (spawn + probe + kill)
that K3s/Nomad provide natively; those land later as drop-in adapters fed the
**same** `Workload`.

The thesis: **complete IaC for agentry is GitOps.** The Captain authors
desired-state data (Service workloads = substrate; Batch workload templates =
role/topology data; pinned image digests; rollout policy). The `WorkloadBackend`
reconciles actual → desired. The verify battery is the conformance contract.
**"Runner, not composer" = "reconciler, not author."**

---

## 1. Motivation — the hybrid, and the boot blocker it produced

The fleet-boot blocker that occasioned this RFC: every coder brief failed because
the ra-query sidecar mounted an **empty `/workspace`** and rust-analyzer reported
no projects. A prior session chased `resolve_repo_for_brief` → `Project` →
`repo_url`. That was debugging the **podman adapter's plumbing**, because there was
no declared unit above it to point at. The real chain:

1. The sidecar is **code**: `spawner/sidecar.rs` hardcodes image/port/network/mount/argv;
   `localpodman.rs::maybe_spawn_ra_query_sidecar` **infers** its existence from
   `role_has_remote_mcp(&role)` and reaches into daemon-internal workspace state
   (`ws.host_path.clone()`) to bind it `:ro`.
2. The mount is a **host bind-mount** of a daemon-allocated git worktree
   (`workspace.rs`: `git clone --bare` + `git worktree add` under `.clones/`).
   When `resolve_repo_for_brief` returns `Ok(None)` — post-intake-Gate-3, iff
   `payload.base_branch` is absent — the workspace falls back to empty-scratch and
   the sidecar mounts an empty dir.
3. Nothing verifies the sidecar's workspace is populated. The guard checks
   `ws.is_none()`, never "ws is empty-scratch."

Together these three are the **signature of the missing `Workload` concept**. With
the workspace declared as a `Volume{source: GitClone{target_repo, sha, branch}}`
consumed by the coder container (`:rw`) and the ra-query container (`:ro`), the
failure becomes a **per-unit verify failure named at the unit** (W1, §7), caught
before the primary container starts. The deeper scars the provisioning RFC named
are the same class: **#2004** (a sidecar *up* but MCP-dead) is an unrun
**`ContainerProbe`**; the **soft-fail mount-skip** is the absence of a declared
volume contract.

---

## 2. The design forces (the grills that produced this shape)

Output of an adversarial self-grill against two operator constraints: **(a) a
`Workload` must run on any orchestrator** (Nomad, K3s, Docker Swarm); **(b) the
workspace may not be *mounted* but *cloned*** in future. Load-bearing results:

- **A Rust type is the schema, not the infra.** Types like `Volume`/`ImageRef` are
  what `seed/*.json` deserializes *into*. Infra is data when the *values* live in
  committed data the Captain edits without recompiling. `SidecarSpec{image,…}` +
  the `~33 pub const` literals (kept as `const` *specifically so the dialect
  ignores them*) are the values-as-code this RFC retires.
- **A container is a generic unit; a mount is a generic field.** `seed/roles/*.json`
  already declares agent containers as data; the sidecar is the one container left
  as code. The same `ContainerSpec`/`Volume` vocabulary declares every container.
- **`Workload`'s kind is declared, never inferred (the over-unification grill).**
  Flattening substrate and per-brief unit into one shape would force the backend to
  re-infer StatefulSet-vs-Job. Real orchestrators discriminate kind natively;
  agentry must too — as **data** (§4). Unify the *vocabulary*, discriminate the
  *lifecycle*.
- **The renderer substitutes; it never infers (the legality grill).** Of ~39
  structural decisions in today's spawn path, the only true topology composition —
  *which* roles run in *what* order — is already data (`TeamTopology`). No
  irreducible inference exists → runner-not-composer is achievable. The two genuine
  inferences — `role_has_remote_mcp → add sidecar` and the `"coder-"/"reviewer-"`
  profile name-prefix magic — are split-brains this RFC kills by making the data
  explicit (a declared sidecar; a declared `profile_class` field).
- **"Run anywhere" is not free.** A scheduler needs declared **resources** +
  **placement**; podman-local ignores them (P9). Carried as optional data.
- **Verify must reach the per-brief unit.** `ProvisionCheck` verifies the substrate
  at boot; never a per-brief unit's workspace volume — the gap that hid the boot
  blocker (§7, P10).

---

## 3. Boundary & doctrine — GitOps

> **Complete IaC = the Captain authors desired state as data; a `WorkloadBackend`
> reconciles actual → desired; the verify battery is the convergence/health
> contract; "runner, not composer" is "reconciler, not author."**

The provisioning RFC's three planes collapse into one: **declare desired
`Workload`s; the backend converges them with health gates.** They differ only in
cadence/blast-radius — a real backend expresses that as rollout policy (rolling
update, max-unavailable, disruption budgets), all **data**. The 10-step redeploy
ceremony (`provisioning §6`) is **the podman backend's hand-rolled rollout** — the
reconcile loop podman lacks — not a core ceremony. The Captain's authority is
preserved: authoring topology + **deciding the apply** is committing/seeding the
desired-state edit; the quiesce/drain/apply primitive (`provisioning §8`) survives
as the GitOps apply gate.

**Distinct from the Reconciler** (`specs/drafts/reconciler.md`): that repairs
running *brief state* mid-flight (FSM transitions; a `bool` `SubstrateProbe`
liveness read). `WorkloadBackend` reconciles the *execution environment*
(containers/volumes/network) at bring-up. Different question, lifecycle phase,
owning concern. If the Reconciler ever re-verifies mid-flight, it *consumes* a
`WorkloadVerdict`.

**Distinct from `repo_materialization`** (council, ddd): that context produces and
caches a *content-addressed code snapshot* of a repo at a SHA (for cfdb/spec anchor
resolution, captain freshness, intake) — output: a code tree + cfdb keyspace,
consumed by the anchor resolver. `VolumeSource::GitClone{target_repo, sha, branch}`
declares the *workspace volume source* for an agent container — output: a checkout
bound/cloned into `/workspace`, consumed by the coder. Distinct outputs, consumers,
lifecycles. They are **not** two resolvers of one concept. To close the homonym
structurally, `GitClone.sha` SHOULD adopt the `CommitSha` newtype from
`repo_materialization` once that type lands and is reachable from the
`provisioning-model` leaf (a crate-home question for the slice — §10 Q6).

---

## 4. The declarative model (additions to `provisioning-model`)

`provisioning-model` (the pure zero-workspace-dep leaf — confirmed in Cargo.toml by
the council) gains the `Workload` family. Prose contracts (graph-specs
concept-equivalence; specs carry no code fences — the coder owns signatures):

- **`Workload`** — the aggregate root, an **enum over per-kind specs sharing a
  value-object kernel** (council, ddd+rust-systems — so per-kind invariants are
  structural, not reconcile-time):
  - **`Service(ServiceSpec)`** — standing, reconciled-to-stay-up. `ServiceSpec`
    carries the shared kernel + **stable identity, restart policy, replica count**,
    and **no completion semantics**. Maps to StatefulSet/Deployment (K3s) /
    `service` job (Nomad) / a restart-policy container (podman). redis-trio, meili,
    the network attach here.
  - **`Batch(BatchSpec)`** — run-to-completion. `BatchSpec` carries the shared
    kernel + **completion + on-failure semantics**, and **no restart policy or
    replica count**. A crashed `Batch` is a **brief outcome**, not a restart. Maps
    to Job (K3s) / `batch` job (Nomad) / `podman run` + await (podman). The coder +
    its ra-query sidecar are one `Batch`.

  The aggregate's identity is its `name`. A `Workload` whose fields contradict its
  kind is **unrepresentable** (the enum shape enforces ddd's per-kind invariant at
  construction — a `Batch` cannot carry `restart_policy`).

- **Shared kernel (value objects, both arms):**
  - **`ContainerSpec`** — a member container: an `ImageRef`, a `command`, `env`
    (declared key/value or reference), `volume_mounts` (a `Volume` by name at a
    path, ro/rw), `ports`, `container_probes`, optional `resources`. The image-free
    domain `RoleSpec` (provisioning §4 R4) resolves *into* a `ContainerSpec` at
    render time (§6). **Construction is monopolistic:** only
    `ContainerSpec::from_declared(&DeclaredContainer)` (fields `pub(crate)`/`pub(super)`),
    exposed from `provisioning::render` — the type-level half of the
    substitute-never-infer fence (§11).
  - **`Volume`** — a named unit-scoped volume with a `source` strategy. Members
    mount it by name; mount-vs-clone is the source's concern, not the container's.
  - **`VolumeSource`** — the strategy, realized by the backend:
    - **`GitClone { target_repo, sha, branch }`** — the workspace. The tuple is what
      `resolve_repo_for_brief` resolves today; here it is **declared data**.
      Realized as bind-of-worktree (podman) or git-sync init-container + emptyDir
      (K3s). `sha` SHOULD adopt `CommitSha` (§3 distinct-from).
    - **`HostBind { host_path }`** — **podman-local only; meaningful on a single
      host.** Future multi-host backends MUST NOT be required to realize it; a
      `WorkloadBackend` may return `ReconcileOutcome::NotSupported` for a `HostBind`
      volume. Carried for Phase-1 migration continuity; a later RFC moves it to the
      podman adapter's extension vocabulary when the first non-podman backend lands
      (council, clean-arch).
    - **`Persistent { id }`** — stateful (redis AOF); maps to a PVC. `Service`-arm only.
    - **`Empty`** — scratch (the `/recon` dir).
  - **`ContainerProbe`** — declared readiness (`Tcp | Http{path} | Exec`, timeout,
    retries) on a `ContainerSpec`. Run natively by the backend (K3s/Nomad readiness
    gates); the podman backend runs agentry's loop. An `Http{path:/mcp}` probe is
    the structural fix for #2004. (Renamed from `Probe` to avoid the engine's
    `*Probe` port-family homonym — council, ddd.)

`ImageRef`, `ImageManifest`, `RedisInstance`, `NetworkSpec`, `MeiliManifest`,
`SccacheSpec`, `SubstrateSpec` (`provisioning §4`) are **retained** as the
`Service`-kind desired-state. `SidecarSpec` is **removed** (§8). The `~33 pub const`
literals become `ContainerSpec`/`Volume` fields (data) or backend-rendered naming
functions of the unit id.

**Storage (real IaC, no hybrid):** `Service` workloads serialize to committed
`provisioning/*.json` manifests (`provisioning §15 Q2`); `Batch` workload
*templates* live in the role/topology seed layer the Captain already authors.
Changing a sidecar image, adding a sidecar, or changing a mount is a **data edit +
reseed**, zero recompile.

**P9 — resources/placement** are optional `ContainerSpec`/`Workload` fields, ignored
by the podman backend, honored by K3s/Nomad.

---

## 5. The ports — `WorkloadBackend` + `BatchBackend` (unify Provisioner + Executor)

> **SUPERSEDED — see §17 (2026-06-18).** The `WorkloadBackend` / `BatchBackend` /
> `ReconcileOutcome` unification described in this section was **retired unbuilt**: the
> per-brief realization rides the existing `Executor.dispatch` + `render() -> Workload`,
> and the substrate stays on `Provisioner` / `converge_substrate`. The rest of this
> section is kept for the design record; §17 carries the reconciliation + the
> adversarial verification.

`Provisioner.converge(SubstrateSpec)` (standing) and `Executor.dispatch(RoleSpec)`
(per-brief) are the same verb at two lifecycles. Unified — with ISP honored by
splitting the Batch-only lifecycle methods onto a sub-trait (council, solid):

- **`WorkloadBackend`** *(in the `provisioning` engine)* — `reconcile(&Workload) ->
  ReconcileOutcome` converges actual → desired (idempotent; for `Service`,
  ensure-up; for `Batch`, dispatch). `ReconcileOutcome` is a rich enum carrying
  `NotSupported` (for an unrealizable source, e.g. `HostBind` on a cluster). This is
  the universal port both the substrate-convergence caller and the per-brief caller
  bind to.
- **`BatchBackend: WorkloadBackend`** — adds `await(handle) -> RunOutcome` and
  `signal(handle, sig)` (the run-to-completion lifecycle). A `Service`-only caller
  binds to `WorkloadBackend` and never sees them (ISP: the substrate path uses
  `reconcile` only). The brief-execution path binds to `BatchBackend`.
- **Verify is NOT a backend method** (council, solid — the load-bearing
  correction). Folding judgment into the mutating backend breaks the
  observation/mutation separation the engine already enforces (`Provisioner`
  mutates; 9 `*Probe` traits observe; the battery composes externally). W1–W3 (§7)
  are the **engine's verify pass** over probe-I/O ports — the same pattern as
  R1–D1. `WorkloadVerdict` is produced by the **engine**, not the backend.
- **`Executor` stays in `orchestrator-types`** (P-Executor landed) as the
  domain-facing seam. The daemon calls only `Executor.dispatch(RoleSpec)`; the
  `LocalPodmanExecutor` impl (in `provisioning-podman`) **renders** `RoleSpec →
  Workload::Batch` internally (§6) and delegates to `reconcile`/`await`. There is
  **no second public dispatch path** — `reconcile(Workload)` is not called directly
  by the daemon for per-brief dispatch (council, clean-arch).
- **Trait shape:** `#[async_trait]`, `Box<dyn …>`-safe, concrete rich-enum returns
  (`ReconcileOutcome`, `RunOutcome`) — no associated types/generics/`impl Trait` —
  matching every existing engine port (council, rust-systems). `reconcile` yields a
  handle reusing/extending `orchestrator-types::RunHandle` (confirm vs a new
  `WorkloadHandle` at slice time — §10 Q5).
- **`Send + Sync` + `Arc`-coercion (council re-validation, rust-systems — mandatory):**
  both `WorkloadBackend` and `BatchBackend` carry explicit `Send + Sync` supertraits
  (matching `Executor: Send + Sync`, `executor.rs:44`), so `Arc<dyn WorkloadBackend>`
  (substrate path) and `Arc<dyn BatchBackend>` (brief path) are constructible. A fat-
  pointer `Arc<dyn BatchBackend>` is **not** auto-coercible to `Arc<dyn WorkloadBackend>`
  (vtables are not covariant); the composition root therefore holds
  `Arc<ConcreteAdapter>` and coerces to each `dyn` type independently (`Arc::clone`
  per path). The single podman adapter implements both traits.
- **Cargo:** the render seam puts `provisioning → orchestrator-types` (for
  `RoleSpec`). With `orchestrator-types → provisioning-model` and `provisioning →
  provisioning-model` already present, this is a **diamond, not a cycle** — one line
  in `provisioning/Cargo.toml` (council, rust-systems).
- **Adapters:** `provisioning-podman` implements `BatchBackend` (and the
  `Service`-path `reconcile`) — today's `LocalPodmanExecutor` + `PodmanSpawner` +
  `PodmanProvisioner`, now *driven by the Workload* instead of hardcoded. Future
  `provisioning-k3s`/`provisioning-nomad` render the native manifest; GitClone→init-
  container and probe→native gate come **free** (they were never in the model).

---

## 6. The render seam — substitute, never infer (the legality boundary)

The `provisioning` engine RESOLVES `(role, topology, brief) → Workload::Batch` as a
**pure function** (council, clean-arch — no I/O):

```
render(&AgentRole, &TeamTopology, &BriefPayload) -> Workload   // pure; no Redis, no I/O
```

The **daemon composition root** (`orchestratord.rs`) fetches the role/topology
records from Redis and passes them in; the engine never fetches its own inputs
(else the dependency direction inverts). All input types live in
`orchestrator-types` (the shared kernel the engine legally imports).

The render **substitutes** declared data: the role's **declared** containers
(primary + **declared** sidecars) and volumes, with brief params bound
(`target_repo`/`sha`/`branch` → the `GitClone` source; brief id → unit/container
names; resolved secrets/endpoints → `env`). It **MUST NOT infer structure.**
Retired: `role_has_remote_mcp → spawn a sidecar` (sidecars are declared
`ContainerSpec`s), and the `"coder-"/"reviewer-"` profile **name-prefix** magic
(`augment_role_with_profile` → the role declares a `profile_class` field).

**`INV-provisioning-renderer-substitutes-not-infers`** — the executable form of
runner-not-composer (§11.2). The profile/pack merge stays — a deterministic overlay
of declared layers, not inference.

**Inter-step gates are deferred, not generalized** (council, solid): the recon→write
gate (`recon_decision_gate`, `localpodman.rs:259`) is preserved as a **`Batch`-
lifecycle implementation detail inside `provisioning-podman`**. Promoting "ordered
steps with gates" to a declared `Workload` field would turn the aggregate into a
workflow engine; deferred until a second backend requires it.

---

## 7. Verify — the engine's per-Workload pass (not a backend method)

`ProvisionCheck` (`provisioning §9`: R1–R3, N1, M1, I1, I2, U1, D1) is **retained**
for `Service` workloads (substrate, at boot/redeploy). This RFC **extends the
battery** with per-`Batch`-unit checks, run as **standalone engine rules
(`run_w1/run_w2/run_w3`) over probe-I/O ports** — the same observation/mutation
separation the engine already uses (council, solid). The backend supplies probe
I/O; the engine judges:

- **W1 — volumes materialized.** Every `GitClone`/`Persistent` volume is populated
  (a `GitClone` resolves to the declared `sha`; an empty clone is `Fail`). **This is
  the boot blocker, caught structurally, named at the unit, before the primary
  starts.**
- **W2 — member probes pass.** Each container's `ContainerProbe` succeeds (the
  `Http{/mcp}` probe closes #2004).
- **W3 — intra-unit wiring.** Members reach each other on the shared network.

`CheckOutcome = Pass | Fail{expected,actual} | Degraded{reason}` is reused.
**`WorkloadVerdict`** (per-`Batch`-unit) is **distinct from `ProvisionVerdict`**
(substrate battery) — both engine-produced, both in Provisioning; the transcript
carries the within-context distinct-from callout (council, ddd).

---

## 8. Statute — FINISH vs SUPERSEDE in `RFC-provisioning-bounded-context`

The provisioning RFC was **preparation**: it built four of the five pieces this
needs. This is a *successor*, not a repudiation.

### FINISH (retain and complete — the foundation)

| Provisioning § | Piece | Why it survives |
|---|---|---|
| §3.2 / §3.3 | 4-crate hexagonal cut + dep-direction fence | the seams that make podman *an* adapter and K3s/Nomad future ones (council confirmed `provisioning-model` is a true zero-dep leaf) |
| §11 P-Executor / P1 / P2 | port + type relocations to `orchestrator-types` | the seam the `Workload` port plugs into; **do these first, unchanged** |
| §5 | Image layer (`ImageRef`+digest, `ImageManifest`, glibc-safe bake, I1/I2) | orchestrator-agnostic and correct; every backend pins digests |
| §6.1 | `SecretSource` port (refs-not-values, apply-time, `RedactedPassword`) | the **port** survives; the 0600-`redis.conf`-mount is one *backend realization* (K8s-Secret/Vault future) |
| §9 | `ProvisionCheck` battery | the conformance contract for `Service` workloads; **extended** (not replaced) by §7 W1–W3 |
| §15 Q2 | `SubstrateSpec` → committed `provisioning/*.json` | real IaC data; **generalized** to "all `Service` workloads as manifests" |

### SUPERSEDE (the model/decomposition is replaced)

| Provisioning § | Superseded by |
|---|---|
| §4 `SidecarSpec` in `SubstrateSpec` | the sidecar is a **member `ContainerSpec` of a `Batch` `Workload`**, in role/topology data. **Wire-break note:** `SubstrateSpec` has `#[serde(deny_unknown_fields)]` (lib.rs:438) → the committed `provisioning/*.json` substrate manifest's `sidecar` field MUST be deleted in the same PR that drops `SidecarSpec` (council, rust-systems) |
| §4 `~33 pub const` literals (deliberately dialect-invisible) | `ContainerSpec`/`Volume` **fields** (data) + backend-rendered naming |
| §3.4 three planes | one **reconcile** model (§3); rollout = policy data + native rolling update |
| §3.7 `Provisioner` + `Executor` split | `WorkloadBackend` + `BatchBackend` (§5); `Executor.dispatch(RoleSpec)` = the domain seam that renders + delegates |
| §2 "Configure = customize with **code**" | mounts/env/entrypoint are **`Workload` data** |
| §7 spawner fold (MOVE podman code, keep imperative spawn) | **render `RoleSpec→Workload` (engine, pure) + reconcile (adapter)**; `build_run_command`/`maybe_spawn_sidecar`/`materialize_mcp_config` become the podman backend's *realization* of a declared `Workload` |
| `brief_workspace.md` host-FS **mechanism** as core | demoted to the **podman backend's realization** of `VolumeSource::GitClone`/`HostBind`. **Partial (council, ddd):** `TerminationDisposition`/`GcTarget`/`WorkspaceEntry` are **NOT subsumed** — they stay in `brief_workspace.md` as operator-facing GC (the `agentry-workspace` CLI). `WorkspaceRef` is subsumed by `VolumeSource` via a **staged migration** (§10 Q4) |

### Sequencing impact

Provisioning **Phase 0** (port/type relocations) and **Phase 1** (crate cut + Image
layer + `ProvisionCheck` spine) proceed **unchanged** — the foundation. This RFC
**redirects Phase 2**: add the `Workload` family to `provisioning-model`, build the
render seam (§6) + `WorkloadBackend`/`BatchBackend` (§5), and the podman adapter
realizes a declared `Workload`. Phase 3 (topology primitive) is the GitOps apply
gate (§3).

---

## 9. The boot blocker, dissolved

`resolve_repo_for_brief`'s `(repo_url, base_branch)` **is** the `GitClone` volume
source. "Empty-scratch workspace" **is** "no workspace volume declared." The
sidecar's `:/workspace:ro` **is** the ra-query `ContainerSpec` mounting the
`workspace` volume read-only. W1 (§7) fails an unpopulated `GitClone` **by name, at
the unit, before the primary starts.** No `resolve_repo_for_brief` chase — there is
no host-dir plumbing to debug, only a declared volume that is materialized or
reported `Fail`. (Narrow trigger, for the record: intake Gate 3 guarantees
`target_repo`; `Ok(None)` arises only when `payload.base_branch` is absent → in the
data model a missing `GitClone.branch`, rejected at render/verify.)

---

## 10. Open questions (residual — for dry-run + operator ack)

The council closed the design forks (verify off the port; enum-per-variant;
`BatchBackend` sub-trait; `ContainerProbe`; fence = visibility; render = pure
fn). Residual:

1. **`BatchBackend` vs single 3-method port** — council judged the sub-trait clean
   ISP but "optional on the numbers." Confirm at dry-run whether the
   `#[async_trait]` object-safety cost justifies the split (rust-systems).
2. **`WorkloadKind` `Daemon` arm** — `Service | Batch` now; add per-node `Daemon`
   only when a backend requires it (ports leave room).
3. **Fence proxy** — confirm the cfdb module-boundary rule + Rust visibility
   (`ContainerSpec::from_declared`) is sufficient; the provenance property is not
   cfdb-expressible (§11.2).
4. **`brief_workspace` demotion** — **resolved (council, ddd): staged.**
   `WorkspaceRef::Local` is the transitional type in the podman realization until
   `GitClone` is fully realized; `TerminationDisposition`/`GcTarget`/`WorkspaceEntry`
   stay in `brief_workspace.md`; the `## WorkspaceRef` heading migrates to
   `provisioning.md` (under `## VolumeSource`) only when the type is removed from
   `brief_workspace.md`. The transcript (§11.1) carries this sequencing.
5. **`RunHandle` reuse** — reuse `orchestrator-types::RunHandle` for `await`, or a
   new `WorkloadHandle` (council, rust-systems/clean-arch).
6. **`CommitSha` crate home** — for `GitClone.sha` to adopt `CommitSha`, the newtype
   must be reachable from the `provisioning-model` leaf; confirm its home when
   `repo_materialization`'s S-slices land.

---

## 11. Companion edits the mechanics force (each lands with its slice)

1. **Spec transcript** — `Workload`/`ServiceSpec`/`BatchSpec`/`ContainerSpec`/
   `Volume`/`VolumeSource`/`ContainerProbe`/`WorkloadBackend`/`BatchBackend`/
   `ReconcileOutcome`/`WorkloadVerdict` into `specs/concepts/provisioning.md`;
   `## SidecarSpec` removed; `ProvisionCheck` extended with W1–W3; the within-context
   `WorkloadVerdict`-vs-`ProvisionVerdict` and cross-context `GitClone`-vs-
   `repo_materialization` distinct-from callouts; `brief_workspace.md` demotion note
   (§10 Q4).
2. **Fence — `arch-ban-renderer-inferred-container`** (council, solid; **sharpened by
   the dry-run §15**): the enforcement is a **Rust visibility fence** —
   `ContainerSpec` fields `pub(crate)`/`pub(super)`, only `ContainerSpec::from_declared`
   exposed from `provisioning::render`; the compiler then makes construction outside
   that module *impossible*. The dry-run confirmed a cfdb companion is **not cleanly
   expressible**: cfdb's `:CallSite` carries no receiver-type qualification (a ban on
   `ContainerSpec::from_declared`/`::new` would catch every `::new` in the workspace),
   and the `:Literal` proxy does not fit a struct (per `arch-ban-podman-outside-spawner`'s
   own schema note). So the visibility fence is the enforcement — strictly stronger
   than cfdb here. The **established agentry pattern for a cfdb-inexpressible
   boundary** is a `scripts/arch-check.sh` **text-grep tripwire** (precedent:
   `arch-ban-connectionmanager-in-ports` documents this exact `:Use`-model gap
   verbatim and uses the arch-check.sh grep as the load-bearing companion) — NOT a
   cfdb rule. **Residual (dry-run):** `pub(crate)` is crate-granular, so an in-crate
   module could still construct `ContainerSpec`; close the *in-crate* boundary with
   `pub(super)` + `ContainerSpec` defined as a `render` submodule type (strictly
   stronger, no rule needed) — reviewer-claude verifies the chosen visibility achieves
   the in-crate boundary, not just out-of-crate.
3. **Kill the prefix-magic — SCOPE-PINNED (dry-run §15).** Replace the
   `"coder-"/"reviewer-"` name-prefix match **only at the profile-augmentation
   selector** (`augment_role_with_profile`, `spawner/provisioning.rs:273`) with a
   declared `profile_class` field. The prefix appears at **two other sites that are
   OUT of scope**: `lifecycle_ports.rs:276` (the `CoderStarted`-vs-`RoleStarted`
   translator — a comment deliberately defends it as "FSM stays role-kind-catalog-free")
   and `rework_dispatch.rs:430` (coder-only compile-blocker rework). A "kill the
   prefix magic" verb MUST be pinned to the selector or it over-reaches a defended
   site. `profile_class` is additive `#[serde(default)]`-safe; `ProfileClass` is a
   rich enum (`Coder | Reviewer | Other`, not `bool`). The transcript touches **two
   specs**: the field/type is `registry.md ## AgentRole`-owned (the donation); the
   selection *behaviour* is `profile.md ## ProfileRoleSection`-owned.
4. **Cargo** — `provisioning/Cargo.toml` gains `orchestrator-types` (the §5 diamond).
5. **Manifest** — delete the `sidecar` field from the committed substrate manifest
   in the `SidecarSpec`-drop PR (§8).
6. **Doctrine** — `CLAUDE.md` / `captain-doctrine.md` redeploy + topology blocks
   reframed to "reconcile declared `Workload`s," consistent with the GitOps framing.
7. **New `AgentRole.sidecars` field (dry-run §15, render):** the declared per-brief
   sidecar is a NEW top-level field on `AgentRole` (`orchestrator-types`) carrying
   `Vec<ContainerSpec>` (or equivalent) — `McpServer{url}` cannot host it (no
   image/mount/command/probe). Additive, `#[serde(default)]`-safe. Its `## ` heading
   is a `registry.md` donation co-landing with the type.
8. **Registry companion (dry-run §15, podman):** the 1:1 `BriefId→ContainerHandle`
   registry is N-safe for *teardown* (the label reaper) but single-points
   *interactive abort* on the primary. Either widen it to N-per-brief, or document the
   label-reaper reliance — separable, not in the render migration's scope.

---

## 12. Decision log

D1 complete-IaC = GitOps (Captain authors data; `WorkloadBackend` reconciles;
runner = reconciler-not-author). D2 the `Workload` aggregate fills the provisioning
RFC's per-brief hole. D3 unify the *vocabulary*, discriminate the *lifecycle* —
**`Workload = Service(ServiceSpec) | Batch(BatchSpec)` enum-per-variant** so per-kind
invariants are structural (council, ddd+rust-systems). D4 workspace = `Volume{source:
GitClone|HostBind|Persistent|Empty}`; `HostBind` is podman-local/deprecated-for-
cluster (council, clean-arch). D5 ports: `WorkloadBackend.reconcile` (universal) +
`BatchBackend: WorkloadBackend` (`await`/`signal`) — clean ISP (council, solid);
port-in-engine; `Executor.dispatch(RoleSpec)` renders + delegates, no second dispatch
path (council, clean-arch). D6 **verify is the engine's pass, not a backend method**
— preserves observation/mutation separation (council, solid, load-bearing). D7
render is a **pure fn** over pre-fetched records; `provisioning → orchestrator-types`
diamond (council, clean-arch+rust-systems). D8 substitute-never-infer is fenced by
**visibility + module-boundary**, not cfdb data-flow (council, solid). D9
`ContainerProbe` (homonym rename) and `GitClone.sha` adopts `CommitSha` (council,
ddd). D10 the provisioning RFC is FINISHED in Image/ports/secret/verify and
SUPERSEDED in container model, port split, three planes, host-FS workspace mechanism
(§8). D11 podman is the degenerate backend; K3s/Nomad are drop-in adapters fed the
same `Workload`. D12 inter-step gates DEFERRED (recon→write stays a podman Batch-path
detail) — no workflow-engine creep on the aggregate (council, solid).

## 13. Council ledger (4-lens, agent-team, 2026-06-17)

Convened as four named lens-members (TeamCreate unavailable this session; realized
as the `clean-arch`/`rust-systems`/`solid-architect`/`ddd-specialist` agents, each
doing independent discovery against develop, cross-lens merge + contested-resolution
at synthesis, with a re-validation round). **Verdict: UNANIMOUS RATIFY-WITH-
AMENDMENTS.** No outright CONTEST/REJECT.

| Lens | Verdict | Load-bearing finding |
|---|---|---|
| clean-arch | RATIFY-WITH-AMENDMENTS | dep direction sound (model is a true zero-dep leaf); render must be a pure fn with composition-root-assembled inputs; `HostBind` is adapter-coupled |
| rust-systems | RATIFY-WITH-AMENDMENTS | zero seed-JSON migration (cost is on the renderer); `SubstrateSpec` manifest wire-break on `SidecarSpec` drop; render seam = `provisioning→orchestrator-types` **diamond, not cycle**; `#[async_trait]` object-safe |
| solid-architect | RATIFY-WITH-AMENDMENTS | **`verify` must come off the backend port** (observation/mutation separation); `BatchBackend` sub-trait clean but optional; the fence is not cfdb-data-flow-expressible |
| ddd-specialist | RATIFY-WITH-AMENDMENTS | new vocabulary has zero pre-existing spec claims (no split-brain); per-kind aggregate invariants; `Probe` homonym; `GitClone` distinct-from `repo_materialization`; `brief_workspace` GC concepts not subsumed |

**Contested items + resolutions (merge rationale):**

- **C1 (solid, load-bearing) — `verify` on `WorkloadBackend`.** Breaks the
  `Provisioner`-mutates / `*Probe`-observes separation. **Resolved:** verify removed
  from the port; W1–W3 are engine `run_w*` rules over probe I/O; `WorkloadVerdict`
  engine-produced (§5, §7).
- **C2 (clean-arch vs rust-systems+solid) — `WorkloadBackend` trait home.**
  **Resolved:** the `provisioning` engine (port-in-engine, as `Provisioner`/`Baker`/
  the probes); impl in `provisioning-podman`; reconciled with clean-arch's
  no-second-dispatch-path concern via the render-and-delegate `Executor` seam (§5).
- **C3 (solid, ISP) — `await`/`signal` on a `Service`-bearing port.** **Resolved:**
  `BatchBackend: WorkloadBackend` sub-trait carries the Batch-only lifecycle (§5),
  pairing with the enum-per-variant aggregate.
- **C4 (ddd+rust-systems) — struct-with-kind vs enum-per-variant.** **Resolved:**
  enum-per-variant `Service|Batch` over the shared kernel — per-kind invariants
  structural (§4).
- **C5 (solid) — "ordered steps with gates" scope-creep.** **Resolved:** deferred;
  recon→write gate stays a podman Batch-path detail (§6).
- **C6 (clean-arch) — `HostBind` in the model.** **Resolved:** Phase-1 only,
  deprecated-for-cluster, `NotSupported` permitted, moves to a podman extension type
  later (§4).
- **C7 (solid+clean-arch) — the inferred-container fence.** **Resolved:** Rust
  visibility (`ContainerSpec::from_declared`) + cfdb module-boundary, not data-flow
  (§11.2).

**Folded advisories:** `Probe`→`ContainerProbe` (ddd); `GitClone.sha` adopts
`CommitSha` + distinct-from `repo_materialization` (ddd); render is pure with
pre-fetched inputs (clean-arch); the `provisioning→orchestrator-types` diamond +
the `SubstrateSpec` manifest wire-break (rust-systems); `profile_class` declared
field replaces prefix-magic; `WorkloadVerdict`/`ProvisionVerdict` within-context
distinct-from.

**Residual for dry-run:** §10 Q1–Q6 (`BatchBackend` object-safety cost; `Daemon`
arm; fence proxy sufficiency; `RunHandle` reuse; `CommitSha` crate home).

## 14. Re-validation (round 2, 2026-06-17)

The same four members re-validated this v2 against their folded amendments.
**Outcome: UNANIMOUS CONFIRMED.**

| Lens | Re-validation | Note |
|---|---|---|
| clean-arch | CONFIRMED, no residual contest | port-in-engine is *call-site topology, not file location*; daemon holds `Box<dyn Executor>`, never imports `WorkloadBackend` — strictly cleaner; diamond confirmed |
| solid | CONFIRMED (PASSED) | `verify` fully off the port; `WorkloadVerdict`/`ProvisionVerdict` a clean within-context split (shared `CheckOutcome`); `BatchBackend` split correct; gate deferral + fence correction landed |
| ddd | CONFIRMED | per-kind invariants now structural (enum-per-variant); `ContainerProbe`; `repo_materialization` distinct-from; `brief_workspace` GC concepts retained — no orphaned/duplicated heading. Note: §10 Q6 SHOULD→MUST on `CommitSha` once its crate home lands |
| rust-systems | CONFIRMED + 1 mandatory note | A1/A2/A3 + enum-per-variant confirmed; added the `Send + Sync` supertrait + `Arc`-coercion clarification (folded into §5) — implementation note, not a design change |

No residual contest from any lens. Remaining gate after this round: the dry-run-coder
hardening pass (§15), now complete.

## 15. Dry-run-coder hardening pass (round 3, 2026-06-17)

Six read-only dry-run coders, one per implementable slice, confronted v2 against the
develop tree (static reading only, no cargo). **Outcome: no BLOCKED slice; no outright
blocker.** This pass advances the RFC to RATIFIED.

| Slice | Verdict | Load-bearing finding |
|---|---|---|
| model (`provisioning-model` types) | IMPLEMENTABLE | every pattern is already proven in-leaf: `Digest` (private fields + sole validating ctor + hand-written serde) IS the `ContainerSpec::from_declared` visibility fence; `RedisConfigResult`/`CrossWriteResult` (pub enums, struct-variant payloads, derive serde) ARE `Service\|Batch` externally-tagged. Serde note: external tagging, not `#[serde(tag)]` (won't compose with `deny_unknown_fields`) |
| ports (engine traits) | IMPLEMENTABLE-WITH-NOTES | diamond acyclic; `Send+Sync` must match `Executor` (siblings use bare `&dyn`); KEEP `BatchBackend`; REUSE `RunHandle`; `ReconcileOutcome` is engine-side (beside `ConvergeOutcome`) |
| render (the seam) | IMPLEMENTABLE-WITH-NOTES | **declared sidecar = NEW top-level `AgentRole` field** (`McpServer{url}` cannot host it) — confirms the thesis as code. **Precursor slice:** thread `(AgentRole, TeamTopology)` across the port (kill the localpodman.rs:573 + brief_execution_driver.rs:586 double-fetch) so `render` is pure. `profile_class` additive-safe |
| verify (W1-W3) | IMPLEMENTABLE-WITH-NOTES | W1/W2 need **new engine probe ports** (no volume/readiness probe among the 9) — additive, mirroring the existing probes; the W2 `Http{/mcp}` runner reuses the `reqwest` readiness in `sidecar.rs` as its podman-adapter impl. W1 must **disambiguate** "declares `GitClone` but unpopulated" (→ Fail) from "declares no workspace volume" (probe roles → `Empty`, not Fail) |
| podman (the migration) | IMPLEMENTABLE-WITH-NOTES — **sub-slice** | the 1:1 registry is **not a blocker** (the label reaper is already N-container-correct; only interactive abort single-points the primary); `render` must **DRIVE `run_agent`** (permit `preflight` + the registration guard live inside it); manifest named `provisioning/agentry.substrate.json:50-54`. S0–S5 ladder below |
| fences | IMPLEMENTABLE-WITH-NOTES | **cfdb cannot express the module-boundary** (`:CallSite` lacks receiver-type qualification; `:Literal` proxy doesn't fit a struct) → the **Rust visibility fence is primary and sufficient** (compiler-enforced). §11.2 corrected |

**Open questions resolved by the pass:** Q1 (KEEP `BatchBackend` — object-safety cost
nil), Q3 (fence = visibility; cfdb can't express it), Q4 (brief_workspace GC trio
stays; staged), Q5 (REUSE `RunHandle`). Still open for the slice: Q2 (`Daemon` arm —
defer), Q6 (`CommitSha` crate home).

### Implementable slice ladder (from the podman dry-run)

- **S0 (Captain-direct):** spec transcript (the `Workload`-family `##` headings,
  drafted then promoted per slice) + `provisioning/Cargo.toml` gains
  `orchestrator-types` (the diamond) + draft the visibility fence.
- **S-pre:** thread `(AgentRole, TeamTopology)` across the `Executor` port (extend
  `RoleSpec`, eliminate the double-fetch) so `render` can be pure.
- **S1 (model leaf):** the `Workload` value objects + `ContainerSpec::from_declared`
  visibility. No `SidecarSpec` deletion yet.
- **S2 (engine):** `render` pure fn + `WorkloadBackend`/`BatchBackend` trait defs +
  the new `AgentRole.sidecars` field + `profile_class`.
- **S3 (the migration, may split further):** `dispatch` renders→delegates (driving
  `run_agent`); `GitClone` via the existing `workspace.rs`/`mounts.rs`; the sidecar
  becomes a declared member `ContainerSpec` (retire the `role_has_remote_mcp`
  inference); two-pass/gate/RAII/reaper preserved. Sidecar-as-member and
  GitClone-as-volume are separable.
- **S4 (wire-break, co-landing):** delete `SidecarSpec` + the `agentry.substrate.json`
  sidecar block + the two model peer tests (after S3 stops reading
  `SubstrateSpec.sidecar`).
- **S5 (verify):** the `run_w1/w2/w3` engine rules + their new probe ports.
- **Companion (separable):** the registry widening (§11.8); the doctrine reframe (§11.6).

Realized as six individual read-only dry-run coders (a per-slice implementability
confrontation, not a deliberative team — distinct from the §13 council). Four
delivered structured verdicts (`ports`, `render`, `podman`, `fences` — `fences` last,
corroborating the Captain's read and adding the arch-check.sh-grep companion, the
`pub(super)` in-crate residual, and the three-site prefix-magic scope-pin folded into
§11.2/§11.3); two (`model`, `verify`) the Captain confronted directly against the same
files when they idled without reporting — file:line-grounded either way.

## 16. Final council re-pass (round 4, 2026-06-17)

The four lenses re-passed the dry-run-folded RFC (§15), each on the changes in its
lane. **Outcome: no residual contest.**

| Lens | Final | Lane re-pass |
|---|---|---|
| clean-arch | CONFIRM | the **S-pre** precursor realizes A1 — it moves the role/topology fetch to the composition root (killing the `localpodman.rs:573` + `brief_execution_driver.rs:586` double-fetch), so `render` is pure and the engine never fetches its own inputs (daemon→provisioning preserved); `AgentRole.sidecars` rides the existing `orchestrator-types→provisioning-model` edge (additive, `#[serde(default)]`, no cycle); §11.8 registry note correctly separable |
| solid | CONFIRM | §11.2 fence = compiler-enforced visibility (primary) + the established `scripts/arch-check.sh`-grep companion (`arch-ban-connectionmanager-in-ports` precedent), `pub(super)` in-crate residual honestly named — not over-claimed; §7 W1/W2/W3 are **observation** rules over new probe ports, so the observation/mutation separation (Contest 1) still holds |
| rust-systems | CONFIRM (Captain-closed) | lane cross-corroborated: clean-arch independently confirmed `AgentRole.sidecars` no-cycle / `#[serde(default)]`; solid + the verify dry-run confirmed the W1/W2 probe ports additive (mirror the 9); external tagging (not `#[serde(tag)]`) + `pub(super)` established by the model/fences dry-run; `ProfileClass` rich enum. The agent idled without delivering this round; the Captain closed the lane against that evidence |
| ddd | CONFIRM (Captain-closed) | the per-brief `AgentRole.sidecars` is **distinct from** the substrate `SidecarSpec` (which §8/S4 deletes — no coexistence, no homonym; round-1 established zero pre-existing spec claims for the new vocabulary); the prefix-magic scope-pin RESPECTS the comment-defended FSM bounded concern (`lifecycle_ports.rs:276`) by not touching it; `profile_class`'s two-spec ownership (`registry.md` field / `profile.md` behaviour) is clean. The agent idled without delivering this round; the Captain closed the lane against that evidence + its own round-1 findings |

No residual contest from any lane. The full chain: council UNANIMOUS RATIFY-WITH-
AMENDMENTS (§13) → amendments folded → re-validation UNANIMOUS CONFIRMED (§14) →
dry-run-coder hardening, no blocker (§15) → final re-pass, no residual contest (this
§16). The RFC is fully council-blessed and dry-run-hardened. **Awaiting only operator
ack** for transcription (the S0 Captain-direct slice) and the held PR vs `develop`.

## 17. Implementation reconciliation (2026-06-18) — the `WorkloadBackend` port family retired

Spec-first is two-way: when the tree contradicts the RFC, the code is ground truth and
the RFC reconciles. Implementation of the §5 ports diverged, and this section records
the reconciliation. **It supersedes §5's port unification (decision D5, contested items
C2 / C3).** §4 (the `Workload` model), §6 (`render`), §7 (verify-off-the-port), and §8
(the FINISH / SUPERSEDE statute) stand unchanged.

### What was retired

`WorkloadBackend`, `BatchBackend`, and `ReconcileOutcome` (the §5 port family) are
**removed** — the code (`crates/provisioning/src/workload_backend.rs` + the `provisioning`
re-export) and the `## WorkloadBackend` / `## BatchBackend` / `## ReconcileOutcome`
concept headings in `specs/concepts/provisioning.md`.

### Why — the unification did not survive contact with the code

§5's sole justification was unifying the standing `Provisioner` and the per-brief
`Executor` into one `reconcile(Workload)` vocabulary. That unification **never
materialized and was not pulling**:

- **Zero implementations, zero callers.** The three types existed only as trait
  definitions + a re-export. No adapter implemented `reconcile`; nothing called it.
- **The per-brief realization landed on the existing `Executor` port instead.**
  `LocalPodmanExecutor::dispatch` calls `render(role, brief, ws) -> Workload` internally
  and realizes it directly; the sidecar slice (`reconcile_declared_sidecars`) realized
  declared members **bypassing** `reconcile()`. `BatchBackend` was shape-identical to
  `Executor` (`reconcile(Workload)` vs `dispatch(RoleSpec)`, same `await_outcome` /
  `signal`) — and since `dispatch` already renders `RoleSpec → Workload`, the `Workload`
  is in hand without a second port.
- **The substrate path stayed separate and works.** `Provisioner` / `converge_substrate`
  serves the `Service` side with `ConvergeOutcome` — which already carries
  `AlreadyConverged`, the idempotent no-op `ReconcileOutcome` merely duplicated.
- **Executor selection became declared data anyway** (`executor-is-data`):
  `build_executor` selects the adapter from `cfg.substrate_class` at the composition
  root — the "executor is a parameter, never hardcoded" goal, reached without
  `WorkloadBackend`.

### Runtime-agnosticism is preserved without the port

The "could a NomadBackend consume the same `Batch` unchanged?" test passes via
`render() -> Workload` (backend-agnostic declared data) + the `Executor` port (the
realization seam, data-selected from `substrate_class`). A future `NomadExecutor:
Executor` consumes the same rendered `Workload`. `WorkloadBackend` was unification
ceremony, not a capability.

### Adversarial verification

A read-only skeptic (clean-arch lens) was tasked to **defend keeping** the port family
and **conceded RETIRE**: the one valid keep-argument — the `Service` arm cannot ride
`Executor.dispatch(RoleSpec)`, so it "needs" `reconcile(Workload)` — is a reason to
**build the slice IF the unification is ever pursued**, not to keep unbuilt scaffolding;
`Provisioner` serves the substrate today with zero degradation.

### Slice-ladder impact (revises §15)

- **S2's port defs** (`WorkloadBackend` / `BatchBackend` / `ReconcileOutcome`) are
  retired; the rest of S2 (`render`, `AgentRole.sidecars`, `profile_class`) stands.
- **S3 (the keystone) proceeds directly in `Executor.dispatch`** — realize the primary
  container as a declared member exactly as the sidecar slice already did, retiring
  `build_run_command` / the apt bootstrap behind the declared-member realization. No
  `reconcile()` layer to build.
- **S5 verify (W1 / W2 / W3, `WorkloadVerdict`) is unaffected** — §7 already made it the
  engine's verify pass over probe-I/O ports, never a backend method, so it never
  depended on `WorkloadBackend`.

### Distinct-from (no homonym left behind)

The Reconciler's own `ReconcileOutcome` (`specs/drafts/reconciler.md` — the brief-state
`Reconciled | Skipped{SkipCause}` outcome) is a **separate concept in a separate bounded
context** and is unaffected; retiring the provisioning `ReconcileOutcome` removes a
future cross-context homonym.

---

## 18. Adapter-home reconciliation (2026-06-20) — `execution-podman`, not `provisioning-podman`

§17 retired the `WorkloadBackend` port family and landed the per-brief realisation on
`Executor.dispatch` calling `render() -> Workload` — but it inherited from the now-superseded §5
the phrase "the `LocalPodmanExecutor` impl (in `provisioning-podman`)" and otherwise left the
**adapter crate home** implicit. A four-lens field-council (`council/podman-audit/`, agent-team)
audited every podman occurrence and corrected it: the per-brief Execution podman adapter does NOT
belong in `provisioning-podman` — that is the **substrate** context's adapter, and folding
Execution into it is the bounded-context blur the audit named (provisioning-podman holds two
contexts' adapters today).

**Correction:** `LocalPodmanExecutor` + the realisation `render`'s output drives (the spawner
tree's `build_run_command` / member spawn / teardown, plus the operational reap/liveness the
operational-lifecycle slice placed in `provisioning-podman`) home in a **NEW `execution-podman`
crate** — the Execution context's one podman adapter, below the `Executor` port.
`provisioning-podman` narrows to substrate-only. The §8 SUPERSEDE row "§7 spawner fold (MOVE podman
code → …)" updates its destination from `provisioning-podman` to **`execution-podman`**. The render
seam (§6) is unchanged — the engine still publishes the declared `Workload`; the Execution adapter
consumes and realises it, now from its own crate. The full design (the crate cut + the widened
operational `Executor` port + the per-brief-vs-fleet homonym) is `RFC-orchestration-substrate §10`;
the ground diagnosis + converged target are `council/podman-audit/{ground-ledger,phase2/target}.md`.
**No reversal of §17** — this finishes the home it left implicit.
