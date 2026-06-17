---
status: draft
rfc: docs/rfc/RFC-provisioning-bounded-context.md
code_landing_pr: null
---

> **Transcript of the ratified `RFC-provisioning-bounded-context` (v2), pre-existing its
> slices.** This is the spec form of the RFC's decisions, gate-ignored because it lives in
> `specs/drafts/` (`specs/dialect.md ## Drafts`). Each Phase-1/2/3 slice promotes its own
> `##` concept heading **plus the landing `pub` type** into `specs/concepts/provisioning.md`
> in the SAME PR (`git mv` the section, flip `status:`, set `code_landing_pr`) — implementing
> a heading while it still lives here produces a code→spec orphan the gate rejects. Derivation,
> not invention: every concept below traces to an RFC section cited inline; anything the RFC
> deferred (the per-class bake taxonomy, §15.3) is marked **deferred**, not guessed.

# Provisioning

The bounded context that owns *the operational lifecycle envelope, `redeploy → merged`, that
must be provably **whole** — a deep behavioural verify battery plus observable events over a
durable execution environment — expressed infra-agnostic (podman today; K3s / nomad tomorrow)
and forge-agnostic, as declarative data reconciled against declared state* (RFC §2). It
**assembles and verifies** the per-brief execution environment at bootstrap / redeploy / spawn,
*before* work runs. It owns no valuation and no running-state repair (see *Distinct from*).

Provisioning REUSES the existing assembly surfaces (`seed/roles/*.json`, `seed/packs/*.json`,
`.agentry/profile.toml`, and the justfile's redis-trio / network / redeploy recipes) as
desired-state inputs and **adds the two genuine gaps** they leave (RFC §1): a typed declaration of
the operator / host surface (`~/.local/bin`, `~/.config/agentry`) — centralised nowhere today —
and a *whole-environment verification member* (`ProvisionCheck`) — nothing today checks the
assembled result is whole before work runs. (`docs/substrate-isolation-and-profile.md` is the
assembly doc Provisioning **EXTENDS**, not itself an input surface.)

**The four layers** (Packer / Terraform / Ansible + the runtime concern provisioning-time tools
lack — RFC §2):

| Layer | Analogy | Owns |
|---|---|---|
| Image | Packer | minimal base images, tools *embedded*, pinned content digests |
| Provision | Terraform | the durable substrate (redis trio, network, meili) — **convergence delegated to the executor backend** |
| Configure | Ansible | spawn = bring up a baked image + customise with **code** (mounts / env / entrypoint); zero spawn-time install |
| Topology primitive | — | a **Captain-invoked** park / drain / apply *mechanism* (§ Topology, RFC §8) — agentry provides the primitive; the Captain authors and decides the apply |

**The three planes** (RFC §3.4) — what self-heals vs what agentry drives:

| Operation | Cadence | Disruption | Owner |
|---|---|---|---|
| Plumbing convergence (redis / net / replicas alive) | continuous | self-healed | **delegated** to the executor backend (podman restart policy → K3s / nomad loop); we do not reimplement K3s |
| Topology + scale (rewire, add / retire role) | frequent | live, graceful, no quiesce | a **Captain-invoked primitive** (§ Topology) — agentry provides park / drain / apply; the Captain drives it |
| Redeploy (daemon / runner / image *version* bump) | infrequent | stop-the-world atomic, SHA-fenced | agentry (§ Provision, the redeploy superset) |

**Separation by crates + ports, one context** (RFC §3.1–§3.2). The layers are pre-cut as crates
with port traits between them; the compiler-enforced crate boundary delivers separation of
concerns, and promoting a layer to its own context later is a manifest edit, not surgery:

```
provisioning-model      pure declarative desired-state types. ZERO logic. A pure leaf.
        ▲
orchestrator-types      shared kernel; gains one edge ↓ to provisioning-model (P1)
        ▲
provisioning (engine)   reconcile phases (Image→Provision→Configure) + ProvisionCheck battery
        ▲   ▲           + observable events. Against ports only. deps: provisioning-model + orchestrator-types.
        │   └── provisioning-podman   today's adapter (LocalPodmanExecutor + spawner/* tree). Implements the ports.
        │
orchestrator-runtime    CONSUMES provisioning. deps → engine + podman. NEVER the reverse.

future: provisioning-k3s / provisioning-nomad / forge-github   (drop-in adapters, not built now)
```

**HARD CONSTRAINT (RFC §3.2; enforced — LANDED — by the dependency-direction fence in `scripts/arch-check.sh`, a Cargo-level grep, since cfdb models code symbols, not crate-dependency edges; RFC §11.4):**
`provisioning*` MUST NOT depend on `orchestrator-runtime`, `orchestrator-observe`,
`orchestrator-fsm`, `orchestrator-memory`, or `agentry-role-runtime`. Arrow up only:
**daemon → provisioning**. `orchestrator-types` (shared kernel, no logic) is the one legal
workspace dependency. `provisioning-model` is a **separate leaf crate, NOT a second shared
kernel** — `shared_kernel.md` is scoped to `Ts` + `VersionedRef` (cross-*every*-context
primitives); the provisioning desired-state types have a narrow consumer set (the adapter + the
spawner), so per `shared_kernel.md:18-21` a new bounded context's types default to a separate
crate, not a fold into `orchestrator-types` (RFC §3.3, §15.1 — ratified).

**Distinct from** (the homonym fences — RFC §0 / §3.6; the word "substrate" collides with **three
already-owned meanings** — the intelligence / valuation plane, the container-isolation plane, and
`SubstrateClass` — plus the taken symbols `ProbeOutcome` / `ProbeError` / `SubstrateProbe` and the
`agentry:substrate:` keyspace, which is why the context is named *Provisioning*, the verify types
`ProvisionCheck` / `ProvisionVerdict` / `CheckOutcome`, and the keyspace `agentry:provision:*`):

- **Distinct from the *intelligence substrate*** (`docs/roadmap/intelligence-substrate-design.md`)
  — that is the **Fleet Valuation** plane: it turns terminal `BriefOutcome` into ranked priors
  (~7-day learning constant). Provisioning owns no valuation and no `BriefOutcome`; it assembles
  and verifies the execution environment. They share only the word.
- **Distinct from the *container-isolation substrate*** (`docs/substrate-isolation-and-profile.md`)
  — the per-role isolation + profile-assembly surface Provisioning **EXTENDS** (one of its assembly
  inputs, RFC §1), not a separate context: Provisioning adds the whole-environment verify member
  that surface lacks, without re-homing it.
- **Distinct from the *Reconciler*** (`specs/drafts/reconciler.md`; `SubstrateProbe` =
  `async fn container_alive(..) -> Result<bool, _>`, a single container-liveness read). The
  Reconciler continuously repairs *running state* of an in-flight brief; Provisioning runs at the
  **other end of the lifecycle** — at bootstrap / redeploy / spawn, before work runs, verifying
  the environment is correctly *assembled*. `ProvisionCheck` is **CREATE (distinct)**, not a
  REUSE of `SubstrateProbe`: different question (whole-environment vs one container alive),
  different shape (structured multi-check vs one bool), different owning context, different
  lifecycle phase. If the Reconciler ever re-verifies mid-flight it **consumes** `ProvisionCheck`
  as published language.
- **Distinct from `SubstrateClass`** (today `registry.md ## SubstrateClass`, relocated here in
  P1) — that enum is the *backend selector* (podman / docker / lxc / ssh / vm). It is a member of
  the provisioning model, not the context's name.
- **Distinct from the intake-validation auth probe** (`intake_validation.md ## ProbeOutcome` /
  `## ProbeError`, keyspace `agentry:substrate:auth_probe_*`) — that probes claude-auth liveness
  at intake. `CheckOutcome` is named to avoid the taken `ProbeOutcome` (RFC §9); the
  `agentry:provision:*` keyspace is disjoint from `agentry:substrate:*`.

#### Promotion map — which slice lands which heading

This table is the index the slices follow. "Existing owner" rows are **donation edits**: the
heading moves to `provisioning.md` *and is deleted from its current doc* in the same relocation
PR, so no type ever carries two headings (RFC §11.3).

| Concept (`##` heading) | Crate | Phase / blocker | Promotion note |
|---|---|---|---|
| `SubstrateClass` | provisioning-model | P1 | **donate** from `registry.md ## SubstrateClass` (delete there) |
| `MountSpec` | provisioning-model | P1 | **donate** from `registry.md ## Mount`, renamed `Mount`→`MountSpec` (delete there) |
| `ImageRef` | provisioning-model | P1 | additive (today `AgentRole.image` is a bare `String`) |
| `ImageManifest` | provisioning-model | Phase 2 (image) | additive; composes `ImageRef` (base) + the donated `PackageManager`; gains a **produced-identity** `ImageRef` field and the 2-class taxonomy is derived (§ Image phase, below — supersedes the §15.3 "deferred to spec time") |
| `PackageManager` | provisioning-model | Phase 2 (image) | **donate** from `registry.md ## PackageManager` (delete there); reframe spawn-time → bake-time (RFC §4/§5) |
| `RedisRole` | provisioning-model | Phase 1 | additive; rich enum `State \| Sccache \| Test` (the three-instance taxonomy, dialect: enum over `String`) |
| `RedisPolicy` | provisioning-model | Phase 1 | additive; the per-instance durability / eviction / auth posture (the unit R2 verifies behind #1268/#1270) |
| `RedisInstance` | provisioning-model | Phase 1 | additive; composes `RedisRole` + `RedisPolicy`; delegates the connection (and the auth secret) to `configuration.md ## RedisConfig` |
| `NetworkSpec`, `MeiliManifest`, `SidecarSpec`, `SccacheSpec` | provisioning-model | Phase 1 | additive; `*Spec` delegate to the owned `configuration.md` configs |
| `SubstrateSpec` | provisioning-model | Phase 1 | aggregate root |
| `Provisioner` | provisioning (engine) | Phase 1 | new port; prose-only (no trait fence) — see § Provisioner |
| `ConvergeOutcome` | provisioning (engine) | Phase 1 | what one reconcile produced — `Created \| AlreadyConverged \| Failed { detail }` (never `bool`); the mutating mirror of `CheckOutcome` |
| `PodmanProvisioner` | provisioning-podman | Phase 1 | adapter `Provisioner` impl; composes the `network_probe.rs` podman-network helpers (`ensure_network`: `podman network exists` / `create`) |
| `ProvisionCheck`, `ProvisionVerdict`, `CheckOutcome`, `ProvisionCheckEvent` | provisioning (engine) | Phase 1 | the verify battery |
| `RedisProbeResult` | provisioning (engine) | Phase 1 | what R1's redis round-trip observed; `classify()` maps it to a `CheckOutcome` (the engine rule; the `RedisProbe` port + adapter that produce it land with the running check) |
| `RedisConfigResult` | provisioning (engine) | Phase 1 (R2) | what R2's `CONFIG GET` observed; `evaluate(declared)` compares it against `RedisPolicy` → `CheckOutcome` (the #1268/#1270 ENOSPC guard; the `RedisProbe` read-policy method + adapter land with the running check) |
| `CrossWriteResult` | provisioning (engine) | Phase 1 (R3) | what R3's cross-instance write probe observed; `classify()` maps it to a `CheckOutcome` (the behavioural "three SEPARATE instances" check; the cross-write port method + adapter land with the running check). R3 also has a pure `run_r3_distinct` model check (a fn — no `##` heading) |
| `RedisProbe` | provisioning (engine) | Phase 1 | the async port the redis checks reach an instance through (prose-only, no trait fence); `run_r1` calls it then `classify()` |
| `RedisRoundTripProbe` | provisioning-podman | Phase 1 | the podman-adapter `RedisProbe` impl (redis-rs SET/GET/DEL); first member of the `provisioning-podman` adapter crate |
| `DnsResolution` | provisioning (engine) | Phase 1 (N1) | what N1's inter-container DNS probe observed; `classify()` maps it to a `CheckOutcome` (Resolved → Pass, Unresolved / NetworkMissing → Fail) |
| `NetworkProbe` | provisioning (engine) | Phase 1 (N1) | the async port the N1 check resolves a container name on a podman network through (prose-only, no trait fence); `run_n1` calls it then `classify()` |
| `PodmanNetworkProbe` | provisioning-podman | Phase 1 (N1) | the podman-adapter `NetworkProbe` impl (`podman run --network … getent hosts`); resolves a container name from an ephemeral container on the network |
| `MeiliHealth` | provisioning (engine) | Phase 1 (M1) | what M1's meili `/health` probe observed; `classify()` maps it to a `CheckOutcome` (Available → Pass, Unavailable / Unreachable → Fail) |
| `MeiliProbe` | provisioning (engine) | Phase 1 (M1) | the async port the M1 check reaches meili `/health` through (prose-only, no trait fence); `run_m1` calls it then `classify()` |
| `HttpMeiliProbe` | provisioning-podman | Phase 1 (M1) | the adapter `MeiliProbe` impl (reqwest `GET {url}/health`); model-injected URL |
| `Baker` | provisioning (engine) | Phase 2 (image) | new port (prose-only, no trait fence); bakes one `ImageManifest`, mints the produced `Digest` — the Image-layer converge, distinct from `Provisioner` |
| `BakeOutcome` | provisioning (engine) | Phase 2 (image) | rich bake result `Baked { digest }` / `Failed { stage, detail }` (never `bool`) |
| `BakeStage` | provisioning (engine) | Phase 2 (image) | the located bake phase a `Failed` names — closed enum `Build \| Smoke \| Mint` (never a `String`); in-image compile joins later |
| `PodmanBaker` | provisioning-podman | Phase 2 (image) | adapter `Baker` impl (`podman build` from a generated Containerfile; reuses `PodmanImageProbe` for the smoke-fence + digest-mint) |
| `ImageProbe` | provisioning (engine) | Phase 2 (image) | port (prose-only); `digest`→I1, `smoke`→I2 — the verify-battery's built-image I/O boundary |
| `PodmanImageProbe` | provisioning-podman | Phase 2 (image) | adapter `ImageProbe` impl (`podman image inspect --format {{.Digest}}` / `podman run --rm <image> <tool> --version`) |
| `ImageDigestResult` | provisioning (engine) | Phase 2 (I1) | what I1's digest read observed; `evaluate(pinned)` → `CheckOutcome` (Matches → Pass, Mismatched/Absent/Unreadable → Fail; digest-`None` class → Degraded) |
| `ToolSmokeResult` | provisioning (engine) | Phase 2 (I2) | what I2 (the glibc smoke-fence) observed; `classify()` → `CheckOutcome` (Linked → Pass, Failed/Unreachable → Fail) |
| `RunnerProbe` | provisioning (engine) | Phase 2 (U1) | port (prose-only); reads a runner binary's `--version` `BuildProvenance` |
| `HostRunnerProbe` | provisioning-podman | Phase 2 (U1) | adapter; globs the deployed `*-runner` binaries, execs `--version`; **empty glob = Fail** (#713) |
| `RunnerProvenanceResult` | provisioning (engine) | Phase 2 (U1) | what U1 observed; `evaluate(basis)` → `CheckOutcome` (runner sha == `$HEAD` → Pass, else Fail) |
| `PendingTopologyApply` | (not here) | Phase 3 | heading lands under **`orchestration.md`** beside the hold, NOT under `provisioning.md` (RFC §8) |

`Executor`, `Forge`, `LocalPodmanExecutor`, `RaQuerySidecarGuard`, `PendingRedeploy`,
`TraceWriter`, `RedisConfig` / `SccacheConfig` / `MeiliConfig`, and `BuildProvenance` are
**REUSED by citation** — they keep their current owning headings (`spawner.md`, `briefing.md`,
`brief_state_stream.md`, `configuration.md`; `BuildProvenance` is owned in `orchestrator-types`)
and get **no heading here** (a second heading for one type is a gate violation). The `Executor`
*trait* relocates to `orchestrator-types` in P-Executor, but its `## Executor` heading stays owned
by `spawner.md`. **`BuildProvenance` needs no relocation precursor:** the `{ sha, built_at,
version }` contract a runner emits on `--version` already lives in `orchestrator-types` (the one
legal workspace dependency), so the U1 check reaches it directly — the daemon's spawn-time
`check_container_sha_freshness` and the engine's provision-time U1 consume the same shared type.

The **const bundles** `EnvKeys` / `MountPaths` / `ContainerNaming` / `ContainerLabels` (the ~33
literals hardcoded in `spawner/*` today — RFC §4) land in `provisioning-model` as **`pub const`,
NOT `pub` types**, so they carry **no `##` heading** (the dialect rust reader ignores `const`,
`specs/dialect.md:62-66`). The Phase-2 spawner-fold REWRITE step reads them; their absence of a
heading is intentional, not an omission.

---

## Provisioner

*Port (new, RFC §3.7). Lands Phase 1 in the `provisioning` engine crate.* Converges the durable
substrate toward a declared `SubstrateSpec`. Returns a **rich outcome enum, never `bool`**
(dialect: no `bool` outcomes); the convergence of plumbing itself is delegated to the executor
backend (§ three planes), so this port expresses *declare + reconcile-to-declared*, not a
hand-rolled control loop. Authored **prose-only (no `rust` fence)** — the RFC pinned the port's
intent, not its signature; the coder owns the exact method surface and reconciles it against the
tree at promotion (`specs/dialect.md`: a fence-less trait opts out of signature equivalence;
concept-equivalence still binds).

`Executor` (dispatch / await / signal a configured unit) and `Forge` (PR / merge, forge-agnostic)
are the other two ports — both **REUSED** and owned elsewhere (`spawner.md ## Executor`; `Forge`
forge-agnostic), cited here, not redefined.

The first reconcile method is `ensure_network` (bring the declared podman network into existence);
`ensure_redis` / `ensure_meili` / digest reconcile join as further methods (prose updates, no new
heading). The `provisioning up` command composes the reconciles; it lands once the reconcile set is
fuller (mirroring how the verify CLI followed the battery).

## ConvergeOutcome

*`provisioning` engine (RFC §6 step 6). Lands Phase 1.* What one substrate-resource reconcile
produced: `Created` (the resource was absent and is now created), `AlreadyConverged` (it already
matched the declared state — the idempotent no-op), or `Failed { detail }` (the reconcile did not
complete). A rich enum, never `bool` (dialect): the created-vs-already distinction is operator-
meaningful and a failure is a located, typed state. The **mutating mirror** of the verify battery's
`CheckOutcome` (which observes; this converges). A value object of the provisioning engine.

## SubstrateSpec

*Aggregate root of `provisioning-model` (RFC §4). Lands Phase 1.* The whole desired substrate as
one declarative value, composing the leaf value objects: the `network` (`NetworkSpec`), the redis
trio (`redis`, a **list** of `RedisInstance` — one per `RedisRole`), `meili` (`MeiliManifest`),
the `sidecar` (`SidecarSpec`) and `sccache` (`SccacheSpec`). Pure data, zero logic, replacing the
spread of justfile recipes. The committed `provisioning/` manifest files (matching `seed/*.json`)
are its serialised form (RFC §15.2 — ratified yes).

The redis trio is a list rather than three named fields **on purpose**: "exactly three, one per
role, pairwise-distinct" is the invariant the **R3 verify check** exists to enforce behaviourally
(RFC §9). Baking it into the type would make the misconfigured states the battery is meant to
*catch* unrepresentable — which fights the context's declare-freely / verify-behaviourally
philosophy (RFC §2). The model declares; the battery verifies.

The **image set** (`Vec<ImageManifest>`) is **deferred to Phase 2** (the image pipeline, RFC §5):
`ImageManifest` itself lands in Phase 2, and the image set joins `SubstrateSpec` as an *additive*
field then. The Phase-1 aggregate brings up + verifies the running substrate (redis / network /
meili / sidecar / sccache) and is meaningful without the image set.

<!-- ## ImageManifest promoted into specs/concepts/provisioning.md (lands with the
     pub type + the SubstrateSpec.images field). -->

## PackageManager

*`provisioning-model` (RFC §4, §5). Lands Phase 2 (image pipeline); **donated** from
`registry.md ## PackageManager`.* The package-manager flavour a bake step invokes to install an
image-class's `packages` — `Apk` (Alpine) or `Apt` (Debian/Ubuntu). A closed set, so a rich enum,
never a `String` (dialect). Today it lives in `orchestrator-types` and `registry.md` owns it as the
**spawn-time** selector for a role's `binaries`; RFC §5 **eliminates spawn-time package
installation**, so its surviving meaning is **bake-time** (the selector `ImageManifest` carries) and
its owning context becomes Provisioning. It donates to the `provisioning-model` leaf — the same
`SubstrateClass` / `Mount`→`MountSpec` donation precedent — so `ImageManifest` can reach it without
inverting the dependency arrow (`orchestrator-types → provisioning-model`, the edge P1 already added
for `ImageRef`). **Transitional:** until the install-path drop retires spawn-time install (RFC §4
"DROP-after-bake" / §11), `AgentRole` still references the donated enum *from the leaf* — one type,
two consumers, the spawn-time one on its way out. The `## PackageManager` heading `git mv`s from
`registry.md` to `provisioning.md` in the donating slice (a second heading for one type is a gate
violation); the registry prose is deleted there, not duplicated.

### Image phase — the bake pipeline (RFC §5, lands Phase 2)

Spawn-time package installation is eliminated. Instead of pulling a bare public base image and
installing tools at spawn, the substrate **bakes a small set of finished image-classes ahead of
time** — tools embedded, each pinned to a content `Digest` — and a spawn boots a finished class
and customises with **code only**. This retires the host binary-cache (the `/host-binary-cache`
mount + the `install -m 0755` lines in the 5 role JSONs — RFC §5 retirement set): bakes land
first, the retirement follows. **Glibc-safe by construction** (`INV-provisioning-glibc-safe-bake`):
every baked binary is compiled *inside* its target image-class, never on the host, with the
post-bake `--version` smoke-fence (= verify-probe I2) proving it links there; the bake runs
host-side / in a build-container at redeploy, **never** in a coder / brief container (the #1270
no-toolchain rule).

**The image-class taxonomy** (RFC §15.3 deferred this "to spec time" — derived here from the live
fleet, which *is* spec time). The production roles (`seed/roles/*-agentry-v1.json`) run exactly
**two** base images, so the bake produces **two image-classes**. The model declares the set freely
(`SubstrateSpec.images: Vec<ImageManifest>`); the battery (I1 / I2) verifies it behaviourally:

| Class | `base` | `package_manager` | Roles that reference it | Embeds |
|---|---|---|---|---|
| **agent** | `debian:trixie-slim` | `Apt` | the Claude-Max + cheap-model roles — coder, coder-doc, ac-verifier-{claude,gemini,grok,mistral}, ci-watcher, shipper, ops-dispatcher, pr-rebaser, intent-indexer, mission-wake, … | `git`, `curl`, `ca-certificates` (apt) **plus `cfdb` + `graph-specs`** — the binaries today `install`-ed from the `/host-binary-cache` mount, which RFC §5 retires, so they bake into the image (glibc-safe). The `claude` / gemini / grok CLIs, the host tools (`ship`, `dead-pub-check`, `rtk`), **and the role-runner binary itself** stay **mounted** (`MountSpec` — credentials + redeploy-step-5 host-staging), never baked |
| **toolchain** | `rust:1.96` | `Apt` | the compile-capable roles — reviewer-mechanical, archaeologist, auditor, formatter, planner, reviewer-claude, verifier-claude | the Rust toolchain (in the `rust:1.96` base) + `rustup rustfmt`/`clippy`, nightly, `cargo-udeps`, `cargo-machete`, and **`cfdb` / `graph-specs` / `sccache` compiled in-image** (the pinned `cargo install --git` steps — glibc-safe by construction). Runner + `claude` stay mounted, as for the agent class |

The `alpine` / `bookworm` images on the non-`agentry-v1` roles are test / echo fixtures, not baked
classes. The exact per-class `packages` / `bootstrap_commands` are refined at bake-slice time
against each role's current spawn-time bootstrap; the **shape** — two classes, these bases +
managers + role-mapping — is the taxonomy derived here.

**Two facts the live-fleet read forces** (corrected against `seed/roles/*.json`, against which the
earlier "Embeds" prose understated both classes). First, the **role-runner binary is mounted, not
baked** — host-staged by `cargo install --bins` (redeploy step 5, the bootstrap-paradox cleavage)
and U1-verified, so it is never an image input; only the *substrate* tools (`cfdb`, `graph-specs`,
the OS packages) bake, and the per-role `claude` CLI + host tools stay mounted with it. Second, the
**agent class must embed `cfdb` + `graph-specs`, which are Rust binaries, but its `debian:trixie-slim`
base ships no toolchain** — so the two are compiled glibc-safe in a Rust builder (forward-compatible
to the slim runtime), the slim image carrying only the binaries. Whether that is a single-stage
transient toolchain or a multi-stage builder/`COPY` is the bake slice's choice; the I2 smoke-fence
(`tool --version` inside the produced image) is the guard either way. Omitting these two from the
agent class is the one latent error the taxonomy must not ship: `coder` reads with them today via the
`/host-binary-cache` mount RFC §5 retires.

**Multi-stage bake — the slim class copies prebuilt binaries, never compiles in place.** The agent
class must embed `cfdb` + `graph-specs` (Rust binaries) into a `debian:trixie-slim` base that ships
no toolchain. Installing a transient Rust toolchain into the slim image to compile them there is
rejected — it bloats the image and defeats the slim base (slow+clean over fast+dirty). The clean
shape is **multi-stage**: a Rust **builder stage** compiles the embedded binaries (the same pinned
`cargo install --git` steps the `toolchain` class runs), and the slim runtime stage **copies only
the produced binaries** out of it. Glibc-safe by construction — the builder is debian-based (the
`rust:1.96` family, an older glibc) and forward-compatible to the trixie runtime; the I2 `--version`
smoke-fence on the *produced* image is the guard that the copied binary links there. The `toolchain`
class needs no builder — its base *is* the toolchain, so it compiles in-image directly.

This is the bake-engine gap the realizing slice closes: today `ImageManifest` + `containerfile_for`
are **single-stage** (`FROM base`, one package-install step, a `RUN` per `bootstrap_command`). The
slice adds an optional `builder` recipe to `ImageManifest` — the builder image, its build steps, and
which produced binary paths the runtime copies — and `containerfile_for` emits the
`FROM <builder> AS build` … `COPY --from=build` form when it is set; an unset `builder` bakes
single-stage exactly as today. A field addition is invisible to graph-specs (the dialect rust reader
ignores fields), so it lands as a prose + field update on the existing
`concepts/provisioning.md ## ImageManifest` heading **with** the slice — no new heading.

**`produces` already landed** (`concepts/provisioning.md ## ImageManifest`): the `ImageRef` the
class produces — its `name` roles reference and I1 pins, its `digest` minted at bake and committed
back (RFC §4). The realizing slice rewrites the affected `seed/roles/*.json` `image` from the bare
base to the baked class's `name` (sequenced with the install-path drop, § Configure /
Keep-drop-rewrite).

**The bake entry point.** `provisioning bake` parallels `provisioning up` / `verify`: backed by the
`Baker` port, it builds each declared `ImageManifest`, mints the produced `Digest`, and commits it
to the manifest. It supersedes the embedded-runner half of redeploy step 5 (`cargo install
--bins`, the cleavage line — § Redeploy sequence) for the baked classes; host-side daemon / runner
staging stays shell (the bootstrap paradox). On the Phase-2 landing, `run_battery` (`## ProvisionVerdict`)
gains **I1** (per declared image-class), **I2** (per embedded tool of each class) and **U1** (across
the deployed runner glob), so the redeploy hard gate (RFC §6 step 7) verifies the **baked images
and staged runners**, not only the running plumbing. **D1** (instance-lock acquirable pre-launch /
daemon marker `.sha == basis` post-boot, the #1866 guard) **has since landed** — `LockProbe` /
`HostLockProbe` (a *conformist re-implementation* of the flock that does NOT consume the daemon's
`InstanceLock`, honouring the dependency-direction fence) + `MarkerProbe` / `RedisMarkerProbe`,
composed by `run_prelaunch_checks` and the post-boot verify path (not by the substrate `run_battery`,
since both are deploy-context). The dependency-direction question resolved to conformist re-impl.

## Baker

*Port (`provisioning` engine; the Image-layer bake mechanism, RFC §5). Lands Phase 2.* Converges
one declared `ImageManifest` into a built, pinned image: it builds from the `base`, installs
`packages` via the `package_manager`, runs the `bootstrap_commands`, compiles any embedded binaries
*inside the target image* (glibc-safe), runs the post-bake `--version` smoke-fence (the I2 check,
reused at bake time to refuse a bad build), and **mints the produced `Digest`** — reporting a
`BakeOutcome`. **Distinct from `Provisioner`:** `Provisioner` converges the *durable substrate* (the
Provision / Terraform layer — redis trio, network, meili); `Baker` converges an *image-class* (the
Image / Packer layer). Different lifecycle layer, different cadence (image-version bump vs
plumbing-convergence), so a distinct port — not a `Provisioner` method (RFC §2 four-layer table).
Returns a **rich outcome enum, never `bool`** (dialect); authored **prose-only (no trait fence)** —
the coder owns the exact signature. The bake **I/O is the adapter's** (`provisioning-podman`); the
engine owns the bake *rule* (what a well-formed bake is) and the commit of the minted digest.

## BakeOutcome

*`provisioning` engine (RFC §5). Lands Phase 2.* What one bake produced: `Baked { digest }` (the
image built, passed the smoke-fence, and the content `Digest` was minted — the value committed back
to the manifest) or `Failed { stage, detail }` (the bake stopped at a named `BakeStage`; `detail`
carries the cause). A rich enum, never `bool` (dialect); the typed `stage` is what makes a bake
failure a *located* state rather than an opaque non-zero. A value object of the provisioning engine.

## BakeStage

*`provisioning` engine (RFC §5). Lands Phase 2.* Where in a bake a failure occurred — the located
phase a `BakeOutcome::Failed` names: `Build` (the image build itself — base pull, package install
via the `PackageManager`, and the `bootstrap_commands`, run as one image build), `Smoke` (the
post-bake `--version` smoke-fence found a tool that does not link / run inside the produced image —
the glibc trap, the I2 check reused at bake time), or `Mint` (the image built and smoked clean but
its content digest was unreadable / malformed). A closed enum, never a `String` (dialect). The
in-image binary-compile joins as a further stage when it lands. A value object of the provisioning
engine.

## ImageProbe

*Port (`provisioning` engine; the verify-battery's built-image I/O boundary, RFC §9 — I1 / I2).
Lands Phase 2.* The async port the two image checks reach a built image through. `digest(image)`
reads the local image's content digest and reports an `ImageDigestResult`; the `run_i1` runner
calls it then `ImageDigestResult::evaluate(pinned)`, wrapping the verdict in a `ProvisionCheck
{ id: "I1", .. }`. `smoke(image, tool)` executes `tool --version` *inside* the image and reports a
`ToolSmokeResult`; the `run_i2` runner calls it then `ToolSmokeResult::classify()`, wrapping the
verdict in a `ProvisionCheck { id: "I2", .. }` — the same glibc smoke-fence the `Baker` runs
post-bake, now standing as a verify check (`INV-provisioning-glibc-safe-bake`). The engine owns both
rules; the I/O is the adapter's. **Distinct from `RedisProbe` / `NetworkProbe` / `MeiliProbe`**
(redis TCP / podman-network DNS / meili HTTP): this observes a built container image. The image name
and tool are model-injected, never hardcoded. Authored prose-only (no trait fence) — the coder owns
the exact async signatures.

## PodmanImageProbe

*Adapter (`provisioning-podman`). Lands Phase 2.* The local-podman implementation of `ImageProbe`:
`digest` runs `podman image inspect --format '{{.Digest}}'` and maps the read — a content digest
read → the parsed value, an image absent locally → `Absent`, an inspect error or unparseable digest
→ `Unreadable { detail }`. `smoke` runs `podman run --rm <image> <tool> --version` and maps the exit
— a zero exit (the tool linked and ran) → `Linked`, a non-zero exit → `Failed { detail }` (the
broken / glibc-skewed build), a podman / transport error → `Unreachable { detail }`. It depends only
on the `provisioning` engine plus `tokio` (async process spawning) — no daemon-crate dependency (the
dependency-direction fence).

## PodmanBaker

*Adapter (`provisioning-podman`). Lands Phase 2.* The local-podman implementation of `Baker`: it
generates a Containerfile from the `ImageManifest` (a `FROM` the optionally-pinned `base`, a
package-install step via the `PackageManager` when `packages` is non-empty, a step per
`bootstrap_command`), runs `podman build` tagging the result with the `produces` name, then **reuses
`PodmanImageProbe`** for the post-bake smoke-fence (`smoke` on each `smoke_tool`) and the
produced-digest read (`digest`) — minting a validated `Digest`, and mapping a build / smoke /
digest-read failure to `BakeOutcome::Failed` at the matching `BakeStage`. The only `podman` process
literal is `podman build`, isolated in `baker.rs` (the smoke + digest reads delegate to
`image_probe.rs`); the file joins the `arch-ban-podman-outside-spawner` exemption set alongside
`network_probe.rs` / `image_probe.rs`. No daemon-crate dependency (the dependency-direction fence).

## PodmanProvisioner

*Adapter (`provisioning-podman`). Lands Phase 1.* The local-podman implementation of `Provisioner`
(the `provisioning up` side): `ensure_network` checks `podman network exists` and, when absent, runs
`podman network create` — idempotent (already-exists → `AlreadyConverged`, created → `Created`,
create failure / exec error → `Failed { detail }`). It carries **no `podman` literal of its own** —
the network podman calls are owned by the sibling `network_probe.rs` (the podman-network surface,
already fence-exempt), which this adapter composes. So no new fence exemption. No daemon-crate
dependency (the dependency-direction fence).

## ImageDigestResult

*`provisioning` engine (RFC §9, the I1 check). Lands Phase 2.* What an image-digest read
**observed**: `Matches` (the local image's content digest equalled the pinned `Digest`),
`Mismatched { expected, actual }` (the image is present but its digest differs from the pinned one —
a rebuilt-not-committed image), `Absent` (no local image of that name), or `Unreadable { detail }`
(the digest could not be read). A value object of the provisioning engine. It is the **observation**,
kept distinct from the **verdict**: `evaluate(pinned)` compares the read against the manifest's
pinned `Digest` → `CheckOutcome` — `Matches` → `Pass`, `Mismatched` → `Fail` naming
expected-vs-actual, `Absent` → `Fail`, `Unreadable` → `Fail`. A manifest whose produced
`ImageRef.digest` is still `None` (a name-pinned class not yet baked) yields `Degraded` — there is no
pinned digest to check against yet, which is not a failure of the running image. Separating the I/O
(the adapter's `inspect`) from the comparison (the engine's I1 rule) keeps the rule a pure function,
testable without podman.

## ToolSmokeResult

*`provisioning` engine (RFC §9, the I2 check = the glibc smoke-fence, RFC §5). Lands Phase 2.* What
an in-image `tool --version` execution **observed**: `Linked` (the tool executed and returned
cleanly — it links against the image's libc), `Failed { detail }` (the tool was present but did not
run — the broken / glibc-skewed build I2 exists to catch), or `Unreachable { detail }` (the image
could not be run at all). A value object of the provisioning engine. It is the **observation**, kept
distinct from the **verdict**: `classify()` maps it to a `CheckOutcome` — `Linked` → `Pass`,
`Failed` → `Fail`, `Unreachable` → `Fail`. This is the executable form of "a binary that cannot link
there is never installed" (RFC §5): the `Baker` runs it post-bake to refuse a bad build, and the
battery runs it as a standing check.

## RunnerProbe

*Port (`provisioning` engine; the verify-battery's runner-binary I/O boundary, RFC §9 — U1). Lands
Phase 2.* The async port the U1 check reads a role-runner binary's embedded build provenance
through. `provenance(runner)` executes `<runner> --version` and reports a `RunnerProvenanceResult`;
the `run_u1` runner calls it then `RunnerProvenanceResult::evaluate(basis)`, wrapping the verdict in
a `ProvisionCheck { id: "U1", .. }`. It **REUSES `orchestrator-types ## BuildProvenance`** — the
`{ sha, built_at, version }` contract a runner emits on `--version`, already in the shared kernel —
so U1 needs no relocation precursor (the same type the daemon's spawn-time
`check_container_sha_freshness` already parses). **Distinct from `ImageProbe`** (which observes a
built image): this observes a host-side runner binary's `--version`. The runner paths and the basis
are model-injected, never hardcoded. Authored prose-only (no trait fence) — the coder owns the exact
async signature.

## HostRunnerProbe

*Adapter (`provisioning-podman`). Lands Phase 2.* The host-side implementation of `RunnerProbe`: it
execs `<runner> --version`, parses the single JSON line into `orchestrator-types::BuildProvenance`,
and reports a `RunnerProvenanceResult` — a parsed provenance → `Observed { sha }`, a non-zero /
empty / unparseable `--version` → `Unreadable { detail }`. The adapter also runs U1 **across the
runner glob** (`run_u1_all`, a function — no `##` heading): it enumerates the deployed `*-runner`
binaries, probes each, and — the **#713 guard** — treats an **empty glob as `Fail`, never a silent
pass** (a redeploy that staged zero runners must abort, not green). It depends only on the
`provisioning` engine plus `orchestrator-types` (for `BuildProvenance`) and `tokio` — no daemon-crate
dependency. (It lives in `provisioning-podman` as the local-substrate adapter crate even though it
touches no podman — RFC §3.2.)

## RunnerProvenanceResult

*`provisioning` engine (RFC §9, the U1 check). Lands Phase 2.* What a runner-binary `--version` read
**observed**: `Observed { sha }` (the `--version` line parsed into a `BuildProvenance`, carrying the
runner's embedded git SHA) or `Unreadable { detail }` (the exec failed, returned empty / non-zero, or
did not parse). A value object of the provisioning engine. It is the **observation**, kept distinct
from the **verdict**: `evaluate(basis)` compares the observed `sha` against the injected deploy
`basis` (`$HEAD`) → `CheckOutcome` — equal → `Pass`, differing → `Fail` naming runner-sha-vs-basis
(the `ContainerSHAStaleness` caught at *provision*, before the daemon launches, not at spawn),
`Unreadable` → `Fail`. Separating the I/O (the adapter's exec + parse) from the comparison (the
engine's U1 rule) keeps the rule a pure function, testable without a runner binary. The empty-glob =
`Fail` (#713) is the trio-runner's property, not this per-runner rule's.

## RedisRole

*`provisioning-model` (RFC §4). Lands Phase 1.* The three-instance taxonomy as a rich enum —
`State` (`agentry-dev-redis`, durable brief state + trace streams), `Sccache`
(`agentry-sccache-redis`, the compile cache), `Test` (`agentry-test-redis`, the ephemeral
verifier sandbox). A closed set, so an enum, never a `String` (dialect: no `String` for a closed
taxonomy). It is the typed name of the CLAUDE.md "three SEPARATE instances" rule — the thing R3
proves pairwise-distinct. (Design decision: the RFC §4 table carried `role` as a bare
`RedisInstance` field; elevated to a named value object so the taxonomy is one closed type the
verify battery and the aggregate both reference.)

## RedisPolicy

*`provisioning-model` (RFC §4). Lands Phase 1.* The per-instance operational posture, a value
object carrying `appendonly` (bool), `maxmemory` (optional — e.g. `4gb` for state, `8gb` for
sccache; **absent for the save-nothing test instance**), `maxmemory_policy` (optional — e.g.
`noeviction` for state, `allkeys-lru` for sccache; **absent for test**) and `requires_auth`
(bool). This is the unit the R2 check reads back via `CONFIG GET` and compares against the model;
the policy mismatch that fills the state AOF is exactly #1268 / #1270. **`requires_auth` is a
posture flag, never the secret:** a declarative manifest committed to `provisioning/` MUST NOT
embed the redis password. The password value is owned by `configuration.md ## RedisConfig` (its
`url` may embed it) and injected at bring-up; the model declares only *whether* auth is required
(state `true`; sccache / test `false`). This mirrors the secret-exclusion `configuration.md`
already follows (RedisConfig excludes `judge_api_key`, owned by `secrets.md`). (Design decision:
the RFC §4 table listed `password` inline under `policy`; reshaped to `requires_auth` so no secret
enters the committed desired-state, and `policy` elevated to a named value object — the verified
unit behind the ENOSPC scar.)

## RedisInstance

*`provisioning-model` (RFC §4). Lands Phase 1.* One redis instance's desired state — its
`role` (`RedisRole`), `name` (the container name), `host_port` (**optional**: `Some(6380)` for
state, `Some(6381)` for test, **`None` for sccache**, which `agentry-net-up` attaches DNS-only
with no host mapping), `container_port` (always `6379`) and `policy` (`RedisPolicy`). Replaces the
justfile `*-redis-up` flags + the CLAUDE.md prose. The connection (and the auth secret) are
**delegated to** `configuration.md ## RedisConfig`; this declares the desired *instance* shape,
not a parallel connection type.

> Reality note (code is ground truth): the sccache instance has **no** host-port mapping in
> `agentry-net-up` — the "host 6382" in CLAUDE.md / `configuration.md ## SccacheConfig` prose is
> not realised by the recipe. `host_port: Option<u16>` represents the three instances honestly;
> the prose discrepancy is flagged here, not transcribed into a false literal.

## NetworkSpec

*`provisioning-model` (RFC §4). Lands Phase 1.* The podman network every spawned container joins
— its `name` (`agentry-net`). Inter-container DNS is provided by the network (aardvark-dns) and
verified by N1; the network identity is the only stored desired-state field. Replaces the
scattered network-name literals.

## MeiliManifest

*`provisioning-model` (RFC §4). Lands Phase 1.* The Meilisearch instance desired state — its
`image` (`ImageRef`, today `getmeili/meilisearch:v1.10`, name-pinned), `host_port` (`7700`) and
`container_port` (`7700`). The connection URL is **delegated to** `configuration.md ## MeiliConfig`
(`cfg.meili.url`); the singleton container name is a `ContainerNaming` const, not a field.

## SidecarSpec

*`provisioning-model` (RFC §4). Lands Phase 1.* `{ image, mcp_port, mcp_path }` — the ra-query
sidecar desired-state. The sidecar's RAII Drop-kill *behaviour* stays owned by
`spawner.md ## RaQuerySidecarGuard` (REUSED); this is the declarative shape only.

## SccacheSpec

*`provisioning-model` (RFC §4). Lands Phase 1.* The sccache compile-cache desired-state —
`enabled` (bool), `key_prefix` (today `agentry`, per the spawner's `SCCACHE_REDIS_KEY_PREFIX`) and
`redis_instance` (a `RedisRole`, = `RedisRole::Sccache`: the typed pointer to the **dedicated**
`agentry-sccache-redis` instance). **Delegates to** `configuration.md ## SccacheConfig` (corrected
in this transcript PR — the config struct is empty, and the dedicated `agentry-sccache-redis`
instance is run by `agentry-net-up`, not by the empty config struct; this is the desired-state
declaration, not a parallel config type).

## MountSpec

*`provisioning-model` (RFC §4, §10; **donated** from `registry.md ## Mount`, renamed in P1).* A
host→container bind mount on a role, optionally read-only. Relocated from `orchestrator-types`
into the provisioning model with the `Mount`→`MountSpec` rename; `registry.md ## Mount` is deleted
in the same P1 PR.

## SubstrateClass

*`provisioning-model` (RFC §4, §10; **donated** from `registry.md ## SubstrateClass` in P1).*
Where an agent runs: Podman, Docker, LXC, SSH, or VM; picked per role (today only the Podman path
exists). Relocated unchanged from `orchestrator-types`; `registry.md ## SubstrateClass` is deleted
in the same P1 PR. (Distinct from the context name — see *Distinct from*.)

## ProvisionCheck

*`provisioning` engine (RFC §9). Lands Phase 1.* One check's **result** in the verify battery: its
`id` (the check label, e.g. `R1`; a typed `CheckId` catalog replaces the `String` when the runner
lands with the checks) and its `outcome` (a `CheckOutcome`). Each check is **behavioural** — not an
existence read. `provisioning verify` runs the battery and is the **hard gate**: it blocks daemon
launch (§ Provision redeploy step 7) and intake un-park (§ Topology). Endpoints are model-injected,
never hardcoded-localhost; the run is event-driven (no poll / sleep). The battery **consumes** the
owned predicates where they exist (`check_container_sha_freshness`, `InstanceLock`) rather than
re-deriving them:

| ID | Check | Catches |
|---|---|---|
| R1 | redis round-trip SET / GET / DEL per instance; `NOAUTH` → Degraded | dead / misconfigured instance |
| R2 | `CONFIG GET` policy vs model | **#1268 / #1270 ENOSPC** (sccache policy on the state AOF) |
| R3 | trio pairwise-distinct + cross-write isolation | the CLAUDE.md "three SEPARATE instances" rule, executable |
| N1 | inter-container DNS on the network | aardvark-dns down / network missing |
| M1 | meili `/health` round-trip | search substrate down |
| I1 | image digest == pinned | rebuilt-not-committed image |
| I2 | EXEC tool `--version` inside the baked image (**= the glibc smoke-fence, §5**) | broken / glibc-skewed image build |
| U1 | every `*-runner --version .sha == $HEAD`; **zero-runner-glob = Fail** (#713 guard) | `ContainerSHAStaleness` caught at provision, not spawn |
| D1 | instance-lock acquirable (pre-launch) / marker `.sha == basis` (post-boot) | **#1866** double-daemon |

## ProvisionVerdict

*`provisioning` engine (RFC §6, §9). Lands Phase 1.* `{ checks: Vec<ProvisionCheck> }` — the
aggregate result of a verify run. The whole-run decision is **derived** from the checks via
`outcome()`, never stored (no drift): any failed check → `Fail`, else any degraded check →
`Degraded`, else `Pass`. The aggregate **reuses `CheckOutcome`** — its `Fail` / `Degraded`
summarise the offending check ids — rather than introducing a new `Verdict` type: `Verdict` is
already owned by `outcome.md ## Verdict` (the brief terminal verdict, `orchestrator-types`), and a
second one would be a homonym split-brain. The `Degraded` aggregate is what lets the redeploy
sequence's graceful-degrade cases (`NOAUTH`, missing pass-file, degraded-skip) be typed states,
not silent skips.

## CheckOutcome

*`provisioning` engine (RFC §9). Lands Phase 1.* `Pass | Fail { expected, actual } | Degraded
{ reason }` — the per-check outcome. Named to avoid the taken `ProbeOutcome`
(`intake_validation.md`). A rich enum, never `bool` (dialect).

## RedisProbeResult

*`provisioning` engine (RFC §9, the R1 check). Lands Phase 1.* What a redis round-trip (SET / GET /
DEL of a sentinel key) **observed** against one instance: `RoundTripped` (the cycle completed and
the value matched), `AuthRequired` (the server demanded auth the probe could not satisfy —
`NOAUTH`), or `Unreachable { detail }` (the round-trip could not complete — connect refused,
timeout, or value mismatch; `detail` carries the cause). A value object of the provisioning engine.

It is the **observation**, kept distinct from the **verdict**: `classify()` maps it to a
`CheckOutcome` — `RoundTripped` → `Pass`, `AuthRequired` → `Degraded` (per R1's `NOAUTH → Degraded`,
RFC §9), `Unreachable` → `Fail`. Separating the I/O observation (produced by the adapter) from the
verdict mapping (the engine's R1 rule) keeps the rule a pure function, testable without a redis. The
`RedisProbe` port that yields it and the redis adapter that implements that port land with the
running check (the next slice).

## RedisConfigResult

*`provisioning` engine (RFC §9, the R2 check). Lands Phase 1.* What a `CONFIG GET` read of a redis
instance's runtime policy **observed**: `Observed` (the three policy keys — the `appendonly`
durability flag, the `maxmemory` byte ceiling, and the `maxmemory_policy`), `AuthRequired`
(`NOAUTH`), or `Unreachable { detail }` (the config could not be read). A value object of the
provisioning engine.

It is the **observation**, kept distinct from the **verdict**: `evaluate(declared)` compares it
against the declared `RedisPolicy` → `CheckOutcome` — all three policy fields matching → `Pass`; any
field diverging → `Fail` naming the model-vs-runtime mismatch; `AuthRequired` → `Degraded`;
`Unreachable` → `Fail`. The declared human `maxmemory` form (`4gb`) is normalized to bytes before
comparison against the runtime byte count; an absent declared `maxmemory` / `maxmemory_policy`
expects the redis defaults (`0` / `noeviction`). `requires_auth` is **not** compared here — auth
liveness is R1's concern, and `CONFIG GET requirepass` would surface the secret. This is the
#1268 / #1270 ENOSPC guard made executable: the check that catches a state instance silently running
`appendonly no`, or a cache instance without `allkeys-lru`. Separating the I/O observation (the
adapter's `CONFIG GET`) from the comparison (the engine's R2 rule) keeps the rule a pure function,
testable without a redis. The `RedisProbe` `read_policy` method that yields it and the
`RedisRoundTripProbe` adapter that implements it land in the running-check slice.

## CrossWriteResult

*`provisioning` engine (RFC §9, the R3 check). Lands Phase 1.* What a cross-instance write probe
**observed**: a unique sentinel written to one instance is then looked for in a second — `Isolated`
(absent from the second instance — the two are separate stores), `Leaked { detail }` (the sentinel
appeared in the second instance — they share a store, exactly the #1268/#1270 sharing),
`AuthRequired` (`NOAUTH`), or `Unreachable { detail }` (the probe could not complete). A value object
of the provisioning engine.

It is the **observation**, kept distinct from the **verdict**: `classify()` maps it to a
`CheckOutcome` — `Isolated` → `Pass`, `Leaked` → `Fail`, `AuthRequired` → `Degraded`, `Unreachable`
→ `Fail`. This is the **behavioural half of R3**, the executable form of the "three SEPARATE
instances" rule (CLAUDE.md ## Terminal rules): it proves at runtime that a write to one redis does
not surface in another. R3's **other half** is a pure model check, `run_r3_distinct` (a fn — no `##`
heading), which confirms the trio is pairwise-distinct (distinct roles, names, and published ports)
before any I/O — catching a malformed manifest that declares two instances as one. The cross-write
port method (`cross_write`) and the `RedisRoundTripProbe` adapter that performs the write / read /
cleanup land in the running-check slice, alongside `run_r3` (single-pair runner) and `run_r3_trio`.

## RedisProbe

*Port (`provisioning` engine; the verify-battery's redis I/O boundary). Lands Phase 1.* The async
port the redis checks reach an instance through: `round_trip(endpoint)` performs a SET / GET / DEL
of a sentinel key against the model-injected `endpoint` and reports a `RedisProbeResult`. The engine
owns the rule — the `run_r1` runner calls `round_trip` then `RedisProbeResult::classify()`, wrapping
the verdict in a `ProvisionCheck { id: "R1", .. }` — while the I/O is the adapter's. A second method,
`read_policy(endpoint)`, reads the instance's runtime policy (`CONFIG GET appendonly / maxmemory /
maxmemory-policy`) and reports a `RedisConfigResult`; the `run_r2` runner calls it then
`RedisConfigResult::evaluate(declared)`, wrapping the verdict in a `ProvisionCheck { id: "R2", .. }`.
A third method, `cross_write(writer_endpoint, reader_endpoint)`, writes a unique sentinel to one
instance and looks for it in a second, reporting a `CrossWriteResult`; the `run_r3` runner calls it
then `CrossWriteResult::classify()`, wrapping the verdict in a `ProvisionCheck { id: "R3", .. }`.
**Distinct from `Provisioner`** (which converges the substrate toward a `SubstrateSpec`); this only
*observes*. Endpoints are model-injected, never hardcoded-localhost; the probes are event-driven
(no poll / sleep). Authored prose-only (no trait fence) — the coder owns the exact async signatures.

## RedisRoundTripProbe

*Adapter (`provisioning-podman`). Lands Phase 1.* The local-podman-substrate implementation of
`RedisProbe`: it opens a redis client to the `endpoint`, runs the SET / GET / DEL sentinel cycle,
and maps what it saw — a clean cycle whose value matched → `RoundTripped`; a `NOAUTH` / `WRONGPASS`
server error → `AuthRequired`; any connect / timeout / value mismatch → `Unreachable { detail }`. It
is the **first member of `provisioning-podman`**, the local-substrate adapter (RFC §3.2; Phase 2
folds the spawner tree into the same crate). It carries no daemon-crate dependency (the
dependency-direction fence): it depends only on the `provisioning` engine (for `RedisProbe` /
`RedisProbeResult`) plus `redis`.

The adapter also runs R1 **across the redis trio** (`run_r1_trio`, a function — no `##` heading):
for each `RedisInstance` it derives the **host-published endpoint** (`redis://127.0.0.1:{host_port}`,
since the justfile binds each instance to loopback) and round-trips it, labelling each check
`R1:{role}`. The **DNS-only sccache instance** (`host_port: None`) is **`Degraded`**, not `Fail`:
host-side verify cannot reach a network-only instance, and that is not the instance's fault — a
container-side probe is deferred. Endpoint derivation is the adapter's (host-reachability is
podman-host knowledge); the engine keeps owning the per-check rule (`run_r1` / `classify`) and the
`ProvisionVerdict` the trio run aggregates into.

It also implements `read_policy` for R2: `CONFIG GET appendonly / maxmemory / maxmemory-policy`
parsed into a `RedisConfigResult::Observed { appendonly, maxmemory (bytes), maxmemory_policy }`; a
`NOAUTH` / `WRONGPASS` server error → `AuthRequired`; any connect error or incomplete reply →
`Unreachable { detail }` (the `NOAUTH` / `WRONGPASS` predicate is shared with `round_trip`'s mapping).
The trio form `run_r2_trio` mirrors `run_r1_trio` — same host-endpoint derivation and the same
DNS-only sccache `Degraded` — but compares each instance's observed policy against its declared
`policy` via `evaluate`, labelling each check `R2:{role}`.

It also implements `cross_write` for R3: it writes a per-call-unique sentinel key to the writer
endpoint, reads it back from the reader endpoint (`Leaked` if present — a shared store; `Isolated` if
absent), and deletes the sentinel from the writer (best-effort cleanup); a `NOAUTH` / `WRONGPASS`
server error → `AuthRequired`, any connect error → `Unreachable { detail }`. The trio form
`run_r3_trio` iterates the **unordered pairs** of the trio: each pair of host-reachable instances is
cross-written and `classify`-d, labelled `R3:{role}-{role}`; a pair touching the DNS-only sccache
instance (no host port) is `Degraded`.

## DnsResolution

*`provisioning` engine (RFC §9, the N1 check). Lands Phase 1.* What an inter-container DNS probe
**observed**: `Resolved { address }` (the target container name resolved on the network, to
`address`), `Unresolved { detail }` (the name did not resolve — aardvark-dns down or the target
absent), or `NetworkMissing { detail }` (the podman network itself does not exist). A value object of
the provisioning engine.

It is the **observation**, kept distinct from the **verdict**: `classify()` maps it to a
`CheckOutcome` — `Resolved` → `Pass`, `Unresolved` → `Fail`, `NetworkMissing` → `Fail`. This is the
executable form of "inter-container DNS works" (RFC §9 N1), catching aardvark-dns down or the network
missing. The `NetworkProbe` port that yields it and the `PodmanNetworkProbe` adapter that performs
the resolution land with the running check.

## NetworkProbe

*Port (`provisioning` engine; the verify-battery's podman-network I/O boundary). Lands Phase 1.* The
async port the N1 check resolves a container name through: `resolve(network, target)` attempts to
resolve `target` (a container name) on `network` from an ephemeral container attached to it,
reporting a `DnsResolution`. The engine owns the rule — the `run_n1` runner calls `resolve` then
`DnsResolution::classify()`, wrapping the verdict in a `ProvisionCheck { id: "N1", .. }`. **Distinct
from `RedisProbe`** (which observes a redis instance over TCP): this observes name resolution on a
podman network. Authored prose-only (no trait fence) — the coder owns the exact async signature.

## PodmanNetworkProbe

*Adapter (`provisioning-podman`). Lands Phase 1.* The local-podman-substrate implementation of
`NetworkProbe`: it first checks the network exists (`podman network exists`), then runs an ephemeral
container on it (`podman run --rm --network <network> <image> getent hosts <target>`) and maps what
it saw — a zero exit with a resolved address → `Resolved`; a non-zero `getent` exit → `Unresolved`;
an absent network → `NetworkMissing`. The probe `image` is injected (any image carrying `getent`
reachable on the network — the substrate's redis image serves); `getent hosts` is used rather than
busybox `nslookup`, which does not work against aardvark-dns. It depends only on the `provisioning`
engine plus `tokio` (async process spawning) — no daemon-crate dependency (the dependency-direction
fence).

## MeiliHealth

*`provisioning` engine (RFC §9, the M1 check). Lands Phase 1.* What a meili `/health` probe
**observed**: `Available` (the endpoint reported the search substrate is up), `Unavailable { detail }`
(reached but not healthy — a non-success status or an unexpected body), or `Unreachable { detail }`
(the endpoint could not be reached). A value object of the provisioning engine.

It is the **observation**, kept distinct from the **verdict**: `classify()` maps it to a
`CheckOutcome` — `Available` → `Pass`, `Unavailable` → `Fail`, `Unreachable` → `Fail`. This is the
executable form of "the search substrate is up" (RFC §9 M1). The `MeiliProbe` port that yields it and
the `HttpMeiliProbe` adapter that performs the `GET /health` land with the running check.

## MeiliProbe

*Port (`provisioning` engine; the verify-battery's meili I/O boundary). Lands Phase 1.* The async
port the M1 check reaches meili through: `health(url)` performs a `GET {url}/health` against the
model-injected `url` and reports a `MeiliHealth`. The engine owns the rule — the `run_m1` runner
calls `health` then `MeiliHealth::classify()`, wrapping the verdict in a `ProvisionCheck { id: "M1",
.. }`. **Distinct from `RedisProbe` / `NetworkProbe`** (redis TCP / podman-network DNS): this observes
an HTTP health endpoint. The `url` is delegated to `configuration.md ## MeiliConfig` (`cfg.meili.url`)
and model-injected, never hardcoded. Authored prose-only (no trait fence) — the coder owns the exact
async signature.

## HttpMeiliProbe

*Adapter (`provisioning-podman`). Lands Phase 1.* The implementation of `MeiliProbe`: a `reqwest`
client issues `GET {url}/health` (with a bounded timeout) and maps what it saw — a success status
whose body reports availability → `Available`; a non-success status or an unexpected body →
`Unavailable { detail }`; a transport / connect error → `Unreachable { detail }`. It depends only on
the `provisioning` engine plus `reqwest` (the workspace HTTP client) — no daemon-crate dependency
(the dependency-direction fence). The `url` carries no hardcoded literal (it is injected), so the
hardcoded-url fence is honoured.

## ProvisionCheckEvent

*`provisioning` engine (RFC §9). Lands Phase 1.* The observable event emitted per check, so a
verify run is a traceable event stream (consistent with the fail-loud, observable-events boundary,
RFC §2 / §14 D11), not an opaque pass/fail.

#### Redeploy sequence — the verified superset (RFC §6, lands Phase 2)

The typed `provisioning` CLI becomes the source of truth, superseding the quick-and-dirty justfile
**in phases**. Cleavage line: **`cargo install` stays shell** (bootstrap paradox); everything after
becomes typed verbs. The sequence is a **strict superset** of the live `just redeploy` recipe —
the v1 RFC silently dropped five scar-tissue guards; all are preserved (see
`INV-provisioning-redeploy-superset`). On Phase-2 landing this sequence becomes
`captain-doctrine.md ## Redeploy protocol` prose (companion edit 2), not a `provisioning.md`
heading:

```
1.  flock deploy-mutex (+ holder file)                         SHELL  [pre-cleavage]
    └ AGENTRY_DEPLOY_LOCK_HELD=1 re-entry preserved (#1844) into nested dev-down/up
2.  HEAD = git rev-parse; RUSTC_WRAPPER= (sccache bypass preserved)   SHELL
3.  provisioning quiesce --reason PendingRedeploy                 DAEMON (reuses inflight scan;
        preserves AGENTRY_REDEPLOY_FORCE override + degraded-skip path)
4.  just dev-down  (200>&- fd-close preserved, #1969)          SHELL
5.  cargo install --bins (runner + coder-precommit)            SHELL  ← CLEAVAGE LINE
        preserves the per-binary presence loop (#2037) — folded into I2 / U1
6.  provisioning up --basis $HEAD                                 ENGINE+PODMAN (reconcile net/redis-trio/meili/digests)
7.  provisioning verify --basis $HEAD  ── HARD GATE ──            ENGINE (§9 battery; incl. zero-runner-glob abort)
                                       Fail ⇒ ABORT, daemon NOT started
8.  just dev-up (build + launch + seed; log-rotate; token guards)  SHELL (200>&- preserved)
9.  provisioning verify --post-boot                              ENGINE (daemon marker .sha == $HEAD)
10. provisioning quiesce --release                               DAEMON (release hold; idempotent; missing-pass_file degraded path preserved)
```

#### Configure layer — the spawner fold (RFC §7, lands Phase 2)

Spawn = baked image + code. The spawner decomposes along the podman-move scope decision **option B
(partial)** — only the `spawner/*` configure tree moves; the daemon's *own* operational podman
calls (`reaper_redis` / `daemon_resume` / `watchdog` / `runtime_registry` / `bin/orchestrator`)
**stay in the daemon** (they are not the configure layer; a later phase may absorb them behind the
`Executor` port — option A):

- **MOVE → `provisioning-podman`:** the podman-literal code — `build_run_command`,
  `container_name`, mounts, `teardown_container`, loopback rewrites, the ra-query sidecar
  *spawn* / `podman port` / `podman rm -f`, `spawn_and_feed`, `LocalPodmanExecutor`.
- **MOVE → engine:** the substrate-neutral bits — the `Provisioner` port, `materialize_mcp_config`,
  sidecar retry / readiness policy, `prepare_startup_json`, `augment_role_with_profile`,
  `resolve_role_with_packs`.
- **DROP:** `effective_binaries`, `bootstrap_command`'s `apk`/`apt` block + `extra_bootstrap` loop
  (the `/host-binary-cache` `install` lines) — on the D10 install-path drop.
- **REWRITE → read `provisioning-model`:** every hardcoded literal.
- **REUSE (cite, do not re-home):** `Executor` / `LocalPodmanExecutor` / `RaQuerySidecarGuard`
  (owned by `spawner.md`); the sidecar's RAII Drop-kill contract is preserved (see
  `INV-provisioning-sidecar-raii-preserved`).
- **DELETE (residual dead code, post-move — RFC §11):** the
  `spawner/{provisioning, command, env, mounts, sidecar, event_loop}` module declarations once
  their contents have moved to `provisioning-podman` / the engine; the install-path fns on the D10
  drop; the binary-cache retirement set (below).

#### Topology — the Captain-invoked quiescence primitive (RFC §8, lands Phase 3)

Live topology change (rewire, add / retire a role) is a **Captain-invoked primitive, not an
agentry-owned control plane** — agentry is a runner, not a composer; topologies are data the
Captain authors, and agentry holds the primitive only (RFC §8). The mechanism is **per-project
quiescence, built by EXTENDING owned concepts — NOT by forking a new `AdmissionHold`:**

- The redeploy hold marker is owned by `briefing.md ## PendingRedeploy`; the hold *behaviour* by
  `orchestration.md ## BriefSequencer` (the pending-redeploy admission hold, a per-project
  semaphore). Both are **REUSED**.
- **`PendingTopologyApply`** is a **sibling marker** consumed by the *same* `BriefSequencer` hold
  loop — a new top-level `pub` type whose `## PendingTopologyApply` heading lands under
  **`orchestration.md`** beside the hold (NOT under `provisioning.md`); it does not generalise or
  re-home `PendingRedeploy`.
- The per-project grain **REUSES** the existing `BriefSequencer` per-project semaphore.

Captain-driven flow: the Captain authors the new topology and invokes `provisioning quiesce
--reason PendingTopologyApply --project P` → `BriefSequencer` parks P's intake and drains P's
in-flight briefs (other projects keep flowing) → the Captain applies the topology data →
`provisioning quiesce --release`. The daemon stays up; no concurrent topologies. **Namespace is
logical** (a shared substrate keyed by project; the dead `Project.default_topology` is **WIRE**d —
a `registry.md` / `briefing.md` donation, not a substrate concern). `provisioning verify` is the
hard gate on intake un-park: intake stays parked until verify passes.

#### Keep / drop / rewrite arbitrage (RFC §10)

- **KEEP in registry:** role-logic fields (name / model / system_prompt / entrypoint / mcp_servers
  / permits / tool_packs / recon_phase / precondition / verified_anchor_kinds / workspace_mount);
  all `Project` / `StandingOrders` / `TeamTopology` fields. `container_redis_url` **field stays** in
  `orchestrator-types` (role declaration); its **injection logic** moves to `provisioning-podman`.
- **MOVE → `provisioning-model` (types, P1):** `SubstrateClass`, `Mount`→`MountSpec`,
  `image`→`ImageRef`.
- **WIRE:** `Project.default_topology` (dead today) — a `registry.md` / `briefing.md` donation, in
  Phase 3 with the topology primitive.
- **DROP-after-bake:** `package_manager` / `binaries` / `extra_bootstrap` (not dead until the
  install-path drop lands, so the deletion is sequenced after the image pipeline).

#### Operational invariants

Prose contracts the Provisioning substrate must uphold — graph-specs validates
concept-to-type equivalence, not these behavioural shapes, so each is named here with where it is
enforced and when it retires.

- **INV-provisioning-no-runtime-dep:** `provisioning*` never depends on the daemon crates (§ HARD
  CONSTRAINT). [enforced-by: the provisioning dependency-direction fence in `scripts/arch-check.sh`
  — a Cargo-level grep, since cfdb models code symbols, not crate-dependency edges (RFC §11.4);
  LANDED; retire-when: never (structural)].
- **INV-provisioning-redeploy-superset:** the typed redeploy sequence (RFC §6) is a **strict
  superset** of the live `just redeploy` recipe — it preserves all five scar-tissue guards the v1
  RFC dropped: the `AGENTRY_DEPLOY_LOCK_HELD=1` lock re-entry env (#1844), the `RUSTC_WRAPPER=`
  sccache bypass, the `200>&-` fd-close (#1969), the coder-precommit per-binary presence loop
  (#2037, folded into I2 / U1), and the missing-pass_file degraded path (expressed as
  `ProvisionVerdict::Degraded`). [enforced-by: the redeploy-rewrite slice's diff review against
  the live recipe, Phase 2; retire-when: never].
- **INV-provisioning-verify-hard-gate:** `provisioning verify` ABORTS the redeploy and the daemon is
  NOT started on any `Fail` (RFC §6 step 7); intake stays parked until verify passes (§ Topology).
  Degraded is a typed pass-with-warning, never a silent success. [enforced-by: the engine's gate
  return + the daemon's abort path, Phase 1/2; retire-when: never].
- **INV-provisioning-glibc-safe-bake:** every baked binary is compiled *inside its target
  image-class*, never on the host (forward-compatible), with a post-bake `--version` smoke-fence
  inside the image (= verify-probe I2). Bake happens host-side / in a build-container at redeploy,
  **NEVER** in a coder / brief container (the #1270 no-toolchain rule). [enforced-by: the image
  pipeline + I2, Phase 2; retire-when: never].
- **INV-provisioning-sidecar-raii-preserved:** splitting the ra-query sidecar *spawn* (moves to
  `provisioning-podman`) from the `RaQuerySidecarGuard` Drop-kill (owned by `spawner.md`) MUST
  preserve the Drop-kill + the reaper label-sweep backstop + `INV-spawner-sidecar-unavailable`
  (loud `InfraBlocker`, never silent grep). [enforced-by: REUSE of the owned guard; retire-when:
  never].
- **INV-provisioning-endpoints-injected:** every check / converge endpoint is model-injected, never
  hardcoded-localhost, and the verify run is event-driven (no poll / wait / sleep). [enforced-by:
  test review + the model-injection wiring, Phase 1; retire-when: never].
- **INV-provisioning-image-pinned:** I1 fails a running image whose content digest diverges from
  the manifest's pinned `Digest`; "rebuild for security patches" is an explicit op that mints a new
  digest and **commits** it (RFC §4). A class whose produced `ImageRef.digest` is still `None` (not
  yet baked) is `Degraded`, not `Fail` — there is no pin to check against yet. [enforced-by: I1 +
  the `Baker` digest-commit, Phase 2; retire-when: never].
- **INV-provisioning-runner-glob-nonempty:** U1 treats a zero-runner glob as `Fail`, never a silent
  pass — a redeploy that staged no `*-runner` binaries MUST abort, not green (the #713 guard).
  [enforced-by: `run_u1_all`, Phase 2; retire-when: never].

#### Companion edits (land with their slice — NOT this transcript)

The RFC's mechanics force a set of edits to *other* surfaces. Each co-lands with the slice that
makes it expressible; **none is a baseline / ratchet** (RFC §11). Recorded here so the slices have
a durable index:

1. **Fence rewrite** — `arch-ban-podman-outside-spawner.cypher`: **retarget** the single existing
   `spawner.rs` / `spawner/*.rs` exemption regex to `provisioning-podman/src/` (the live fence
   already carries **one** spawner regex, not four — the "four" in RFC §11 / §7 is an inherited
   mis-count; code is ground truth); keep the daemon-op regexes (`reaper_redis` / `daemon_resume` /
   `watchdog` / `runtime_registry` / `bin/orchestrator`, plus `cli_abort`) and the `views.rs`
   UX-label exemption (option B, RFC §7); re-verify **zero** violations in the move PR; correct the
   stale "seven / eight files" comment and the stale `views.rs` line cite. Lands with the Phase-2
   spawner move. *(Structural exemption rewrite, not an allowlist.)*
2. **Doctrine** — rewrite `captain-doctrine.md ## Redeploy protocol` to the RFC §6 sequence;
   **delete** `### Binary cache refresh (post-#589)`; update the `RedeployTarget` table for image-version bumps.
   Rewrite both `CLAUDE.md` redeploy blocks and cross-reference the verify battery from the
   three-redis Terminal rule. Lands with the Phase-2 redeploy rewrite. *(The operator's private
   `~/.claude/CLAUDE.md` is flagged, not edited.)*
3. **Spec donations** — move `## SubstrateClass` / `## MountSpec` / `## ImageRef` headings into
   `specs/concepts/provisioning.md` co-landing with the P1 type relocation (delete the
   `registry.md` originals in the same PR). The `configuration.md ## SccacheConfig` correction is
   the one spec edit that lands in **this** transcript PR (it is prose-only on an existing type).
4. **Dependency-direction fence (LANDED)** — `provisioning* ↛ orchestrator-runtime / -observe /
   -fsm / -memory / -role-runtime`. Realized as a Cargo-level grep in `scripts/arch-check.sh`, NOT
   a cfdb rule: cfdb models code symbols, not crate-dependency edges (the mechanism the enforced
   `concepts/provisioning.md` settled on). The glob already guards every `provisioning*` crate,
   including those not yet cut; zero violations.

**Binary-cache retirement (sequenced — bakes land FIRST, then retire; RFC §5):** full-bake
supersedes the host binary-cache. The retirement set deletes `just refresh-binary-cache`, the
`~/.local/share/agentry/cache/binaries/` tree, and the `/host-binary-cache` mount + `install -m
0755` lines in the 5 role JSONs (archaeologist, auditor, coder, coder-doc, reviewer-mechanical),
plus `captain-doctrine.md ### Binary cache refresh (post-#589)`. Lands in Phase 2 *after* the image pipeline.

#### Execution plan (RFC §12)

**Built by `TeamCreate` / `TeamEdit`, NOT the fleet** — rebuilding the substrate the fleet runs on
*via* the fleet is circular (the coder container is itself a provisioning product); this is the
Captain-mode "agentry itself" path (RFC §12). Once the spine is green, non-circular Phase 2 / 3
folds may re-enter the normal brief path. Pipeline: RFC → spec transcript → code; specs pre-exist
the slices. Roadmap home: **cluster G** in `docs/roadmap/role-boundary-cut.md` (depends on
cluster C, conformist neighbour of D — RFC §13).

- **Phase 0 — precursors** (in `orchestrator-runtime` / `-types`, behaviour-neutral): P1, P2,
  P-Executor, P3, the back-dep inversions (below). Each a standalone green-fleet PR.
- **Phase 1 — the spine (deliverable #2):** cut `provisioning-model` + `provisioning` (engine) +
  `provisioning-podman`; `provisioning up` + `verify` + the battery; prove it **bootstraps and
  self-verifies green standalone — no daemon, no briefs**. The dependency-direction fence
  (`scripts/arch-check.sh`, already landed) guards these crates as they appear.
- **Phase 2 — fold (gated by the green spine):** migrate the spawner tree; delete the dead stubs;
  the D10 install-path drop; the image pipeline (bakes land before the binary-cache retirement);
  rewrite redeploy (§ Redeploy sequence) with the companion doctrine + fence edits.
- **Phase 3 — topology primitive:** `PendingTopologyApply` sibling marker, per-project quiesce,
  WIRE `default_topology` (§ Topology).

**Deferred** (the ports leave room without engine change): scaling, physical per-project
isolation, the `provisioning-k3s` / `provisioning-nomad` / `forge-github` drop-in adapters.

#### Phase-0 precursors (behaviour-neutral, each a standalone green-fleet PR — RFC §11, §12)

These unblock the dependency cut and carry no provisioning headings (they touch existing crates):

- **P1** — `provisioning-model` pure leaf; relocate `SubstrateClass` / `Mount`→`MountSpec` /
  `image`→`ImageRef`; add the `orchestrator-types → provisioning-model` edge. First.
- **P2** — relocate the `TraceWriter` *port* → `orchestrator-types`; engine holds
  `Box<dyn TraceWriter>`; the fused compound-write + no-`Arc<Mutex>` shape stays owned by
  `brief_state_stream.md`.
- **P-Executor** — relocate the `Executor` *trait* → `orchestrator-types`. RFC §3.5 verified
  against develop: only `orchestrator-fsm` from `RFC-engine-isolation` landed (FSM behaviour
  only); `engine-contracts` / `engine-core` / `step-impls` do **not** exist and `orchestrator-types`
  never split — so this is the move engine-isolation wanted but never executed, retargeted to the
  crate that actually exists. The `## Executor` heading stays owned by `spawner.md`; only the trait
  definition moves. `LocalPodmanExecutor` (impl) + `PodmanSpawner` + the `spawner/*` tree move to
  `provisioning-podman` in Phase 2.
- **P3** — express `BriefWorkspace` in `orchestrator-types` or thread resolved `PathBuf`s
  (`RunAgentCtx.workspace`).
- **Back-dep inversions (LANDED across the Phase-0 PRs)** — the daemon now owns the SHA-freshness
  refusal: `check_container_sha_freshness` returns the structured staleness `Reason` and the daemon
  writes the terminal FSM state, so the spawner writes no FSM state (`SpawnRefused::ShaStale` in
  RFC §11 is a Phase-2 `provisioning-podman` error-vocab sketch, not what Phase 0 landed).
  `RunAgentCtx.projector` is dropped; the `STREAMS_SET_KEY` + repo-inflight registration moved
  daemon-side and `announce_spawn` now only emits the `Spawned` trace event; `suppress_fsm_events`
  is renamed `recon_pass`; and the `workspace::root` / `workspace::for_brief` reads are threaded
  from the daemon composition root (via `BriefWorkspace::for_brief_in` + the executor's
  `workspace_root` field — the last inversion).

---

# Successor — Declarative Workloads

> **Transcript of the ratified `RFC-declarative-workloads` (RATIFIED 2026-06-17 — 4-lens
> council UNANIMOUS, re-validation CONFIRMED, 6-slice dry-run no-blocker, final re-pass no
> residual contest; §13–§16).** Same bounded context, **Provisioning** — this **EXTENDS, does
> not re-home** (RFC naming note). It **completes** the IaC RFC transcribed above: four of that
> RFC's five pieces are the foundation it builds on (FINISH / SUPERSEDE statute, `RFC-declarative-
> workloads §8`). Gate-ignored because it lives in `specs/drafts/` (`specs/dialect.md ## Drafts`);
> each S1–S5 slice promotes its own `##` heading **plus the landing `pub` type** into
> `specs/concepts/provisioning.md` in the SAME PR (`git mv` the section, set `code_landing_pr`).
> Derivation, not invention: every concept below traces to an RFC section cited inline.

**The thesis — complete IaC is GitOps** (RFC §0 / §3). The IaC RFC modelled the *durable substrate*
(redis trio, network, meili) as declarative data reconciled against declared state, but left the
*per-brief workload* (agent container + sidecar + workspace) as imperative code and bolted the
ra-query sidecar onto the substrate aggregate where a per-brief container has no home. The successor
closes that hybrid: it introduces the **`Workload`** — an orchestrator-agnostic declared unit of
co-scheduled containers sharing a network and volumes — and unifies the standing `Provisioner` and
the per-brief `Executor` into one **`WorkloadBackend`**. Substrate and per-brief unit become the
**same kind of thing**, discriminated by a declared `Workload = Service | Batch`. podman-today is the
degenerate backend that hand-rolls the reconcile loop (spawn + probe + kill) K3s / Nomad provide
natively; those land later as drop-in adapters fed the *same* `Workload`. The Captain authors
desired-state data; the backend reconciles actual → desired; the verify battery is the conformance
contract. **"Runner, not composer" = "reconciler, not author."**

#### Promotion map — the Workload family (which slice lands which heading)

The slice ladder is the IMPLEMENTABLE ladder from the dry-run hardening pass (RFC §15). New
top-level `pub` types land their `##` heading WITH the type (the no-orphan rule); fields / methods
are prose extensions that may pre-land. `S-pre` and `S0` are precursors.

| Concept (`##` heading) | Crate | Slice | Promotion note |
|---|---|---|---|
| `Workload` | provisioning-model | S1 | aggregate root; enum-per-variant `Service(ServiceSpec) \| Batch(BatchSpec)` |
| `ServiceSpec` | provisioning-model | S1 | the standing arm's spec |
| `BatchSpec` | provisioning-model | S1 | the run-to-completion arm's spec |
| `ContainerSpec` | provisioning-model | S1 | member container; monopolistic construction (the visibility fence, below) |
| `Volume` | provisioning-model | S1 | named unit-scoped volume |
| `VolumeSource` | provisioning-model | S1 | the source strategy enum |
| `ContainerProbe` | provisioning-model | S1 | declared readiness (renamed from `Probe` — homonym) |
| `WorkloadBackend` | provisioning (engine) | S2 | the universal reconcile port (prose-only, no trait fence) |
| `BatchBackend` | provisioning (engine) | S2 | the `await`/`signal` sub-trait (prose-only) |
| `ReconcileOutcome` | provisioning (engine) | S2 | what one reconcile produced; carries `NotSupported` |
| `WorkloadVerdict` | provisioning (engine) | S5 | the per-`Batch`-unit verify result (W1–W3) |
| `ProfileClass` | (promotes to **`registry.md`**) | S2 | the declared replacement for the `coder-`/`reviewer-` prefix magic |
| `AgentRole.sidecars` (field) | (prose in **`registry.md ## AgentRole`**) | S2 | NEW top-level field; prose-only (the rust reader ignores fields) — co-lands with the type it references |

`Executor`, `Forge`, `RunHandle`, `RoleSpec`, `TeamTopology`, `BriefPayload`, `CheckOutcome`,
`ProvisionVerdict`, `SidecarSpec`, `Provisioner` are **REUSED / consumed by citation** — they keep
their current owning headings and get no heading here. `Executor` stays in `orchestrator-types` (the
domain seam, P-Executor landed); its `## Executor` heading stays owned by `spawner.md`.

## Workload

The aggregate root of the declarative workload model (RFC §4) — an
orchestrator-agnostic declared unit of co-scheduled containers sharing a network and volumes. An
**enum over per-kind specs sharing a value-object kernel**, never a struct with a `kind`
discriminant: `Service(ServiceSpec)` for the standing, reconciled-to-stay-up unit, and
`Batch(BatchSpec)` for the run-to-completion unit. The enum-per-variant shape makes per-kind
invariants **structural, not reconcile-time**: a `Batch` cannot carry a restart policy and a
`Service` cannot carry completion semantics because the type that would hold them does not exist on
that arm — a `Workload` whose fields contradict its kind is *unrepresentable*. The aggregate's
identity is its `name`. Unify the *vocabulary* (both arms compose the same `ContainerSpec` /
`Volume` / `ContainerProbe` kernel), discriminate the *lifecycle* (the arm) — real orchestrators
discriminate kind natively (StatefulSet vs Job), so agentry declares it as data rather than forcing
the backend to re-infer it. A value object of the provisioning model.

## ServiceSpec

The `Service` arm's spec (RFC §4) — a standing workload, reconciled to stay up. Carries the shared
container kernel plus **stable identity, a restart policy, and a replica count**, and **no
completion semantics** (a `Service` does not "finish"). Maps to a StatefulSet / Deployment (K3s), a
`service` job (Nomad), or a restart-policy container (podman). The durable substrate declares here:
the redis trio, meili, and the network attach are `Service` workloads — the generalisation of the
IaC RFC's `SubstrateSpec` from "the substrate" to "all standing `Service` workloads as manifests"
(RFC §8, the `§15 Q2` FINISH row). A value object of the provisioning model.

## BatchSpec

The `Batch` arm's spec (RFC §4) — a run-to-completion workload. Carries the shared container kernel
plus **completion and on-failure semantics**, and **no restart policy or replica count**. A crashed
`Batch` is a **brief outcome**, not something to restart. Maps to a Job (K3s), a `batch` job
(Nomad), or a `podman run` + await (podman). The coder container together with its ra-query sidecar
is **one `Batch`** — the per-brief unit the IaC RFC left as imperative code, now declared. A value
object of the provisioning model.

## ContainerSpec

A member container of a `Workload` (RFC §4) — the shared kernel both arms compose: an `ImageRef`, a
`command`, `env` (a declared key/value or a reference resolved at render), `volume_mounts` (a
`Volume` named at a path, read-only or read-write), `ports`, `container_probes` (a list of
`ContainerProbe`), and optional `resources`. The image-free domain `RoleSpec` (the IaC RFC's R4
constraint) resolves *into* a `ContainerSpec` at render time (§ The render seam, below). The
`SidecarSpec` the IaC RFC carried on `SubstrateSpec` is superseded: a sidecar is a member
`ContainerSpec` of a `Batch`, declared in role/topology data, not a bespoke type.

**Construction is monopolistic** — the type-level half of the substitute-never-infer fence (§ The
substitute-never-infer fence, below). The only constructor is `ContainerSpec::from_declared`, fed a
*declared* container; its fields are not publicly constructible (`pub(crate)` / `pub(super)`), and
`from_declared` is exposed only from the engine's `render` module. The compiler then makes
fabricating a `ContainerSpec` from anywhere but a declared source *impossible* — the renderer can
only **substitute** declared data, never **infer** structure. This mirrors the proven in-leaf
pattern of `Digest` (private fields + a sole validating constructor; dry-run §15 model finding). A
value object of the provisioning model.

## Volume

A named, unit-scoped volume of a `Workload` (RFC §4) — members mount it **by name** at a path,
read-only or read-write. Mount-versus-clone is the **source's** concern (`VolumeSource`), not the
mounting container's: a member declares "mount the `workspace` volume at `/workspace` read-only"
without knowing whether the backend realises that as a host bind, a git-sync init-container, or a
PVC. A value object of the provisioning model.

## VolumeSource

The strategy by which a `Volume` is realised, chosen by the backend (RFC §4) — a rich enum, never a
bool or a bare path:

- **`GitClone { target_repo, sha, branch }`** — the workspace. The `(repo_url, base_branch)` tuple
  `resolve_repo_for_brief` resolves today, here lifted to **declared data**. Realised as a
  bind-of-worktree (podman) or a git-sync init-container + `emptyDir` (K3s). The `sha` SHOULD adopt
  the `CommitSha` newtype from `repo_materialization` once that type lands and is reachable from the
  `provisioning-model` leaf (RFC §10 Q6 — crate-home open). **Distinct from `repo_materialization`**
  (below): that produces a *content-addressed code snapshot* consumed by the anchor resolver / cfdb;
  `GitClone` declares the *workspace volume source* for an agent container, consumed by the coder.
  Distinct outputs, consumers, and lifecycles — not two resolvers of one concept.
- **`HostBind { host_path }`** — **podman-local only; meaningful on a single host.** Future
  multi-host backends MUST NOT be required to realise it; a `WorkloadBackend` may return
  `NotSupported` for a `HostBind` volume. Carried for Phase-1 migration continuity (RFC §8 demotes
  the IaC `brief_workspace.md` host-FS *mechanism* to this backend realisation); a later RFC moves
  it into the podman adapter's extension vocabulary when the first non-podman backend lands.
- **`Persistent { id }`** — stateful storage (the redis AOF) — maps to a PVC; **`Service`-arm
  only**.
- **`Empty`** — scratch (the `/recon` dir); the absence of a declared workspace, not a failure.

A value object of the provisioning model.

## ContainerProbe

A member container's declared readiness check (RFC §4) — `Tcp`, `Http { path }`, or `Exec`, with a
timeout and a retry count. Run **natively** by a real backend (K3s / Nomad readiness gates); the
podman backend runs agentry's own readiness loop against it. An `Http { path: /mcp }` probe is the
structural fix for **#2004** (a sidecar *up* but MCP-dead) — the unrun behavioural probe the IaC RFC
diagnosed. **Renamed from `Probe`** to avoid colliding with the provisioning engine's `*Probe`
verify-battery port family (`RedisProbe` / `NetworkProbe` / `ImageProbe` / …) — a within-context
homonym the dialect would otherwise flag. A value object of the provisioning model.

## WorkloadBackend

The universal reconcile port (RFC §5) — `reconcile(&Workload)` converges actual → desired
idempotently (for a `Service`, ensure-up; for a `Batch`, dispatch), returning a `ReconcileOutcome`.
The single port **both** the substrate-convergence caller (the `Service` path) **and** the per-brief
caller (the `Batch` path) bind to — the unification of the IaC RFC's split `Provisioner` (standing)
and `Executor` (per-brief), which were the same verb at two lifecycles. Lives **in the
`provisioning` engine** (port-in-engine, as `Provisioner` / `Baker` / the nine `*Probe` traits do),
not in `orchestrator-types`; the impl lives in `provisioning-podman`. Carries an explicit `Send +
Sync` supertrait (matching `Executor: Send + Sync`) so `Arc<dyn WorkloadBackend>` is constructible.

**Verify is NOT a method on this port** (the load-bearing council correction, C1) — folding judgment
into the mutating backend would break the observation/mutation separation the engine already
enforces (`Provisioner` mutates; the `*Probe` traits observe; the battery composes externally). The
per-`Workload` verdict is produced by the engine's verify pass (§ Verify, below), not by the
backend. Authored prose-only (no trait fence) — the coder owns the exact method surface. A port of
the provisioning engine.

## BatchBackend

The run-to-completion sub-trait (RFC §5) — `BatchBackend: WorkloadBackend` adds `await(handle)`
(yielding a `RunOutcome`) and `signal(handle, sig)`, the lifecycle a `Batch` needs and a `Service`
does not. ISP honoured: a `Service`-only caller binds `WorkloadBackend` and never sees the
Batch-only methods; the brief-execution path binds `BatchBackend`. The handle reuses
`orchestrator-types::RunHandle` (RFC §10 Q5 / §15 — resolved REUSE). A fat-pointer `Arc<dyn
BatchBackend>` is **not** auto-coercible to `Arc<dyn WorkloadBackend>` (vtables are not covariant),
so the composition root holds `Arc<ConcreteAdapter>` and coerces to each `dyn` type independently;
the single podman adapter implements both traits. Authored prose-only. A port of the provisioning
engine.

## ReconcileOutcome

What one `reconcile` produced (RFC §5) — a rich enum, never a bool, carrying at least the converged
cases and **`NotSupported`** (for a source the backend cannot realise — e.g. a `HostBind` volume on
a cluster backend). Engine-side, sitting beside `ConvergeOutcome` (the IaC substrate-reconcile
outcome); the `Workload`-era generalisation of "what did converging this unit do." A value object of
the provisioning engine.

## WorkloadVerdict

The per-`Batch`-unit verify result (RFC §7) — the aggregate of the W1–W3 checks the engine runs over
a per-brief unit, reusing `CheckOutcome` for each check. **Distinct from `ProvisionVerdict`** (the
substrate battery's R1–D1 aggregate, above): both are engine-produced and both live in Provisioning,
but `ProvisionVerdict` judges the standing `Service` substrate at boot / redeploy, while
`WorkloadVerdict` judges one per-brief `Batch` unit before its primary container starts. A
within-context distinct-from, named so it is not filed as a homonym split-brain. A value object of
the provisioning engine.

### The render seam — substitute, never infer (RFC §6)

The provisioning engine **resolves** `(role, topology, brief) → Workload::Batch` as a **pure
function** — no Redis, no I/O. The daemon composition root fetches the role / topology records from
Redis and passes them in; the engine never fetches its own inputs (else the dependency direction
inverts). All input types live in `orchestrator-types` (the shared kernel the engine legally
imports). The render **substitutes** declared data — the role's declared containers (primary plus
declared sidecars) and volumes, with brief params bound (`target_repo` / `sha` / `branch` → the
`GitClone` source; brief id → unit / container names; resolved secrets / endpoints → `env`) — and
**MUST NOT infer structure**. The two genuine inferences in today's spawn path are retired: the
`role_has_remote_mcp → add a sidecar` magic (sidecars are declared `ContainerSpec`s), and the
`coder-` / `reviewer-` profile name-prefix magic (the role declares a `ProfileClass`).
`INV-provisioning-renderer-substitutes-not-infers` is the executable form of runner-not-composer.

**Inter-step gates are deferred, not generalised** (council C5): the recon→write gate
(`recon_decision_gate`) is preserved as a `Batch`-lifecycle implementation detail **inside
`provisioning-podman`**, not promoted to a declared `Workload` field — promoting "ordered steps with
gates" to the aggregate would turn it into a workflow engine. Deferred until a second backend
requires it.

### Verify — the engine's per-`Workload` pass, W1–W3 (RFC §7)

The IaC RFC's `ProvisionCheck` battery (R1–D1) is **retained** for `Service` workloads. The
successor **extends** it with three per-`Batch`-unit checks, run as standalone engine rules
(`run_w1` / `run_w2` / `run_w3`) over probe-I/O ports — the same observation/mutation separation the
engine already uses. The backend supplies the probe I/O; the engine judges; the result is a
`WorkloadVerdict`:

- **W1 — volumes materialised.** Every `GitClone` / `Persistent` volume is populated (a `GitClone`
  resolves to the declared `sha`; an empty clone is `Fail`). **This is the boot blocker, caught
  structurally, named at the unit, before the primary container starts.** W1 must **disambiguate**
  "declares a `GitClone` but it is unpopulated" (→ `Fail`) from "declares no workspace volume" (a
  probe-only role → `Empty`, not `Fail`) (dry-run §15 verify finding).
- **W2 — member probes pass.** Each container's `ContainerProbe` succeeds; the `Http { /mcp }` probe
  closes #2004.
- **W3 — intra-unit wiring.** Members reach each other on the shared network.

W1 and W2 need **new engine probe ports** (no volume-population or readiness probe exists among the
nine substrate probes) — additive, mirroring the existing probe ports; the W2 `Http { /mcp }` runner
reuses the `reqwest` readiness already in the sidecar code as its podman-adapter impl (dry-run §15).
These probe ports and their result value objects land with S5 (each a prose-only port plus its
result type, mirroring `RedisProbe` / `RedisProbeResult`).

### Companion — `AgentRole.sidecars` (a field; promotes to `registry.md ## AgentRole`)

The declared per-brief sidecar is a **NEW top-level field on `AgentRole`** (in `orchestrator-types`),
carrying a list of `ContainerSpec` (RFC §11.7 / dry-run §15 render finding). `McpServer { url }`
cannot host it — a sidecar needs an image, mounts, a command, and probes a URL has no room for. The
field is additive and `#[serde(default)]`-safe (a role with no sidecars deserialises unchanged). It
rides the existing `orchestrator-types → provisioning-model` edge (it references `ContainerSpec`);
the council confirmed this is additive and introduces no cycle. As a **field**, it is invisible to
the rust reader, so its spec change is prose under `registry.md ## AgentRole` — it co-lands in the
S2 PR that lands `ContainerSpec`'s reachability, not a separate heading. **Distinct from the
substrate `SidecarSpec`** (which S4 deletes — see § Supersession bookkeeping): no coexistence, no
homonym.

### Companion — `ProfileClass` (a type; promotes to `registry.md`, behaviour to `profile.md`)

The declared replacement for the `coder-` / `reviewer-` **name-prefix magic** (RFC §11.3 / dry-run
§15) — a rich enum (`Coder | Reviewer | Other`, never a bool), the typed `profile_class` a role
declares so the profile-augmentation selector reads a field instead of matching a string prefix. The
field/type is **`registry.md ## AgentRole`-owned** (the type donation, plus the `profile_class`
field — additive, `#[serde(default)]`-safe); the *selection behaviour* is **`profile.md ##
ProfileRoleSection`-owned** (where the prefix match lives today). **SCOPE-PINNED:** the replacement
is **only** at the profile-augmentation selector (`augment_role_with_profile`). The same prefix
appears at two **out-of-scope** sites that a "kill the prefix magic" verb MUST NOT touch — the
`CoderStarted`-vs-`RoleStarted` FSM translator (a comment deliberately defends it: "FSM stays
role-kind-catalog-free") and the coder-only compile-blocker rework path — defended bounded concerns,
not the same magic.

### The substitute-never-infer fence (RFC §11.2)

`INV-provisioning-renderer-substitutes-not-infers` is enforced by **Rust visibility, not cfdb
data-flow.** `ContainerSpec`'s fields are `pub(crate)` / `pub(super)` and the sole constructor
`ContainerSpec::from_declared` is exposed only from the engine's `render` module; the compiler then
makes constructing a `ContainerSpec` outside that module impossible — strictly stronger than any
cfdb rule. The dry-run (§15 fences) confirmed cfdb **cannot** express this: its `:CallSite` carries
no receiver-type qualification (a ban on `::from_declared` / `::new` would catch every `::new` in
the workspace) and the `:Literal` proxy does not fit a struct (the same `:Use`-model gap
`arch-ban-connectionmanager-in-ports` documents). The established agentry companion for a
cfdb-inexpressible boundary is a **`scripts/arch-check.sh` text-grep tripwire** (the
`arch-ban-connectionmanager-in-ports` precedent), NOT a cfdb rule — it lands with the S1
`ContainerSpec` slice. **In-crate residual:** `pub(crate)` is crate-granular, so close the in-crate
boundary by defining `ContainerSpec` as a `render` submodule type with `pub(super)` fields (no rule
needed); the reviewer verifies the chosen visibility achieves the in-crate boundary, not just
out-of-crate.

### Supersession bookkeeping — what the slices delete from the IaC transcript above (RFC §8)

The successor **finishes** the IaC RFC's Image layer, `SecretSource` port, `ProvisionCheck` battery,
ports/type relocations, and the `SubstrateSpec`-as-manifest decision (all already landed or in-flight
above). It **supersedes** the model/decomposition, and the supersession lands at the implementing
slices — the IaC headings stay valid in `specs/concepts/provisioning.md` until then:

- **`## SidecarSpec` is deleted (S4).** The sidecar becomes a member `ContainerSpec` of a `Batch`.
  **Wire-break:** `SubstrateSpec` carries `#[serde(deny_unknown_fields)]`, so the committed
  `provisioning/agentry.substrate.json` `sidecar` block MUST be deleted in the SAME PR that drops
  `SidecarSpec`, together with the two model peer tests — after S3 stops reading
  `SubstrateSpec.sidecar` (council, rust-systems).
- **The three planes collapse to one reconcile model** (RFC §3.4 superseded): declare desired
  `Workload`s; the backend converges with health gates; rollout is policy data + native rolling
  update. The IaC 10-step redeploy ceremony is **the podman backend's hand-rolled rollout**, not a
  core ceremony.
- **The `Provisioner` + `Executor` split is superseded** by `WorkloadBackend` + `BatchBackend`
  (RFC §3.7); `Executor.dispatch(RoleSpec)` survives as the **domain seam** that renders +
  delegates — there is no second public dispatch path (the daemon never calls `reconcile(Workload)`
  directly for per-brief dispatch).
- **The IaC §7 spawner-fold is redirected:** instead of MOVE-the-imperative-spawn, the migration is
  **render `RoleSpec → Workload` (engine, pure) + reconcile (adapter)** — `build_run_command` /
  `maybe_spawn_sidecar` / `materialize_mcp_config` become the podman backend's *realisation* of a
  declared `Workload` (S3).
- **`brief_workspace.md`'s host-FS mechanism is demoted** to the podman backend's realisation of
  `VolumeSource::GitClone` / `HostBind`. **Partial:** `TerminationDisposition` / `GcTarget` /
  `WorkspaceEntry` are **NOT** subsumed — they stay in `brief_workspace.md` as operator-facing GC.
  `WorkspaceRef` is subsumed by `VolumeSource` via a **staged** migration: `WorkspaceRef::Local` is
  the transitional type in the podman realisation until `GitClone` is fully realised; the
  `## WorkspaceRef` heading migrates here (under `## VolumeSource`) only when the type is removed
  from `brief_workspace.md` (RFC §10 Q4 — resolved staged).

### S0 deferrals folded forward

- **The §5 diamond Cargo edit** (`provisioning/Cargo.toml` gains `orchestrator-types`) lands with
  **S2**, not S0: the engine does not import `RoleSpec` until `WorkloadBackend` / `render` exist, and
  landing the dep earlier would sit unused. The edge is acyclic — `orchestrator-types →
  provisioning-model` and `provisioning → provisioning-model` already exist, so adding `provisioning
  → orchestrator-types` is a **diamond, not a cycle** (council, rust-systems).
- **S-pre (the render precursor)** threads `(AgentRole, TeamTopology)` across the `Executor` port
  (extending `RoleSpec`, killing the `localpodman.rs` + `brief_execution_driver.rs` double-fetch) so
  `render` can be a pure function fed composition-root-assembled inputs (RFC §15 render / §16
  clean-arch). It carries no provisioning heading (it touches existing crates), like the Phase-0
  precursors above.

#### Residual open questions (RFC §10 — for the slices, not blocking the transcript)

- **Q2 `WorkloadKind::Daemon` arm** — `Service | Batch` now; add a per-node `Daemon` arm only when a
  backend requires it (the enum leaves room).
- **Q6 `CommitSha` crate home** — for `GitClone.sha` to adopt `CommitSha`, the newtype must be
  reachable from the `provisioning-model` leaf; confirm its home when `repo_materialization`'s
  S-slices land (re-validation: SHOULD → MUST once the home lands).
