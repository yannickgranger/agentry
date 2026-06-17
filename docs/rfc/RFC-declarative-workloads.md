# RFC: Declarative Workloads — completing IaC with an orchestrator-agnostic backend

- **Status:** Draft (Proposed pending council). Authored by Captain as the
  successor to `RFC-provisioning-bounded-context`. NOT ratified — requires the
  4-lens agent-team council (clean-arch · rust-systems · solid · ddd) + a
  dry-run-coder hardening pass before transcription, per the house pipeline.
- **Date:** 2026-06-17
- **Author:** Captain
- **Supersedes (in part):** `RFC-provisioning-bounded-context` — see §8 (the
  finish/supersede statute). This RFC does NOT discard that work; it **completes
  it**. Four of its five pieces are the foundation this builds on.
- **Relates to / composes with:** `RFC-orchestration-substrate` (the `Executor`
  port — GENERALIZED here), `RFC-runtime-crate-topology` (Phase 1 landed),
  `RFC-ra-query-sidecar-semantic-index` (the sidecar — RE-HOMED from code to
  data, §8), `specs/concepts/{provisioning,brief_workspace,target_repo,repo_materialization}.md`.
- **Pipeline:** Design authority. On ratification → transcribed into
  `specs/concepts/provisioning.md` (the new `Workload` family) + the cfdb fences
  (§7, §11). Specs pre-exist slices.
- **Naming note (per `RFC-provisioning §8` discipline):** the bounded context
  stays **`Provisioning`** (extend, do not re-home). The new aggregate is
  **`Workload`**; the unifying port is **`WorkloadBackend`** (chosen to avoid the
  taken symbols `Executor`/`Provisioner`/`Reconciler`/`Orchestrator`). Symbol
  names are confirmable at spec time; the concepts are fixed.

---

## 0. Summary

`RFC-provisioning-bounded-context` modeled the **durable substrate** (redis trio,
network, meili) as declarative data reconciled against declared state — real IaC.
But it left the **per-brief workload** (the agent container + its sidecar + its
workspace) as imperative code, and bolted the ra-query sidecar onto the substrate
aggregate where a per-brief container has no home. The result is a **hybrid**: a
container's image is *data* when it is the coder (`seed/roles/*.json`) and *code*
when it is the sidecar (`const RA_QUERY_SIDECAR_IMAGE = "rust:1.96"` +
`ra_query_sidecar_run_args(...)` in `spawner/sidecar.rs`); a workspace is a host
bind-mount because that is the only mechanism wired, never a declared volume.

This RFC closes the hybrid. It introduces the one concept the provisioning RFC
left as a hole — the **`Workload`**: an orchestrator-agnostic, declared unit of
co-scheduled containers sharing a network and volumes — and unifies the
`Provisioner` (standing) and `Executor` (per-brief) ports into one
**`WorkloadBackend.reconcile(Workload)`**. The substrate and the per-brief unit
become the **same kind of thing** (a `Workload`) discriminated by a declared
`kind: Service | Batch`. podman-today is the degenerate backend that hand-rolls
the reconcile loop (spawn + probe + kill) that K3s/Nomad provide natively;
those land later as drop-in adapters fed the **same** `Workload`.

The thesis, stated plainly: **complete IaC for agentry is GitOps.** The Captain
authors desired-state data (Service workloads = substrate; Batch workload
templates = role/topology data; pinned image digests; rollout policy). The
`WorkloadBackend` reconciles actual → desired. The verify battery is its
conformance contract. **"Runner, not composer" = "reconciler, not author."**

---

## 1. Motivation — the hybrid, and the boot blocker it produced

The fleet-boot blocker that occasioned this RFC: every coder brief failed because
the ra-query sidecar mounted an **empty `/workspace`** and rust-analyzer reported
no projects. A prior session chased `resolve_repo_for_brief` → `Project` →
`repo_url` for the cause. That was debugging the **podman adapter's plumbing**,
because there was no declared unit above it to point at. The real chain:

1. The sidecar is **code**: `spawner/sidecar.rs` hardcodes the image, port,
   network, mount, and argv; `localpodman.rs::maybe_spawn_ra_query_sidecar`
   **infers** its existence from `role_has_remote_mcp(&role)` and reaches into
   daemon-internal workspace state (`ws.host_path.clone()`) to bind it `:ro`.
2. The mount is a **host bind-mount** of a daemon-allocated git worktree
   (`workspace.rs`: `git clone --bare` + `git worktree add` under `.clones/`).
   When `resolve_repo_for_brief` returns `Ok(None)` — which, post-intake-Gate-3,
   happens iff `payload.base_branch` is absent — the workspace falls back to
   empty-scratch, and the sidecar dutifully mounts an empty dir.
3. Nothing verifies that the sidecar's workspace is populated. The guard checks
   `ws.is_none()`, never "ws is empty-scratch."

None of these three is a bug to patch in isolation; together they are the
**signature of the missing `Workload` concept**. With the workspace declared as a
`Volume{source: GitClone{target_repo, sha, branch}}` consumed by both the coder
container (`:rw`) and the ra-query container (`:ro`), the failure becomes a
**per-unit verify failure named at the unit** — "workspace volume not
materialized" — caught before the primary container starts, not a rust-analyzer
mystery three containers deep.

The deeper scars the provisioning RFC already named are the same class:
**#2004** (a sidecar *up* but MCP-dead) is an unrun **readiness probe**; the
**soft-fail mount-skip** is the absence of a declared **volume contract**.

---

## 2. The design forces (the grills that produced this shape)

This RFC is the output of an adversarial self-grill against two constraints the
operator set: **(a) a `Workload` must run on any orchestrator** (Nomad, K3s,
Docker Swarm); **(b) the workspace may not be *mounted* but *cloned*** in future.
The load-bearing results:

- **A Rust type is the schema, not the infra.** Having `Volume`/`ImageRef` as
  Rust types is fine — they are what `seed/*.json` deserializes *into*. Infra is
  data when the *values* live in committed data the Captain edits without
  recompiling. `SidecarSpec{image,mcp_port,mcp_path}` + the `~33 pub const`
  literals (`MountPaths`/`EnvKeys`/…, kept as `const` *specifically so the spec
  dialect ignores them*) are the values-as-code that this RFC retires.

- **A container is a generic unit; a mount is a generic field.** `seed/roles/*.json`
  already declares agent containers as data (image, mounts, workspace_mount,
  mcp_servers, entrypoint). The sidecar is the one container left as code. Stop
  special-casing it: the same `ContainerSpec`/`Volume` vocabulary declares every
  container, primary or sidecar.

- **`Workload.kind` is declared, never inferred (the over-unification grill).**
  Collapsing substrate and per-brief unit into one *flat* shape would force the
  backend to re-infer StatefulSet-vs-Job. Real orchestrators discriminate
  workload kind natively; agentry must too — as **data**. Hence `kind: Service |
  Batch` (§4). The unification is of the *vocabulary*, not the *lifecycle*.

- **The renderer substitutes; it never infers (the legality grill).** Of ~39
  structural decisions in today's spawn path, the only true topology composition
  — *which* roles run in *what* order — is already data (`TeamTopology`). Every
  other decision is a declared-field lookup, a per-brief parameter substitution,
  or a heuristic that reduces (adapter mechanics, an undeclared-data gap, or a
  verify gate). **No irreducible inference exists** → runner-not-composer is
  fully achievable. The two heuristics that are genuine inference —
  `role_has_remote_mcp → add sidecar`, and the `"coder-"/"reviewer-"` profile
  name-prefix magic — are split-brains this RFC kills by making the data explicit.

- **"Run anywhere" is not free.** A scheduler needs declared **resources** +
  **placement**; podman-local ignores them. The model carries them as optional
  data (adapter-honored), or it stays secretly single-host (§4, P9).

- **Verify must reach the per-brief unit.** `ProvisionCheck` verifies the
  substrate at boot; it never verifies a per-brief unit's workspace volume — the
  exact gap that hid the boot blocker (§7, P10).

---

## 3. Boundary & doctrine — GitOps

> **Complete IaC = the Captain authors desired state as data; a `WorkloadBackend`
> reconciles actual → desired; the verify battery is the convergence/health
> contract; "runner, not composer" is "reconciler, not author."**

The three planes the provisioning RFC separated (plumbing-convergence-delegated /
topology-Captain-primitive / redeploy-atomic) collapse into one: **declare desired
`Workload`s; the backend converges them with health gates.** They differ only in
cadence and blast radius — which a real backend expresses as rollout policy
(rolling update, max-unavailable, disruption budgets), all **data**. The 10-step
flock/dev-down/up redeploy ceremony (`provisioning §6`) is **the podman backend's
hand-rolled rollout** — the reconcile loop podman lacks — not a core ceremony.

The Captain's authority is preserved exactly: authoring topology + **deciding the
apply** is committing/seeding the desired-state edit. The provisioning RFC's
Captain-invoked quiesce/drain/apply primitive (`§8`) survives as the GitOps apply
gate (park intake → drain in-flight → apply data → release).

**Distinct from the Reconciler** (`specs/drafts/reconciler.md`): that repairs
running *brief state* mid-flight (FSM transitions). `WorkloadBackend` reconciles
the *execution environment* (containers/volumes/network) at bring-up. Different
question, lifecycle phase, owning concern. If the Reconciler ever re-verifies
mid-flight, it *consumes* a `WorkloadVerdict`.

---

## 4. The declarative model (additions to `provisioning-model`)

`provisioning-model` (the pure leaf crate from `provisioning §3.2/§3.3`) gains the
`Workload` family. Prose contracts (graph-specs concept-equivalence; specs carry
no code fences — the coder owns signatures):

- **`Workload`** — the aggregate root for one reconcilable unit: a `name`, a
  `kind`, its `containers` (one primary + zero-or-more sidecars/init steps, all
  sharing the unit's network and volumes), its `volumes`, its `network`
  reference, and optional `resources`/`placement`. The substrate is a set of
  `Service` workloads; a per-brief execution unit is one `Batch` workload.

- **`WorkloadKind`** — the rich discriminant the backend maps onto its native
  type (never inferred):
  - **`Service`** — standing, reconciled-to-stay-up: carries stable identity,
    restart policy, and replica count. Maps to StatefulSet/Deployment (K3s) /
    `service` job (Nomad) / a restart-policy container (podman). redis-trio,
    meili, the network attach here.
  - **`Batch`** — run-to-completion: carries completion + on-failure semantics.
    A crashed `Batch` is a **brief outcome**, not a restart. Maps to Job (K3s) /
    `batch` job (Nomad) / `podman run` + await (podman). The coder + its ra-query
    sidecar are one `Batch`.

- **`ContainerSpec`** — a member container: an `ImageRef`, a `command`, `env`
  (declared key/value or reference), `volume_mounts` (a `Volume` by name at a
  path, ro/rw), `ports`, `probes`, optional `resources`. The image-free domain
  `RoleSpec` (provisioning §4 R4) resolves *into* a `ContainerSpec` at render time.

- **`Volume`** — a named unit-scoped volume with a `source` **strategy**. The
  member containers mount it by name; mount-vs-clone is the source's concern, not
  the container's.

- **`VolumeSource`** — the strategy, realized by the backend:
  - **`GitClone { target_repo, sha, branch }`** — the workspace. The
    `(target_repo, sha, branch)` tuple is exactly what `resolve_repo_for_brief`
    resolves today; here it is **declared data on the volume**. Realized as a
    bind-of-worktree (podman) or a git-sync init-container + emptyDir (K3s). This
    is where "we may clone, not mount" lives — the same declaration, two backends.
  - **`HostBind { host_path }`** — the podman-local today path (adapter-only on a
    cluster).
  - **`Persistent { id }`** — stateful (redis AOF); maps to a PVC. `Service`-only.
  - **`Empty`** — scratch (the `/recon` dir).

- **`Probe`** — declared readiness (`Tcp | Http{path} | Exec`, timeout, retries).
  Run natively by the backend (K3s/Nomad readiness gates); the podman backend
  runs agentry's loop. An `Http{path:/mcp}` probe is the structural fix for #2004.

`ImageRef`, `ImageManifest`, `RedisInstance`, `NetworkSpec`, `MeiliManifest`,
`SccacheSpec`, `SubstrateSpec` from `provisioning §4` are **retained** — they
become the `Service`-kind desired-state. `SidecarSpec` is **removed** (§8). The
`~33 pub const` literals become `ContainerSpec`/`Volume` fields (data) or
backend-rendered naming functions of the unit id (not standing consts).

**Storage (real IaC, no hybrid):** `Service` workloads serialize to the committed
`provisioning/*.json` manifests (`provisioning §15 Q2`); `Batch` workload
*templates* live in the role/topology seed layer (`seed/roles/*.json` +
`seed/topologies/*.json`) the Captain already authors. Changing a sidecar image,
adding a sidecar, or changing a mount is a **data edit + reseed**, zero recompile.

**P9 — resources/placement** are optional `ContainerSpec`/`Workload` fields,
ignored by the podman backend, honored by K3s/Nomad. Absent them the model is
secretly single-host.

---

## 5. The port — `WorkloadBackend` (unifies Provisioner + Executor)

The provisioning RFC has two ports for "make this declared thing exist":
`Provisioner.converge(SubstrateSpec)` (standing) and `Executor.dispatch(RoleSpec)`
(per-brief). They are the same verb at two lifecycles. This RFC unifies them:

- **`WorkloadBackend`** — `reconcile(&Workload)` converges actual → desired
  (idempotent; for `Service`, ensure-up; for `Batch`, dispatch + run);
  `await(handle)` yields a `Batch` outcome; `signal(handle, sig)`; and
  `verify(&Workload)` returns the per-unit `WorkloadVerdict` (§7). Rich-enum
  returns, no `bool` outcomes (dialect).
- **`Executor.dispatch(RoleSpec)` is the `Batch` degenerate case**, preserved as
  the domain-facing seam (image-free `RoleSpec` in; provisioning renders it to a
  `Workload{kind:Batch}` — §6 — and reconciles). The `Executor` relocation to
  `orchestrator-types` (`provisioning §11 P-Executor`, landed) is the seam the
  `Workload` parameter plugs into.
- **Adapters:** `provisioning-podman` (degenerate backend: `reconcile` = `podman
  run` + probe loop + label-sweep teardown — today's `LocalPodmanExecutor` +
  `PodmanSpawner` + `PodmanProvisioner`, now *driven by the Workload* instead of
  hardcoded). Future `provisioning-k3s`/`provisioning-nomad` render the native
  manifest and submit; for them, GitClone→init-container and probe→native gate
  come **free**, because they were never in the model — only in the adapter.

---

## 6. The render seam — substitute, never infer (the legality boundary)

Provisioning RESOLVES `(role, topology, brief) → Workload{kind:Batch}` by **pure
substitution over declared data**:

- read the role's **declared** containers (primary + **declared** sidecars) and
  volumes from the role/topology record;
- bind brief parameters: `target_repo`/`sha`/`branch` → the `GitClone` volume
  source; brief id → the unit/container names; resolved secrets/endpoints → `env`
  values (via the `SecretSource` port + `Config`).

The renderer **MUST NOT infer structure.** Specifically retired:

- `role_has_remote_mcp → spawn a sidecar` — sidecars are declared `ContainerSpec`s
  on the role; the renderer includes the declared ones, it does not invent them.
- the `"coder-"/"reviewer-"` profile **name-prefix** magic
  (`augment_role_with_profile`) — the role declares its profile-class as a field;
  rename-safety restored, split-brain killed.

**Enforced:** a cfdb fence bans the renderer constructing a `ContainerSpec`/
`Volume` not traceable to a declared field (the executable form of
runner-not-composer). The profile/pack merge stays — it is a deterministic
*overlay of declared layers* (role + packs + `.agentry/profile.toml`), not
inference.

**Inter-step gates as declared dependency + engine verifier.** The recon→write
gate (`recon_decision_gate` — write pass blocked until a valid `ReconDecision`
artifact exists) is **not** composition; it is the same shape as `ProvisionCheck`
(a declared gate contract realized by an engine predicate). It generalizes: a
`Workload` may declare ordered steps with gates; the engine verifies, it does not
infer the topology.

---

## 7. Verify — extend the battery to per-Workload units

`ProvisionCheck` (`provisioning §9`: R1–R3, N1, M1, I1, I2, U1, D1) is **retained**
for `Service` workloads (the substrate, at boot/redeploy). This RFC **extends** it
to per-`Batch`-unit readiness (`WorkloadVerdict`), run by the backend before a unit
is marked ready:

- **W1 — volumes materialized.** Every `GitClone`/`Persistent` volume is populated
  (a `GitClone` resolves to the declared `sha`; an empty clone is `Fail`). **This
  is the boot blocker, caught structurally and named at the unit.**
- **W2 — member probes pass.** Each container's declared `Probe` succeeds (the
  `Http{/mcp}` probe closes #2004).
- **W3 — intra-unit wiring.** Members reach each other on the shared network
  (localhost in a pod; by-name on the podman backend's `agentry-net`).

`CheckOutcome = Pass | Fail{expected,actual} | Degraded{reason}` is reused.

---

## 8. Statute — what to FINISH vs SUPERSEDE in `RFC-provisioning-bounded-context`

The provisioning RFC was **preparation**: it built four of the five pieces this
needs. This RFC is a *successor*, not a repudiation.

### FINISH (retain and complete — the foundation)

| Provisioning § | Piece | Why it survives |
|---|---|---|
| §3.2 / §3.3 | 4-crate hexagonal cut + dependency-direction fence | exactly the seams that make podman *an* adapter and K3s/Nomad future ones |
| §11 P-Executor / P1 / P2 | port + type relocations to `orchestrator-types` | the seam the `Workload` port plugs into; **do these first, unchanged** |
| §5 | Image layer (`ImageRef`+digest, `ImageManifest`, glibc-safe bake, I1/I2) | orchestrator-agnostic and correct; every backend pins digests |
| §6.1 | `SecretSource` port (refs-not-values, apply-time, `RedactedPassword`) | the **port** survives; the 0600-`redis.conf`-mount is one *backend realization* (K8s-Secret/Vault are future adapters) |
| §9 | `ProvisionCheck` battery | the conformance contract for `Service` workloads; **extended** (not replaced) by §7 W1–W3 |
| §15 Q2 | `SubstrateSpec` → committed `provisioning/*.json` | real IaC data; **generalized** to "all `Service` workloads as manifests" |

### SUPERSEDE (the model/decomposition is replaced)

| Provisioning § | Superseded by |
|---|---|
| §4 `SidecarSpec` in `SubstrateSpec` | the sidecar is a **member `ContainerSpec` of a `Batch` `Workload`**, declared in role/topology data — not a substrate singleton |
| §4 `~33 pub const` literals (deliberately dialect-invisible) | `ContainerSpec`/`Volume` **fields** (data) + backend-rendered naming |
| §3.4 three planes | one **reconcile** model (§3); rollout = policy data + native rolling update |
| §3.7 `Provisioner` + `Executor` split | unified `WorkloadBackend.reconcile(Workload)` (§5); `Executor.dispatch(RoleSpec)` = the `Batch` degenerate render |
| §2 "Configure = customize with **code** (mounts/env/entrypoint)" | mounts/env/entrypoint are **`Workload` data** |
| §7 the spawner fold (MOVE podman code, keep imperative spawn) | **render `RoleSpec→Workload` (engine, pure) + reconcile (adapter)**; `build_run_command`/`maybe_spawn_sidecar`/`materialize_mcp_config` become the podman backend's *realization* of a declared `Workload` |
| `brief_workspace.md` host-FS lifecycle (bare-clone/worktree/orphan-sweep/GC) as **core** | demoted to the **podman backend's realization** of a `Volume{source:GitClone\|HostBind}`; `WorkspaceRef`(Local/Remote) is subsumed by `VolumeSource` |

### Sequencing impact

The provisioning RFC's **Phase 0** (port/type relocations) and **Phase 1** (the
crate cut + Image layer + `ProvisionCheck` spine) proceed **unchanged** — they are
the foundation. This RFC **redirects Phase 2**: instead of "MOVE the spawner tree
to `provisioning-podman` and keep it imperative," Phase 2 adds the `Workload`
family to `provisioning-model`, builds the render seam (§6) and `WorkloadBackend`
(§5), and the podman adapter realizes a declared `Workload`. Phase 3 (topology
primitive) is unchanged (it is the GitOps apply gate, §3).

---

## 9. The boot blocker, dissolved

`resolve_repo_for_brief`'s `(repo_url, base_branch)` **is** the `GitClone` volume
source. "Empty-scratch workspace" **is** "the unit declares no workspace volume."
The sidecar's `:/workspace:ro` **is** the ra-query `ContainerSpec` mounting the
`workspace` volume read-only. W1 (§7) fails an unpopulated `GitClone` **by name, at
the unit, before the primary starts.** There is no `resolve_repo_for_brief` chase
because there is no host-dir plumbing to debug — only a declared volume that is
either materialized or reported `Fail`.

The narrow code-level trigger (for the record): intake Gate 3 guarantees
`target_repo`, so `resolve_repo_for_brief` returns `Ok(None)` only when
`payload.base_branch` is absent → empty-scratch → empty mount. In the data model
that is a missing `GitClone.branch`, rejected at render/verify, not a silent
runtime downgrade.

---

## 10. Open questions (for council)

1. **`WorkloadBackend` symbol** — confirm the name (vs `WorkloadRuntime`); confirm
   `Executor.dispatch(RoleSpec)` is retained as the domain seam atop it.
2. **`WorkloadKind` arms** — `Service | Batch` now; is a `Daemon` (per-node) arm
   needed before a backend requires it, or deferred (ports leave room)?
3. **Render home** — the `RoleSpec→Workload` render is engine (orchestrator-agnostic)
   → backend (native realize). Confirm the split; confirm the cfdb
   "no-inferred-container" fence is expressible.
4. **`brief_workspace.md` demotion** — confirm the host-FS lifecycle re-homes to
   `provisioning-podman` adapter doc + a `VolumeSource::GitClone` concept, vs a
   staged migration that keeps `BriefWorkspace` as the podman realization type.
5. **Resources/placement shape** (P9) — minimal optional fields now, or deferred to
   the first non-podman adapter.

---

## 11. Companion edits the mechanics force (each lands with its slice)

1. **Spec transcript** — the `Workload`/`WorkloadKind`/`ContainerSpec`/`Volume`/
   `VolumeSource`/`Probe`/`WorkloadBackend`/`WorkloadVerdict` concepts into
   `specs/concepts/provisioning.md`; `brief_workspace.md` demoted (§8); `## SidecarSpec`
   removed; `ProvisionCheck` extended with W1–W3.
2. **cfdb fence** — `arch-ban-renderer-inferred-container.cypher`: the render seam
   may not construct a `ContainerSpec`/`Volume` not traceable to a declared field
   (one rule, zero existing violations, lands with the render slice).
3. **Kill the prefix-magic** — replace `"coder-"/"reviewer-"` name-prefix matching
   with a declared profile-class field (`registry.md` donation).
4. **Doctrine** — `CLAUDE.md` / `captain-doctrine.md` redeploy + topology blocks
   reframed to "reconcile declared `Workload`s," consistent with the GitOps framing.

---

## 12. Decision log

D1 complete-IaC = GitOps (Captain authors data; `WorkloadBackend` reconciles;
runner-not-composer = reconciler-not-author). D2 the `Workload` aggregate fills the
provisioning RFC's per-brief hole. D3 unify the *vocabulary*
(`ContainerSpec`/`Volume`/`Network`), discriminate the *lifecycle*
(`kind: Service | Batch`) — the over-unification grill: never let the backend
re-infer StatefulSet-vs-Job. D4 workspace = `Volume{source: GitClone|HostBind|
Persistent|Empty}` — mount-vs-clone is a backend realization of a declared source.
D5 unify `Provisioner`+`Executor` → `WorkloadBackend.reconcile(Workload)`;
`Executor.dispatch(RoleSpec)` is the `Batch` degenerate render. D6 the renderer
substitutes, never infers (legality); cfdb-fenced; kill the sidecar-trigger and
profile-prefix inferences. D7 extend verify to per-unit W1–W3; W1 catches the boot
blocker structurally. D8 resources/placement are declared optional data (run-anywhere
is not free). D9 the provisioning RFC is FINISHED in its Image/ports/secret/verify
foundation and SUPERSEDED in its container model, port split, and three-plane
decomposition (§8). D10 podman is the degenerate backend; K3s/Nomad are drop-in
adapters fed the same `Workload`.

## 13. Council requirement

NOT ratified. Convene the 4-lens agent-team council (clean-arch · rust-systems ·
solid · ddd) per `§2b`, each confronting this draft against the develop tree, then
a dry-run-coder implementability pass — the same process that hardened the
provisioning and ra-query RFCs. Ledger to be appended here on ratification.
