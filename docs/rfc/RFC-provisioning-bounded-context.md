# RFC: Provisioning — the infrastructure-as-code bounded context

- **Status:** ⛔ OBSOLETE (2026-06-20) — fully discharged; no longer design authority. See the banner below.
- **Date:** 2026-06-14
- **Authors:** Captain, with two agent-team passes (a fold-arbitrage council + a four-surface adversarial corpus cross-check)
- **Relates to / composes with:** `RFC-orchestration-substrate` (the `Executor` port — REUSED), `RFC-runtime-crate-topology` (RATIFIED, Phase 1 landed), `RFC-engine-isolation-step-recipe-rule` (RATIFIED; crate triad **not yet landed** — see §3.5), `RFC-ra-query-sidecar-semantic-index` (the `RaQuerySidecarGuard` RAII contract — REUSED), `docs/substrate-isolation-and-profile.md` (the existing assembly surface — EXTENDED), `specs/drafts/reconciler.md` (the Reconciler — DISTINCT, §3.6)
- **Pipeline:** Design authority. On ratification → transcribed into `specs/concepts/provisioning.md` (+ the donation/correction edits enumerated in §11) + the cfdb fence. Specs pre-exist slices.
- **Naming note:** v1 of this RFC named the context "Substrate." That collides with three already-owned meanings (the intelligence/valuation plane, the container-isolation plane, and `SubstrateClass`) plus the taken symbols `ProbeOutcome`/`ProbeError`/`SubstrateProbe` and the `agentry:substrate:` keyspace. v2 renames the context to **`Provisioning`** and the verify types to **`ProvisionCheck`/`ProvisionVerdict`** under the `agentry:provision:*` keyspace. See §3.6 for the distinct-from callouts.

---

> ⛔ **OBSOLETE (2026-06-20) — fully discharged; do NOT cite this RFC for design
> or implementation.** Every part now has a living home, so nothing should
> reference it. The body below is kept only as the historical design record (the
> council/ratification rationale); it is NOT current.
>
> - **Retained foundation → transcribed into the enforced contract.** The Image
>   layer (`ImageRef`/`Digest`/`ImageManifest`/`BuilderRecipe`/`ImageProbe`), the
>   `ProvisionCheck`/`ProvisionVerdict` verify battery, the `SecretSource` port,
>   and `Provisioner` all live in **`specs/concepts/provisioning.md`** (graph-specs
>   enforced) + the `provisioning*` crates + the `arch-check.sh` dependency-direction
>   fence. The spec is the living truth; this RFC is not.
> - **Model/decomposition → superseded by
>   [`RFC-declarative-workloads`](./RFC-declarative-workloads.md).** Its **§8
>   FINISH/SUPERSEDE statute** is the authoritative ledger for §2 / §3.4 / §3.7 /
>   §4 / §6 / §7.
> - **§3.2's dependency graph is STALE and biased — do NOT use it.** The line
>   *"orchestrator-runtime (daemon) deps → engine + **podman**"* bakes the concrete
>   adapter into the daemon — the origin-claude no-hardcoded-podman bias
>   (`feedback_no_hardcoded_podman_default`). The doctrine-correct model already lives
>   in **`specs/concepts/provisioning.md ## SubstrateClass`**: the `Executor` /
>   `Provisioner` adapter is **selected from `Config.substrate_class` at the
>   composition root**; the daemon core names no concrete backend (`spawner.md:378`,
>   `configuration.md`). A `NomadExecutor` / `K3sExecutor` is a drop-in adapter
>   selected the same way. Only the back-dep (`provisioning* ↛ orchestrator-runtime`)
>   is a real fence (live in `arch-check.sh`).
> - **Infra vs topology reconciliation.** Infra convergence is the
>   executor/`Provisioner`'s job at bring-up (CLI / standalone; platform-native
>   under Nomad/k3s) — never a daemon in-loop control plane. The reconciliation
>   agentry owns is **topology**, specced separately in
>   **`specs/drafts/topology_reconciler.md`** (`DeclaredTopology` vs `ActualTopology`
>   → spawn/scale via the executor; Captain-invoked now, autonomous-per-fleet later).

## 0. Summary

Agentry has no explicit **infrastructure** bounded context. The contract that defines an agent's execution environment — *what redis instances exist on what network with what policies; what base images the fleet runs on; what gets injected at spawn; the redeploy ceremony and its SHA fences* — is split across surfaces that agree only by convention, with **no equivalence fence and no verification member**.

This RFC folds that scatter into one new bounded context, **`Provisioning`**, realized as a 4-crate hexagonal cut with the layer separation carried by **crates + ports** (so a future split into independent contexts is a manifest move, not surgery). Provisioning becomes **declarative data reconciled against declared state**, **provably whole** via a deep behavioral verify battery (`ProvisionCheck`), **infra-agnostic** (podman today; K3s/nomad as future adapters) and **forge-agnostic**. The pure substrate bootstraps and self-verifies **in isolation, with no daemon and no briefs** — that standalone artifact is deliverable #2.

v2 is a corpus-reconciled rewrite: it composes with the ratified crate-topology RFCs against *develop reality*, **extends** (never re-homes) the owned `PendingRedeploy`/`Executor`/`TraceWriter`/`SccacheConfig` concepts, reframes the live-topology concern as a **Captain-invoked primitive** (not an agentry-owned control loop — preserving "runner, not composer"), and enumerates every companion doctrine/fence edit its mechanics force.

---

## 1. Motivation — the scars, honestly grounded

Recent fleet-time losses trace to execution-environment failures that no test caught because the environment had no typed contract and no verify gate:

- **#1268 / #1270** — sccache write volume filled the state-redis AOF → ENOSPC. The three-instance separation that prevents it is prose, not an executable check.
- **#2004** — a ra-query sidecar that was *up* (podman ps green) but *MCP-dead* (404) → silent grep degradation. Existence checks pass a broken sidecar; only a behavioral probe catches it.
- **#1866** — double-daemon, because the instance-lock contract is not gated at bring-up.
- the spawner's **soft-fail mount-skip** silently downgrades a brief when a host binary is absent (`substrate-isolation-and-profile.md:163-179`).

**The corrected surface inventory** (v1 wrongly claimed "nothing centralizes this"; in fact one surface partly does):

| # | Surface | Centralizes today | Gap |
|---|---|---|---|
| 1 | `seed/roles/*.json` | image, mounts, permits, entrypoint, substrate class | no verify that declared mounts/permits resolve at spawn |
| 2 | `seed/packs/*.json` | binaries, allowed-tools, bootstrap | no verify pack binaries are present |
| 3 | `.agentry/profile.toml` | which packs apply, gates (additive-only merge) | no whole-environment check |
| 4 | **operator/host state** (`~/.local/bin`, `~/.config/agentry`, the host binary-cache) | — | **centralized nowhere, verified nowhere** |
| — | the justfile | the redis trio + network + redeploy ceremony (imperative shell) | untyped; no equivalence fence to seed/spawner |

The genuine gaps Provisioning closes: **(a)** the operator/host surface is uncentralized and unverified; **(b)** *no surface owns whole-environment verification* — assembly is declared across 1–4 but nothing checks the assembled result is whole before work runs (the failure class `just redeploy`'s SHA-fence addresses ad-hoc, for fleet binaries only). Provisioning REUSES surfaces 1–4 as assembly inputs and ADDS the verification member + the operator-surface declaration.

---

## 2. Boundary & philosophy

> **Provisioning = the operational lifecycle envelope, `redeploy → merged`, that must be provably *whole* (a deep behavioral verify battery + observable events) over a durable execution environment — expressed infra-agnostic (podman today; K3s/nomad tomorrow) and forge-agnostic — as declarative data reconciled against declared state.**

Layers (Packer / Terraform / Ansible), plus the runtime concern those provisioning-time tools lack:

| Layer | Analogy | Owns |
|---|---|---|
| **Image** | Packer | minimal base images, tools *embedded*; pinned content digests |
| **Provision** | Terraform | the durable substrate (redis trio, network, meili) — **convergence delegated to the executor backend** |
| **Configure** | Ansible | *spawn = bring up a baked image + render declared **Workload** data* (mounts/env/entrypoint), zero spawn-time install |
| **Topology primitive** | — | a **Captain-invoked** park/drain/apply *mechanism* for live topology change (§8) — agentry provides the primitive; the Captain authors and decides the apply |

> **Superseded** (`RFC-declarative-workloads §8`): the Configure layer's
> mounts/env/entrypoint are declared **`Workload` data** (a `ContainerSpec`'s
> fields), not "customize with code" — the executor *renders* them, it does not
> author code per spawn.

---

## 3. Architecture

### 3.1 One context, separation by crates + ports

One bounded context `Provisioning`. The layers are pre-cut as crates with port traits between them — the compiler-enforced crate boundary is what delivers separation of concerns; promoting a layer to its own context later is a manifest edit.

### 3.2 The 4-crate cut and the dependency graph

```
provisioning-model       pure declarative desired-state types. ZERO logic. A pure leaf.
        ▲
        │
orchestrator-types       shared wire types; gains an edge ↓ to provisioning-model (P1)
        ▲
        │
provisioning  (engine)   reconcile phases (Image→Provision→Configure) + ProvisionCheck battery
        ▲   ▲            + observable events. Against ports only. deps: provisioning-model + orchestrator-types.
        │   │
        │   └── provisioning-podman   today's adapter (LocalPodmanExecutor + spawner/* tree). Implements the ports.
        │
orchestrator-runtime (daemon)   CONSUMES provisioning. deps → engine + podman. NEVER the reverse.

future: provisioning-k3s / provisioning-nomad / forge-github  (drop-in adapters, not built now)
```

**HARD CONSTRAINT:** `provisioning*` MUST NOT depend on `orchestrator-runtime`, `orchestrator-observe`, `orchestrator-fsm`, `orchestrator-memory`, or `agentry-role-runtime`. Arrow up only: **daemon → provisioning**. `orchestrator-types` (shared kernel, no logic) is the one legal workspace dependency. Enforced by a cfdb fence (§11).

### 3.3 `provisioning-model` is a separate crate, NOT a second shared kernel

v1 framed `-model` as "a pure type leaf" — language identical to `shared_kernel.md`, which read as a duplicate. The decision-test resolves it: **`shared_kernel.md` is scoped to `Ts` + `VersionedRef` — primitives used across *every* bounded context** (`shared_kernel.md:7-15`). The provisioning desired-state types (`ImageRef`, `RedisInstance`, `NetworkSpec`, `SubstrateSpec`, …) are **not** cross-every-context primitives; they have a narrow consumer set (the provisioning adapter + the spawner). Per `shared_kernel.md:18-21`, *"a new bounded context does not default into the [types] crate — a separate crate is the unmarked case for a context whose types have few consumers."* Folding ten provisioning types into `orchestrator-types` would buy the rebuild fan-out the spec warns against (every workspace dependent recompiles on an `ImageManifest` field churn) for zero shared-primitive benefit. **Verdict: separate `provisioning-model` crate; not a shared-kernel candidate, not a fold into `orchestrator-types`.**

### 3.4 The three planes

| Operation | Cadence | Disruption | Owner |
|---|---|---|---|
| **Plumbing convergence** (redis/net/replicas alive) | continuous | self-healed | **delegated** to the executor backend (podman restart policy → K3s/nomad loop). We do not reimplement K3s. |
| **Topology + scale** (rewire, add/retire role) | frequent | live, graceful, no quiesce | a **Captain-invoked primitive** (§8) — agentry provides park/drain/apply; the Captain drives it |
| **Redeploy** (daemon/runner/image *version* bump) | infrequent | stop-the-world atomic, SHA-fenced | agentry — §6 |

### 3.5 Composition with the ratified crate-topology RFCs (against develop reality)

The adversarial pass found v1 cited crates that **do not exist**. Ground truth on develop (verified):

- **`RFC-engine-isolation`** designed `engine-core ← engine-contracts ← step-impls`, with `Executor` moving to `engine-contracts` and `orchestrator-types` splitting. **Only `orchestrator-fsm` landed** (FSM `handle`/`decide` *behavior* only; `orchestrator-fsm/src/lib.rs:1-37`). `engine-contracts`/`engine-core`/`step-impls` do not exist; `orchestrator-types` did **not** split. **This RFC does not depend on that triad.**
- **`Executor` lives in `orchestrator-runtime/src/executor.rs:21` today**; `LocalPodmanExecutor` (`executor/localpodman.rs:25`) already wraps `PodmanSpawner` as its private impl (`localpodman.rs:42`), wired at `bin/orchestratord.rs:166`.
- **`RFC-runtime-crate-topology` Phase 1 landed** — `orchestrator-observe` + `orchestrator-memory` exist and are orthogonal to this cut; Phases 2–3 (`-materialization`, `-captain`) are Phase-0-gated and orthogonal. `orchestrator-types` stays the *unchanged shared kernel* (`RFC-runtime-crate-topology.md:120`).

**Therefore — the conflict-free arrangement:**
- **P-Executor (precursor):** relocate the `Executor` *trait* → `orchestrator-types` (mirrors P2's `TraceWriter` move). The engine imports `Executor` from `orchestrator-types`, never from `orchestrator-runtime`. This is the move engine-isolation wanted but never executed, retargeted to the crate that actually exists.
- `LocalPodmanExecutor` (impl) + `PodmanSpawner` + the `spawner/*` tree **MOVE → `provisioning-podman`** (the podman adapter). `bin/orchestratord.rs` wires the `-podman` adapter at the root.
- **P1** stays additive and disjoint from engine-isolation's (unlanded) `orchestrator-types` split: it creates `provisioning-model`, relocates only `SubstrateClass`/`Mount`→`MountSpec`/`image`→`ImageRef` (verified `orchestrator-types/src/role.rs:35,153,198`), and adds `orchestrator-types → provisioning-model`.

### 3.6 Distinct-from callouts (the homonym fences)

- **Distinct from the *intelligence substrate*** (`docs/roadmap/intelligence-substrate-design.md`): that is the **Fleet Valuation** plane — turns terminal `BriefOutcome` into ranked priors (~7-day learning constant). Provisioning owns no valuation, no `BriefOutcome`; it assembles + verifies the per-brief execution environment (spawn/redeploy-time). They share only the word.
- **Distinct from the *Reconciler*** (`specs/drafts/reconciler.md`, cluster D of `role-boundary-cut.md`): the Reconciler **continuously repairs running *state*** (detects a missing FSM transition on an in-flight brief, drives it forward; `SubstrateProbe` = a `bool` container-liveness read, `reconciler.md:174`). Provisioning runs at the **other end of the lifecycle** — at bootstrap/redeploy/spawn, *before* work runs, verifying the environment is correctly *assembled*. `ProvisionCheck` is **CREATE (distinct)**, not a REUSE of `SubstrateProbe`: different question (whole-environment vs one container alive), different shape (structured multi-check vs one bool), different owning context, different lifecycle phase. If the Reconciler ever needs to re-verify mid-flight, it **consumes** `ProvisionCheck` as published language.

### 3.7 Ports

- **`Provisioner`** *(new)* — converge the durable substrate toward a declared `SubstrateSpec`. Rich-enum returns, no `bool` outcomes (dialect).
- **`Executor`** *(REUSED — owned by `spawner.md ## Executor`)* — dispatch/await/signal a configured unit. Relocated to `orchestrator-types` per §3.5.
- **`Forge`** *(REUSED)* — PR/merge, forge-agnostic.

---

## 4. The declarative model (`provisioning-model`)

Pure self-contained types. New:

| Type | Carries | Replaces |
|---|---|---|
| `ImageRef { name, digest: Option<Digest> }` | pinned content digest | bare `String` on `AgentRole::image` |
| `ImageManifest { base, package_manager, packages, bootstrap_commands }` | bake-time inputs | the dropped spawn-time `binaries`/`extra_bootstrap`/`package_manager` |
| `RedisInstance { role, name, host_port, container_port, policy{appendonly,maxmemory,maxmemory_policy,requires_auth} }` | the three-instance taxonomy | justfile `*-redis-up` flags + CLAUDE.md prose |
| `NetworkSpec`, `MeiliManifest`, `SidecarSpec{image,mcp_port,mcp_path}`, `SccacheSpec{enabled,key_prefix,redis_instance}` | network/meili/sidecar/sccache desired-state | scattered consts |
| `SubstrateSpec` (aggregate root) | the whole desired substrate | the spread of justfile recipes |
| const bundles `EnvKeys`/`MountPaths`/`ContainerNaming`/`ContainerLabels` | the ~33 literals — **as `pub const`, NOT `pub` types** (so no `##` headings; dialect `:62-66` ignores `const`) | hardcoded strings in `spawner/*` |
| **moved-in** `SubstrateClass`, `Mount`→`MountSpec` | (relocated per P1) | — |

> **Superseded in part** (`RFC-declarative-workloads §8`): `SidecarSpec` in
> `SubstrateSpec` is replaced — the sidecar is a member `ContainerSpec` of a `Batch`
> `Workload` in role/topology data (landed). The ~33 `pub const` literals become
> `ContainerSpec`/`Volume` **fields** + backend-rendered naming. **RETAINED:**
> `ImageRef`/`ImageManifest` and the whole Image layer (§5) are in the §8 FINISH
> ledger — `bootstrap_commands` are *bake-time* image-build steps (how tools are
> baked IN), not the retired spawn-time install.

**Image identity:** `ImageRef.digest` is the pinned content digest. "Rebuild for security patches" is an explicit op that builds, mints a new digest, and **commits it** to the manifest; redeploy reconciles to pinned digests. **R4 constraint (REUSED from `RFC-orchestration-substrate`):** `ImageRef` lives ONLY on the substrate/`AgentRole` side; it **MUST NOT** appear on the domain `RoleSpec` (image-free by construction — the backend resolves the image from `role_kind`). Covered by the `arch-ban-execution-tokens-outside-executor` fence (`spawner.md`).

**Owned-config delegation (not a fork):** `RedisInstance`/`SccacheSpec`/`MeiliManifest` **delegate to** the connection-config owned by `configuration.md ## RedisConfig / ## SccacheConfig / ## MeiliConfig`. `## SccacheConfig` is **stale** — it says "sccache reuses the agentry Redis instance" (empty struct, `config.rs:163`) while the code/justfile run a dedicated `agentry-sccache-redis` (`justfile` `agentry-net-up`; `spawner.md ## RaQuerySidecar:515-521`). Per spec-first two-way, **code is ground truth**: v2's transcript carries a `configuration.md ## SccacheConfig` correction, not a parallel type.

**Auth secret is NOT a manifest field.** `policy.requires_auth` is a **boolean declaration** that the instance needs a password; the password *value* is never a manifest field (a literal credential in a committed manifest is the antithesis of IaC). The value is resolved at **apply time** via the `SecretSource` port (§6.1). This corrects v1's `policy{…password}` row, which lifted the justfile's `--requirepass <value>` flag verbatim — code already took the correct side (`requires_auth: bool` + apply-time injection).

---

## 5. Image layer — full bake, glibc-safe

Spawn-time package installation is eliminated. The Image phase builds a small set of pinned image-classes with tools embedded; a role references an image-class; spawn customizes with code only. Base = **debian-slim now**, hardened later via digest swap.

**Glibc-safe build (REUSED from the `ra-query-binary` doctrine, `justfile:33-71`):** the documented hazard is a host `cargo install` linking host glibc (2.43) that then fails inside an older-glibc container. The invariant Provisioning inherits: **every baked binary is compiled *inside its target image-class*, never on the host** (forward-compatible), with a **post-bake `--version` smoke-fence inside the image** ("a binary that cannot link there is never installed"). That smoke-fence **is** verify-probe **I2** (§9). Bake happens **host-side / in a build-container at redeploy — NEVER in a coder/brief container** (the #1270 no-toolchain rule).

**Binary-cache retirement (sequenced: bakes land FIRST, then retire):** full-bake supersedes the host binary-cache. The retirement set (§11) deletes `just refresh-binary-cache`, the `~/.local/share/agentry/cache/binaries/` tree, the `/host-binary-cache` mount + `install -m 0755` lines in **5 role JSONs** (archaeologist, auditor, coder, coder-doc, reviewer-mechanical), and `captain-doctrine.md ## Binary cache refresh`.

---

## 6. Provision layer — typed Provisioner; redeploy as a verified superset

> **Superseded framing** (`RFC-declarative-workloads §3` / §8): the 10-step
> sequence below is the **podman backend's** hand-rolled rollout — the reconcile
> loop podman lacks — **not a core engine ceremony**. `just dev-down` / `just dev-up`
> are podman-backend recipes; a reconcile-native backend (K3s / Nomad) realizes the
> quiesce → apply → verify *intent* through its own native rolling update and needs
> none of these steps. The engine owns the quiesce/apply/verify intent; the sequence
> is one backend's realization of it.

The justfile is quick-and-dirty; the typed `provisioning` CLI becomes the source of truth, superseded **in phases**. Cleavage line: **`cargo install` stays shell** (bootstrap paradox); everything after becomes typed verbs.

**§6's redeploy sequence MUST be a *superset* of the live recipe** — the adversarial pass found v1 silently dropped five scar-tissue guards. The sequence, with every live guarantee preserved:

```
1.  flock deploy-mutex (+ holder file)                         SHELL  [pre-cleavage]
    └ AGENTRY_DEPLOY_LOCK_HELD=1 re-entry preserved (#1844) into nested dev-down/up
2.  HEAD = git rev-parse; RUSTC_WRAPPER= (sccache bypass preserved)   SHELL
3.  provisioning quiesce --reason PendingRedeploy              DAEMON (reuses inflight scan;
        preserves AGENTRY_REDEPLOY_FORCE override + degraded-skip path)
4.  just dev-down  (200>&- fd-close preserved, #1969)          SHELL
5.  cargo install --bins (runner + coder-precommit)           SHELL   ← CLEAVAGE LINE
        preserves the per-binary presence loop (#2037) — folded into I2/U1
6.  provisioning up --basis $HEAD                              ENGINE→Provisioner (selected from substrate_class; podman today — reconcile net/redis-trio/meili/digests)
7.  provisioning verify --basis $HEAD  ── HARD GATE ──         ENGINE (§9 battery; incl. zero-runner-glob abort)
                                          Fail ⇒ ABORT, daemon NOT started
8.  just dev-up (build + launch + seed; log-rotate; token guards)   SHELL (200>&- preserved)
9.  provisioning verify --post-boot                           ENGINE (daemon marker .sha == $HEAD)
10. provisioning quiesce --release                            DAEMON (release hold; idempotent; missing-pass_file degraded path preserved)
```

The five v1-dropped guards now explicit (steps 1, 2, 4, 5, 10): lock-re-entry env, `RUSTC_WRAPPER=` bypass, `200>&-` fd-hygiene, coder-precommit presence assertion, missing-pass_file degraded path. `ProvisionVerdict` carries a `Degraded` outcome to express the graceful-degrade cases as typed states.

### 6.1 Apply-time secret resolution — the `SecretSource` port + the caller map

**The IaC secret rule.** The committed `SubstrateSpec` declares *structure* and, where a secret is needed, a *flag or reference* — **never a value**. A literal password in a manifest is a credential in git. The auth secret is resolved at **apply time** (inside `provisioning up`) from a backend on the **deployed host** — never from the manifest, never from the daemon's `Config` (provisioning MUST NOT depend on `orchestrator-infra`; §11).

> **Council-hardened (2026-06-17):** clean-arch / ddd / rust-systems = approve-with-changes; security = **contest** on the argv invariant — resolved by the mounted-`redis.conf` create mechanism below. All findings integrated.

**The port (provisioning-owned).** `provisioning` (engine) owns a `SecretSource` port — in a `provisioning::secrets` sub-module (the engine `lib.rs` is at its pub-item ceiling). The engine calls `SecretSource::resolve(reference)` and receives a `RedactedPassword`: a `zeroize`-on-drop newtype with a **hand-written redacting `Debug`** (not a derive, not a convention). `zeroize` alone is the dependency — `secrecy`/`hkdf`/`sha2` were the deferred multi-tenant draft's surface and are premature for one password. The adapters live in a **dedicated `provisioning-secrets` crate** — a micro-crate justified not by size but by **fence isolation**: the `keepassxc-cli` literal earns its own single exemption file rather than bolting onto `provisioning-podman`. Adapters, picked by the composition root per deployment:
- `FileSource` — reads a caller-supplied file path. This **is** today's `--redis-password-file`.
- `KeepassxcSecretSource` — shells `keepassxc-cli show --no-password --key-file <key> <db> <entry>` (paths + entry name on argv = non-secret; the value returns on **stdout**, into a buffer the adapter zeroizes after extraction). The **single fenced `keepassxc-cli` call site** (one cfdb rule, **zero existing violations confirmed**, mirroring the podman-literal fence). The `keepass` Rust crate is rejected (no stable 1.x; crypto-dep churn).

**The current `Option<&str>` threading is the `FileSource` degenerate case, not the port.** Today `provisioning-cli/src/main.rs` reads the file inline and threads the raw `password: Option<&str>` **value** through `converge_substrate → Provisioner::ensure_redis` — a secret value (not a reference) crossing the engine boundary as a bare primitive, so no adapter can be substituted without editing the composition root. The realizing slice **replaces** that threading with the port: the engine receives `&dyn SecretSource` (or a resolved `RedactedPassword` token), never a bare value. The RFC designs the port; the code catches up at the slice.

**Distinct from `SecretResolver`** (`specs/drafts/secret_resolver.md`, orphaned). Both shell `keepassxc-cli`, so the homonym must be named explicitly or it will be filed as a split-brain: `SecretResolver` is *per-brief dispatch-time* credential injection for runner containers — its `ResolveCtx` carries `target_repo` + `workspace_root` + the role's `passthru_env`; owned by **Configuration / orchestrator-infra**. `SecretSource` is *apply-time substrate creation* — a bare secret reference in, a `RedactedPassword` out; no `target_repo`, no workspace, no brief; owned by **Provisioning**. Different caller, input, lifecycle, and owning context — REUSE/EXTEND is wrong; this is a genuine CREATE in a distinct bounded context.

**Create-side mechanism — off-argv via a mounted 0600 `redis.conf`.** redis has no `--requirepass-file`, and `--requirepass <value>` puts the plaintext on the container argv — visible in `/proc/<pid>/cmdline` and **persistently** in `podman inspect .Config.Cmd`. So the create-side does **not** pass `--requirepass` on argv. `ensure_redis` writes the resolved secret into a host `redis.conf` at mode **0600** and mounts it read-only (`-v <conf>:/etc/redis/redis.conf:ro`), running `redis-server /etc/redis/redis.conf`. The password then lives only in a 0600 file (same trust class as `~/.config/agentry/redis.password`), never on any argv. This requires a mount parameter on the container-run helper (`run_detached` has none today) — a real, small code change the slice carries. With it, the "never on argv" invariant below is literally true (it was structurally false against the `--requirepass` path — the security CONTEST).

Brand-agnostic: keepassxc is **one** adapter; the port admits sops / vault / TPM-wrapped backends without engine change (mirrors §12's "adapters leave room without engine change").

**The caller map — who creates the auth'd redis vs who connects, and how each sources the password.** The auth'd instance is the **state** redis (`agentry-dev-redis`, 6380, `requires_auth`); sccache (6382) and test (6381) are no-auth — a one-secret problem.

| Side | Caller | How it sources the password |
|---|---|---|
| **create** | `provisioning up → ensure_redis →` mounted **0600 `redis.conf`** (never `--requirepass` on argv) | apply-time `SecretSource` (today `FileSource` / `--redis-password-file`) |
| **connect** | `orchestratord` (daemon: dispatcher/executor/reaper/listener/scheduler/tracker/projector) | `Config::load → cfg.redis.url` (`orchestrator-infra/src/config.rs`) |
| **connect** | `orchestrator` CLI (`submit`, …), `captain` CLI | `Config::load` (inherits `AGENTRY_REDIS__URL` from parent env, or re-loads) |
| **connect** | runner containers, roles **without** a `container_redis_url` override | daemon-injected `AGENTRY_REDIS__URL` (password embedded) via `spawner` passthru_env (Layer 4) |
| **connect** | verifier runners **with** `container_redis_url` (e.g. reviewer-mechanical → test-redis) | the override URL — **no auth**; the collision guard skips the state passthru; the password is never used |

Connect-side root resolution (`Config::load`): `AGENTRY_REDIS__URL` env → TOML `~/.config/agentry/agentry.toml` → disk fallback `~/.config/agentry/redis.password` (percent-encoded into the URL) → password-less default. `Config::load` then re-exports `AGENTRY_REDIS__URL` so subprocesses + runner passthru inherit it.

**The crux — one secret, two independent sources, one byte-identical contract.** create-side and connect-side resolve the **same** password through **different code in different bounded contexts**; they MUST agree or the daemon cannot connect to what `up` created. This is enforced, not left to convention:
- **A byte-identical resolution contract.** The canonical secret is the raw token after a single defined trim rule. Create-side writes that exact token into `redis.conf`; connect-side percent-encodes that **same** token into the URL (`url::Url::set_password`). The contract pins the token and which form each side derives — so a character redis treats literally cannot diverge from the URL round-trip.
- **An executable check.** §9's **R1 becomes auth-aware**: for `requires_auth` instances it performs an **authenticated** round-trip with the resolved secret, so create/connect divergence is a verify-time `Fail` (whose message names "create/connect password divergence" as a candidate cause), not a silent connect failure at daemon boot.

keepassxc unifies the **source** (both sides resolve the same `common.kdbx` entry) — but the bounded-context cut forbids shared *code* (provisioning ↛ `orchestrator-infra`; daemon ↛ provisioning). In context-mapping terms this is **Separate Ways with a conformist data convention** (kdbx path + key-file path + entry name), **not a Shared Kernel**: neither side owns the other's adapter; the daemon's keepassxc-backed `Config` provider is its own (the figment provider `configuration.md` foreshadows replacing the disk-probe bridge).

**Scope — the boundary is consumption-site, not today's count.** Provisioning resolves secrets **consumed inside the substrate-creation call itself** (the auth'd redis must come into existence). Secrets consumed by processes that **connect to** the substrate — `GITEA_TOKEN`, per-tier LLM keys, `signing.key`, the webhook secret — are **Configuration's** domain (the daemon `Config` + the spawner's per-brief injection). That invariant — not the fact that there is one secret today — is the boundary, and it survives the count growing. So Q5 resolves on principle: `requires_auth: bool` is correct now; a typed `SecretRef` is warranted only if a second *creation-site* secret appears. (The per-brief multi-tenant resolver — the orphaned `secret_resolver` draft — is a separate, post-current-roadmap Configuration concern; it does not live here.)

**Security invariants (binding on the port + adapters):**
- **Manifest** — the value never enters the committed `SubstrateSpec`.
- **argv** — the value never appears on any argv; guaranteed by the mounted-`redis.conf` create mechanism (NOT by `--requirepass`). keepassxc-cli carries only paths + entry name on argv.
- **At-rest (0600, enforced not assumed)** — `FileSource` stats the password file and `KeepassxcSecretSource` stats the key-file + kdbx, **refusing on any mode looser than 0600** — mirroring `orchestrator-infra::load_signing_key`'s refusal (provisioning re-implements the pattern; it cannot depend on that crate). Because `--no-password --key-file` unlocks the kdbx by **key-file alone**, the key-file is a bare bearer credential — its 0600 + not-in-git status is the entire lock. The kdbx, key-file, and `redis.password` are added to not-in-git enforcement.
- **In-memory** — the resolved secret lives only in the `RedactedPassword` newtype (hand-written redacting `Debug`, zeroize-on-drop); the keepassxc-cli stdout buffer is zeroized after extraction. No struct that holds the resolved value may derive `Debug`.
- **Logs / trace** — the render path (`provisioning-cli/src/up.rs`) carries only labels + `ConvergeOutcome` variants; `Failed{detail}` carries podman **stderr** + a `"podman run {name}"` context string, never the argv (confirmed clean).
- **The one runtime plaintext residual is connect-side**, named here so the invariant is not read as broader than it is: `Config::load` re-exports the password-embedded `AGENTRY_REDIS__URL` to `/proc/<pid>/environ` (inherited by subprocesses + runners) — the accepted single-user-host residual already documented in `secrets.md`. Provisioning's create-side adds nothing to it.
- **Rotation** of the kdbx / key-file is **deferred with a tracking ticket**, not silent.

**Connect-side companion + transcript order.** The daemon's keepassxc-backed `Config` provider is a separate `configuration.md` amendment (bounded context); named here only for the shared-backend contract. This RFC ratifies the **create-side** `SecretSource`, the caller map, the byte-identical contract, and the security invariants. Before the implementing slice, the `## SecretSource` / `## FileSource` / `## KeepassxcSecretSource` prose lands in `specs/drafts/` and promotes into `specs/concepts/provisioning.md` with the slice (graph-specs concept-equivalence — the headings do not exist yet).

---

## 7. Configure layer — the spawner fold

> **Superseded** (`RFC-declarative-workloads §8`): the spawner fold becomes *render
> `RoleSpec→Workload` (engine, pure) + reconcile (adapter)*. `build_run_command` /
> `maybe_spawn_sidecar` / `materialize_mcp_config` become the **podman backend's
> realization** of a declared `Workload`, not the migration target themselves. The
> MOVE/DROP/REWRITE breakdown below remains a useful inventory of the podman surface,
> read through that render+reconcile lens.

Spawn = baked image + code. The spawner decomposes:
- **MOVE → `provisioning-podman`:** podman-literal code — `build_run_command`, `container_name`, mounts, `teardown_container`, loopback rewrites, the ra-query sidecar *spawn*/`podman port`/`podman rm -f`, `spawn_and_feed`, `LocalPodmanExecutor`.
- **MOVE → engine:** substrate-neutral bits — the `Provisioner` port, `materialize_mcp_config`, sidecar retry/readiness policy, `prepare_startup_json`, `augment_role_with_profile`, `resolve_role_with_packs`.
- **DROP:** `effective_binaries`, `bootstrap_command`'s `apk/apt` block + `extra_bootstrap` loop (the `/host-binary-cache` `install` lines).
- **REWRITE → read `provisioning-model`:** every hardcoded literal.
- **REUSE (cite, do not re-home):** `Executor`/`LocalPodmanExecutor`/`RaQuerySidecarGuard` (owned by `spawner.md`). The sidecar's **RAII Drop-kill contract** (`spawner.md ## RaQuerySidecarGuard:777-787`) is preserved — splitting spawn (adapter) from the guard's Drop must keep the Drop-kill + the reaper label-sweep backstop; `INV-spawner-sidecar-unavailable` (loud `InfraBlocker`) intact.

**§7 podman-move scope decision (the fence-derivation blocker):** **option B (partial).** Only the **`spawner/*` configure tree** moves to `provisioning-podman` now. The daemon's *own* operational podman calls (`reaper_redis.rs`, `daemon_resume.rs`, `watchdog.rs`, `runtime_registry.rs`, `bin/orchestrator.rs` — kill/ps/liveness probes) **stay in the daemon** (they are not the configure layer). A later phase may absorb them behind the Executor port (option A). This makes the §11 fence edit derivable: collapse the four `spawner*` regexes into one `provisioning-podman/src/` regex; keep the daemon-op regexes + the `views.rs` UX-label exemption.

---

## 8. Topology change — a Captain-invoked primitive, not a control plane

**Reframed per the runner-not-composer doctrine** (the binding self-conception: *agentry is a runner, not a composer; topologies are data the Captain authors; agentry holds primitives only*). v1's "agentry-owned live topology control plane" overstated agentry's autonomy. The mechanism agentry provides is a **primitive the Captain invokes**; the Captain authors the topology and *decides* the apply (matching the grilling decision: "the operator will be determined to apply it after in-flight drained").

**The primitive = per-project quiescence**, built by **EXTENDING owned concepts, not forking a new `AdmissionHold`:**
- The redeploy hold marker is owned by `briefing.md ## PendingRedeploy`; the hold *behavior* by `orchestration.md ## BriefSequencer` (the "pending-redeploy admission hold", per-project semaphore). v2 **REUSES** both.
- `PendingTopologyApply` is a **sibling marker** consumed by the *same* `BriefSequencer` hold loop — a new top-level `pub` type whose `## PendingTopologyApply` heading lands under `orchestration.md` (beside the hold), not a generalized type that re-homes `PendingRedeploy`.
- The per-project grain **REUSES** the existing `BriefSequencer` per-project semaphore.

Flow (Captain-driven): Captain authors the new topology + invokes `provisioning quiesce --reason PendingTopologyApply --project P` → BriefSequencer parks P's intake, drains P's in-flight (others keep flowing) → Captain applies the topology data → `quiesce --release`. The daemon stays up; no concurrent topologies. **Namespace = logical** (shared substrate keyed by project; the dead `Project.default_topology` is WIRED — a `registry.md`/`briefing.md` donation, not a substrate concern).

---

## 9. Verify — the deep behavioral battery (`ProvisionCheck`)

`provisioning verify` is the **hard gate** (blocks daemon launch §6 step 7, and intake un-park §8). Behavioral, not existence-based. Common event `ProvisionCheckEvent`; `ProvisionVerdict { checks: Vec<ProvisionCheck>, verdict }`; outcome enum **`CheckOutcome = Pass | Fail{expected,actual} | Degraded{reason}`** (avoids the taken `ProbeOutcome`). Event-driven, endpoints model-injected (never hardcoded-localhost).

| ID | Check | Catches |
|---|---|---|
| R1 | redis round-trip SET/GET/DEL per instance; for `requires_auth` instances **AUTH with the resolved secret** (proves create/connect agreement — §6.1); auth-fail→Fail, `NOAUTH`→Degraded | dead/misconfigured instance; **create/connect password divergence** |
| R2 | `CONFIG GET` policy vs model | **#1268/#1270 ENOSPC** |
| R3 | trio pairwise-distinct + cross-write isolation | the CLAUDE.md "three SEPARATE instances" paragraph, executable |
| N1 | inter-container DNS on the network | aardvark-dns down / network missing |
| M1 | meili `/health` round-trip | search substrate down |
| I1 | image digest == pinned | rebuilt-not-committed image |
| I2 | EXEC tool `--version` in the baked image (**= the glibc smoke-fence, §5**) | broken/glibc-skewed image build |
| U1 | every `*-runner --version .sha == $HEAD`; **zero-runner-glob = Fail** (#713 guard) | `ContainerSHAStaleness` at provision, not spawn |
| D1 | instance-lock acquirable (pre-launch) / marker `.sha == basis` (post-boot) | **#1866** double-daemon |

The battery **consumes** the owned predicates where they exist (`check_container_sha_freshness`, `InstanceLock`) rather than re-deriving them.

---

## 10. Keep / drop / rewrite arbitrage (synthesis)

Decisive rows (full per-symbol tables in the council appendix):
- **KEEP in registry:** role-logic fields (name/model/system_prompt/entrypoint/mcp_servers/permits/tool_packs/recon_phase/precondition/verified_anchor_kinds/workspace_mount); all `Project`/`StandingOrders`/`TeamTopology` fields. `container_redis_url` **field stays** in `orchestrator-types` (role declaration); its **injection logic** → `provisioning-podman`.
- **MOVE → `provisioning-model` (types, P1):** `SubstrateClass`, `Mount`→`MountSpec`, `image`→`ImageRef`.
- **WIRE:** `Project.default_topology` (dead today) — a registry/briefing donation.
- **DROP-after-bake:** `package_manager`/`binaries`/`extra_bootstrap` (not dead until the install-path drop lands).
- **REUSE/cite (no re-home):** `Executor`, `LocalPodmanExecutor`, `RaQuerySidecarGuard` (spawner.md); `PendingRedeploy` + the admission hold (briefing.md / orchestration.md); `TraceWriter` + its fused compound-write + no-`Arc<Mutex>` shape (brief_state_stream.md); `RedisConfig`/`SccacheConfig`/`MeiliConfig` (configuration.md, with the SccacheConfig correction).

---

## 11. Dependency direction, blockers & companion edits

**Blockers (Phase-0 precursors, behavior-neutral, each a green-fleet PR):**

| # | Blocker | Resolution |
|---|---|---|
| P1 | `orchestrator-types` ↔ `-model` cycle | `provisioning-model` = pure leaf; relocate the 3 types in; `orchestrator-types → provisioning-model`. First. |
| P2 | `event_loop.rs` binds `lifecycle_ports::TraceWriter` | relocate the `TraceWriter` *port* → `orchestrator-types`; engine holds `Box<dyn TraceWriter>`; the fused-write contract stays owned by `brief_state_stream.md` |
| P-Executor | `Executor` port in `orchestrator-runtime` | relocate the trait → `orchestrator-types` (§3.5) |
| P3 | `RunAgentCtx.workspace: &BriefWorkspace` (daemon-internal) | express `BriefWorkspace` in `orchestrator-types` or thread resolved `PathBuf`s |

**Back-dep inversions:** `preflight`→`write_team_terminal_state` ⇒ substrate returns `Err(SpawnRefused::ShaStale)`, daemon writes FSM state; drop `RunAgentCtx.projector`; `announce_spawn`'s `orchestrator_observe` sadds ⇒ substrate emits a `Spawned` event, daemon observes; rename `suppress_fsm_events`→`recon_pass`; `mounts.rs:163 BriefWorkspace::root()` + `localpodman.rs:573 workspace::for_brief()` ⇒ thread values from the daemon composition root.

**Companion edits the mechanics force (each lands with its slice; none is a baseline/ratchet):**
1. **Fence edit** — `arch-ban-podman-outside-spawner.cypher`: collapse the four `spawner*` regexes into one `provisioning-podman/src/` regex; keep daemon-op + `views.rs` regexes (option B, §7); re-verify **zero** violations in the move PR; correct the stale "seven files" comment. *(Structural exemption rewrite, not an allowlist — confirmed by the rule's own doctrine.)*
2. **Doctrine** — rewrite `captain-doctrine.md ## Redeploy protocol` to the §6 sequence; **delete** `## Binary cache refresh`; update the `RedeployTarget` table for image-version bumps. Rewrite both `CLAUDE.md` redeploy blocks + cross-reference the verify battery from the three-redis Terminal rule. *(global `~/.claude/CLAUDE.md` is the operator's private file — flagged, not edited.)*
3. **Spec corrections** — `configuration.md ## SccacheConfig` (the three-instance reality); donation edits moving the `## SubstrateClass`/`## MountSpec`/`## ImageRef` headings to `provisioning.md` (co-landing with the type relocation, per dialect).
4. **cfdb dependency-direction fence** — `provisioning* ↛ orchestrator-runtime/-observe/-fsm/-memory/-role-runtime`; one rule, zero existing violations, lands in Phase 1.
5. **`keepassxc-cli` literal fence** (§6.1) — `.cfdb/queries/arch-ban-keepassxc-cli-outside-secrets.cypher`: ban the `keepassxc-cli` literal outside the single `provisioning-secrets` adapter file; one rule, **zero existing violations confirmed**, lands with the `KeepassxcSecretSource` slice. Mirrors the podman-literal fence — this is why the adapters earn a dedicated crate (fence isolation).

**Residual dead code to delete:** `spawner/{provisioning,command,env,mounts,sidecar,event_loop}` module decls post-move; the binary-cache retirement set (§5); the install-path fns on the D10 drop.

---

## 12. Execution plan

Built by **TeamCreate/TeamEdit** (not the fleet — rebuilding the substrate the fleet runs on is circular; consistent with Captain-mode's "agentry itself" path). Pipeline: **RFC → spec transcript → code**, specs pre-exist slices. Once the spine is green, non-circular Phase 2/3 folds may re-enter the normal brief path.

- **Phase 0 — precursors** (in `orchestrator-runtime`/`-types`, behavior-neutral): P1, P2, P-Executor, P3, the back-dep inversions. Each a standalone green-fleet PR.
- **Phase 1 — the spine (deliverable #2):** cut `provisioning-model` + `provisioning` (engine) + `provisioning-podman`; `provisioning up` + `verify` + the battery; prove it bootstraps + self-verifies green **standalone — no daemon, no briefs**. Land the cfdb fence.
- **Phase 2 — fold (gated by the green spine):** migrate the spawner tree; delete dead stubs; the D10 install-path drop; the image pipeline (bakes land before the binary-cache retirement); rewrite redeploy (§6) with the companion doctrine + fence edits.
- **Phase 3 — topology primitive:** `PendingTopologyApply` sibling marker, per-project quiesce, WIRE `default_topology`.

**Deferred:** scaling, physical per-project isolation, `-k3s`/`-nomad`/`forge-github` adapters. The ports leave room without engine change.

---

## 13. Roadmap home

Per the operator decision, Provisioning is added to the roadmap as **cluster G in `docs/roadmap/role-boundary-cut.md ## §3`** (the live daemon-infra direction doc; cluster G depends on C and is the conformist neighbour of D), with a pointer from the active `current-the-agentry-way.md`. Authored as a companion to this RFC.

---

## 14. Decision log

D1 boundary; D2 one context, crates+ports; D3 4-crate cut; D4 pinned-digest images; D5 three planes (plumbing delegated; topology = Captain-invoked primitive; redeploy atomic); D6 per-project quiescence (EXTEND PendingRedeploy); D7 logical namespace, WIRE default_topology; D8 logical tenancy; D9 typed CLI source-of-truth, build-stays-shell; D10 full bake (glibc-safe), debian-slim now; D11 deep behavioral fail-loud verify, hard gate; D12 TeamCreate build, RFC→spec→code, spine-first; D13 apply-time secret resolution via a provisioning-owned `SecretSource` port (§6.1) — manifest carries `requires_auth`/references never values; keepassxc is one adapter (CLI binding, `keepass` crate rejected); create-side (provisioning) ⟂ connect-side (daemon `Config`) share the backend, not code; scope = secrets consumed inside the creation call (one today: the state-redis password). **Council-hardened (2026-06-17, security CONTEST resolved):** create-side is off-argv via a mounted **0600 `redis.conf`** (NOT `--requirepass`, which leaks to `/proc/cmdline` + `podman inspect`); resolved value held in a `RedactedPassword` zeroize newtype (`zeroize` dep, not `secrecy`); byte-identical create/connect token contract + **auth-aware R1** (§9); **0600 stat-enforcement** on password/kdbx/key-file (the `--key-file`-only kdbx makes the key-file a bare bearer credential); adapters in a fence-isolated `provisioning-secrets` crate; `SecretSource` is distinct from the orphaned `SecretResolver` (apply-time substrate creation vs per-brief dispatch injection).

D14 (2026-06-18, captain-direct): superseded in part by `RFC-declarative-workloads §8` — see the supersession banner above §0. Foundation RETAINED (§3.2/§3.3, §5, §6.1, §9, §11); model/decomposition SUPERSEDED (§2 Configure-as-code, §3.4 three planes, §3.7 Provisioner/Executor split, §4 SidecarSpec + consts, §6 redeploy-as-core-ceremony, §7 spawner fold). The executor is selected from declared `substrate_class` (no hardcoded podman default); podman is one `Executor` adapter (substrate convergence rides the sibling `Provisioner`, also selected from `substrate_class`), K3s/Nomad future ones.

## 15. Open questions for ratification

1. **`provisioning-model` vs `orchestrator-types`** — v2 chooses a separate leaf crate (§3.3 decision-test). Confirm.
2. **`SubstrateSpec` storage** — committed `provisioning/` manifest files (matching `seed/*.json`). Assumed yes.
3. **Image-class taxonomy** — exact per-class bake manifest (deferred to spec time).
4. **§7 podman-move scope** — v2 chooses option B (partial; daemon ops stay). Confirm before the fence edit.
5. **`requires_auth: bool` vs `secret_ref` on `RedisPolicy`** (§6.1) — **RESOLVED (council 2026-06-17):** the boundary is consumption-site, not count, so `requires_auth: bool` stands; a typed `SecretRef` is warranted only if a second *creation-site* secret appears.
6. **Home of `KeepassxcSecretSource`** — **RESOLVED (council 2026-06-17):** a dedicated `provisioning-secrets` crate, justified on **fence-isolation** grounds (the `keepassxc-cli` exemption file) despite the micro-crate size — not on compile topology. The `SecretSource` port + `RedactedPassword` live in the `provisioning` engine; the adapters in the new crate.
7. **Connect-side scope** — is the daemon's keepassxc-backed `Config` provider part of THIS RFC or a separate `configuration.md` amendment? Recommend separate (bounded context); this RFC ratifies create-side + the shared-contract principle only.
8. **`FileSource` off-disk** — path (current `--redis-password-file`) vs an fd/stdin variant that keeps the value off the filesystem entirely. Security hardening; bool-scope, decide at spec time.
