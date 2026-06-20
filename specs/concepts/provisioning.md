# Provisioning

The bounded context that owns *the operational lifecycle envelope,
`redeploy → merged`, that must be provably **whole** — a deep behavioural
verify battery plus observable events over a durable execution environment —
expressed infra-agnostic (podman today; K3s / nomad tomorrow) and
forge-agnostic, as declarative data reconciled against declared state*. It
**assembles and verifies** the per-brief execution environment at bootstrap /
redeploy / spawn, *before* work runs. It owns no valuation and no running-state
repair (see *Distinct from*).

`provisioning-model` is the innermost domain-model layer of this context: pure
declarative desired-state value objects, ZERO logic, a pure leaf with ZERO
workspace-crate dependencies. The compiler-enforced crate boundary IS the
separation of concerns — nothing flows into it. `orchestrator-types` (the
shared kernel) gains one edge down to `provisioning-model`; the engine and the
podman adapter sit above. The arrow points up only: **daemon → provisioning**,
never the reverse.

#### Operational invariants

- **INV-provisioning-no-runtime-dep:** no `provisioning*` crate depends on the
  daemon crates — `orchestrator-runtime`, `orchestrator-observe`,
  `orchestrator-fsm`, `orchestrator-memory`, `agentry-role-runtime`.
  `orchestrator-types` (the shared-kernel leaf) is the one legal workspace
  dependency; the arrow points up only (daemon → provisioning). [enforced-by:
  the provisioning dependency-direction fence in `scripts/arch-check.sh` — a
  Cargo-level grep, since cfdb models code symbols, not crate-dependency edges;
  retire-when: never (structural)].

`provisioning-model` is a **separate leaf crate, NOT a second shared kernel** —
`shared_kernel.md` is scoped to `Ts` + `VersionedRef` (cross-*every*-context
primitives), whereas the provisioning desired-state types have a narrow
consumer set (the adapter + the spawner), so a new bounded context's types
default to a separate crate rather than a fold into `orchestrator-types`.

#### Distinct from

- **Distinct from the *intelligence substrate*** — that is the **Fleet
  Valuation** plane: it turns terminal `BriefOutcome` into ranked priors.
  Provisioning owns no valuation and no `BriefOutcome`; it assembles and
  verifies the execution environment. They share only the word.
- **Distinct from the *Reconciler*** (`SubstrateProbe`, a single
  container-liveness read). The Reconciler continuously repairs *running state*
  of an in-flight brief; Provisioning runs at the **other end of the
  lifecycle** — at bootstrap / redeploy / spawn, before work runs, verifying the
  environment is correctly *assembled*.

## SubstrateClass

Names which container/orchestration runtime realises workloads — `podman`
today; `docker` / `lxc` / `ssh` / `vm` reserved for future backends. Selected
at the **composition root** from declared config (`Config.substrate_class` —
`configuration.md ## Config`), never a per-role field and never defaulted: an
undeclared or unwired substrate fails loudly, and the `Executor` is chosen from
the declared value behind its port (`RFC-orchestration-substrate`;
`RFC-declarative-workloads` §5). A value object of the provisioning model.

## MountSpec

A host→container bind mount on a role, optionally read-only. Used by Claude-Max
roles to bring the `claude` binary and credentials into the container without
baking them into an image. A pure value object of the provisioning model.

## ImageRef

The pinned identity of a container image on the substrate side: a `name` plus an
optional pinned content `Digest`. A pure value object of the provisioning model.
Replaces the bare `String` that `AgentRole.image` carried — the role now
declares *which* image by name and, when pinned, *exactly which build* by
digest. "Rebuild for security patches" is an explicit op that builds, mints a
new `Digest`, and commits it; redeploy reconciles to the pinned digests.

**R4 (REUSED from `RFC-orchestration-substrate`):** `ImageRef` lives ONLY on the
substrate / `AgentRole` side. It MUST NOT appear on the domain `RoleSpec`
(image-free by construction — the backend resolves the image from `role_kind`),
covered by the existing `arch-ban-execution-tokens-outside-executor` fence
(`spawner.md`).

**Wire-compatibility invariant (load-bearing for behaviour-neutrality).**
`AgentRole.image` keeps its existing **bare-string** JSON form: an `ImageRef`
with no digest serialises to, and deserialises from, the plain image-name
string. Every `seed/roles/*.json` and every persisted role record carries
`image` as a string today, and roles are re-serialised on save — so the
round-trip MUST be lossless in both directions for the digest-absent case. The
digest is **additive**: it appears in the serialised form only when present (the
OCI `name@algorithm:hex` convention is the natural carrier; the coder owns the
exact representation). Today every role is digest-absent, so this slice is
behaviour-neutral on the wire.

## Digest

A pinned **content digest** — the content-addressed identity of an image build,
in the registry `algorithm:hex` form (`sha256:` followed by a 64-character
lowercase hex string today). A pure value object of the provisioning model:
**immutable, equality-by-value, and self-validating** — a `Digest` can only come
into being from a well-formed `algorithm:hex` string; a malformed input yields
no `Digest` (never a half-constructed one), so any `Digest` in hand is a valid
one. It exposes its algorithm and hex parts for callers that need them and
serialises back to the bare `algorithm:hex` string. The model surface stays
exactly `ImageRef` + `Digest`: the validation outcome is expressed without a
separate public error type (a malformed parse simply produces no value). Used
only as `ImageRef.digest: Option<Digest>` — `None` for the name-pinned
image-classes of today, minted and committed by the Image phase (Phase 2,
RFC §5).

## RedisRole

One of the three separate redis instances the substrate runs, as a closed enum
— never a `String`. `State` (`agentry-dev-redis`) carries durable brief state
and trace streams; `Sccache` (`agentry-sccache-redis`) is the compile cache;
`Test` (`agentry-test-redis`) is the ephemeral verifier sandbox. The three MUST
stay separate — sharing fills the state AOF and trips ENOSPC (#1268 / #1270).
This enum is the typed name of the "three SEPARATE instances" rule the R3 check
proves pairwise-distinct. A pure value object of the provisioning model.

## RedisPolicy

The per-instance operational posture of a redis instance: its `appendonly`
durability flag, an optional `maxmemory` ceiling (`4gb` for state, `8gb` for
sccache; absent for the save-nothing test instance), an optional
`maxmemory_policy` (`noeviction` for state, `allkeys-lru` for sccache; absent
for test), and a `requires_auth` flag. The R2 check reads this back via
`CONFIG GET` and compares it against the model — the policy mismatch that fills
the state AOF is exactly #1268 / #1270.

`requires_auth` is a posture flag, never the secret: a declarative manifest
committed to `provisioning/` must not embed the redis password. The password is
owned by `configuration.md ## RedisConfig` (its `url` may embed it) and injected
at bring-up; this declares only *whether* auth is required (state requires it;
the cache and test instances do not). This mirrors the secret-exclusion
`configuration.md` already follows (RedisConfig excludes `judge_api_key`, owned
by `secrets.md`). A pure value object of the provisioning model.

## RedisInstance

One redis instance's desired state: its `role` (`RedisRole`), container `name`,
optional `host_port`, `container_port`, and `policy` (`RedisPolicy`). The
`host_port` is absent for the sccache instance, which `agentry-net-up` attaches
to the network DNS-only with no host mapping (state is published on 6380, test on
6381). The connection details — URL, credentials, timeouts — are delegated to
`configuration.md ## RedisConfig`; this declares the desired *instance* shape,
not a parallel connection type. A pure value object of the provisioning model.

## NetworkSpec

The container network every spawned container joins, identified by its `name`
(`agentry-net`). Inter-container DNS is provided by the network's aardvark-dns
and verified by the N1 check; the network identity is the only stored
desired-state field. A pure value object of the provisioning model.

## MeiliManifest

The Meilisearch instance's desired state: the container `name`
(`agentry-meilisearch`), the `image` to run (an `ImageRef`, today
`getmeili/meilisearch:v1.10`), the `host_port` it is published on, and the
`container_port` it listens on. The connection URL is delegated to
`configuration.md ## MeiliConfig`; this declares the desired *instance* shape. The
`name` is the container identity the `Provisioner` reconciles — the verify side
reaches Meili by URL, but converge needs the container name. A pure value object of
the provisioning model.

## Workload

The aggregate root of the declarative workload model (RFC §4) — an
orchestrator-agnostic declared unit of co-scheduled containers sharing a network and
volumes. An **enum over per-kind specs sharing a value-object kernel**, never a struct
with a `kind` discriminant: a `Service` arm (carrying a `ServiceSpec`) for the standing,
reconciled-to-stay-up unit, and a `Batch` arm (carrying a `BatchSpec`) for the
run-to-completion unit. The enum-per-variant shape makes per-kind invariants
**structural, not reconcile-time**: a `Batch` cannot carry a restart policy and a
`Service` cannot carry completion semantics because the type that would hold them does
not exist on that arm — a `Workload` whose fields contradict its kind is
*unrepresentable*. The aggregate's identity is its `name`, which it exposes regardless of
arm. Unify the *vocabulary* (both arms compose the same `ContainerSpec` / `Volume` /
`ContainerProbe` kernel), discriminate the *lifecycle* (the arm) — real orchestrators
discriminate kind natively (StatefulSet vs Job), so agentry declares it as data rather
than forcing the backend to re-infer it. A pure value object of the provisioning model.

The two arms are **externally tagged** on the wire (a `service` object or a `batch`
object), not internally tagged: an internal `kind` tag does not compose with the
`deny_unknown_fields` the member specs carry (dry-run §15 model finding), so external
tagging is the faithful wire form.

## ServiceSpec

The `Service` arm's spec (RFC §4) — a standing workload, reconciled to stay up. Carries
the shared container kernel (a `ContainerSpec` member plus the unit-scoped `Volume`s)
plus **stable identity, a restart policy, and a replica count**, and **no completion
semantics** (a `Service` does not "finish"). The restart policy is a closed rich enum
(always / on-failure / never), never a string; it is a supporting member of this concept,
not a concept of its own. Maps to a StatefulSet / Deployment (K3s), a `service` job
(Nomad), or a restart-policy container (podman). The durable substrate declares here: the
redis trio, meili, and the network attach are `Service` workloads — the generalisation of
`SubstrateSpec` from "the substrate" to "all standing `Service` workloads as manifests"
(RFC §8). A pure value object of the provisioning model.

## BatchSpec

The `Batch` arm's spec (RFC §4, RFC-uniform-workload-members §2) — a run-to-completion
workload. Carries a **uniform list of `members`** (each a `ContainerSpec` — every entry the
same kind of thing), the name of the **`primary`** member, the unit-scoped `Volume`s, and
**completion and on-failure semantics**, and **no restart policy or replica count**. A
crashed `Batch` is a **brief outcome**, not something to restart. Both the completion mode
(all-succeed / any-succeeds) and the on-failure behaviour (fail / bounded-retry) are closed
rich enums, never strings, and are supporting members of this concept. Maps to a Job (K3s),
a `batch` job (Nomad), or a `podman run` + await (podman). The coder container together with
its ra-query member is **one `Batch`** — the per-brief unit the IaC RFC left as imperative
code, now declared. A pure value object of the provisioning model.

**Uniform members, one primary.** There is no `container` / `sidecars` split: every member
is a `ContainerSpec`, and the **only** per-member distinction is which one is the `primary` —
the member the daemon feeds the brief bundle to and reads agent events from. That
distinction is *interaction*, not realisation or type; there is no `sidecar` member-kind. The
completion / on-failure semantics describe the **primary's** exit; the non-primary members
are **co-scheduled infrastructure** (a long-running server such as ra-query that never exits
on its own), excluded from the completion judgement and **torn down when the primary
completes**. That a member is torn down on the primary's completion is a *property of not
being the primary*, not a separate member type — the one invariant the old split carried
("only the primary's exit is the brief outcome; non-primary members are torn down on its
completion") transfers intact to `members` + `primary`. This is why non-primary members live
on a `Batch` and never on a `Service`: they live and die with one brief's primary, not as a
standing workload. The members are declared in role/topology data (`registry.md ##
AgentRole`, the `members` field the render seam substitutes here), not bespoke
substrate-level types.

**`primary` validity is a domain invariant.** A `BatchSpec` whose `primary` names no member
is an invalid aggregate, caught at **construction** by a monopolistic validating constructor
(mirroring `ContainerSpec`'s `from_declared` monopoly): it returns a `BatchSpecError` when
`primary` matches no member's name, the fields are private, and the hand-written serde routes
declared JSON **through** that constructor — so the validation fires on malformed seed
deserialization and an invalid value is never representable. The render seam always succeeds
(it builds the members and sets the primary name itself).

## BatchSpecError

The domain error a `BatchSpec` construction returns when the declared aggregate is invalid
(RFC-uniform-workload-members §2). Today its sole case is a primary-not-found error — a
`primary` name matching no member — the structural enforcement of the primary-names-a-member
invariant at construction and deserialization time (the `BatchSpec` constructor's `Result`,
and the hand-written serde that routes declared JSON through it). A domain error of the
provisioning model. **Distinct from `ProvisionVerdict` / `WorkloadVerdict`**: those are
*verify outcomes* (did a running thing pass its checks); `BatchSpecError` is a *construction
error* (is this declared value even well-formed), caught before anything runs.

## ContainerSpec

A member container of a `Workload` (RFC §4) — the shared kernel both arms compose: a
unit-scoped **`name`** (the member identity a `Batch` designates its `primary` by, and the
key the backend names this member's container off `(unit, member)`), an `image` (`ImageRef`),
a `command`, `env` (declared key/value entries — each value either a literal or a
render-resolved reference), `volume_mounts` (a `Volume` named at a path, read-only or
read-write), `ports`, `container_probes` (a list of `ContainerProbe`), and an optional
`resources` request. The **render seam** — `render` in the provisioning engine —
substitutes a resolved `AgentRole` and its `Brief` into a per-brief `Workload::Batch`: the
role's own container (image, `workspace_mount`, and `passthru_env` as `From` references)
becomes the **primary** member, and the role's declared non-primary `members` become the rest
of the uniform member list; the composition-root-resolved workspace source becomes the named
`workspace` `Volume`. It substitutes declared data, never infers structure, and is **pure**
(no I/O) — the runtime env the podman backend builds (loopback-rewritten redis / meili URLs,
brief context, sccache / TLS / recon flags), the entrypoint-script delivery, and the
git-clone resolution are the backend's **realisation** of the declared `Workload`, not
render's concern. Every member is just a member `ContainerSpec`; there is no `sidecar`
member-kind — a non-primary member is one declared in role/topology data, realised through
the same uniform path as the primary. Its environment entries, volume mounts, and resource
request are supporting members of this concept, not concepts of their own.

**Construction is monopolistic** — the type-level half of the substitute-never-infer
fence (`INV-provisioning-renderer-substitutes-not-infers`). It is realised by the
**`Digest`-precedent in this model leaf**, compiler-enforced: the type's fields are
**private** and its **sole** constructor — `from_declared`, fed a declared container —
is the only way to build one, with no field-by-field public construction and no second
public constructor; the hand-written serde round-trips the declared JSON form **through**
that constructor, exactly as `Digest`'s serde routes through its `parse`. The compiler
then makes fabricating a `ContainerSpec` from anywhere but a declared source *impossible*
— strictly stronger than `pub(crate)` visibility, closing **both** in-crate and
out-of-crate construction, so no separate cfdb rule is needed. The renderer (a later
slice) only **substitutes** declared data into this constructor; it never **infers**
structure, and it does not own the constructor. A pure value object of the provisioning
model.

## Volume

A named, unit-scoped volume of a `Workload` (RFC §4) — members mount it **by name** at a
path, read-only or read-write. Mount-versus-clone is the **source's** concern
(`VolumeSource`), not the mounting container's: a member declares "mount the `workspace`
volume at `/workspace` read-only" without knowing whether the backend realises that as a
host bind, a git-sync init-container, or a PVC. A pure value object of the provisioning
model.

## VolumeSource

The strategy by which a `Volume` is realised, chosen by the backend (RFC §4) — a rich
enum, never a bool or a bare path:

- A **git-clone** source — `target_repo`, `sha`, `branch` — for the workspace. The
  `(repo_url, base_branch)` tuple `resolve_repo_for_brief` resolves today, here lifted to
  **declared data**. Realised as a bind-of-worktree (podman) or a git-sync init-container
  + scratch dir (K3s). The `sha` SHOULD adopt the `CommitSha` newtype from
  `repo_materialization` once that type lands and is reachable from the
  `provisioning-model` leaf (RFC §10 Q6 — crate-home open). **Distinct from
  `repo_materialization`**: that produces a *content-addressed code snapshot* consumed by
  the anchor resolver / cfdb; this source declares the *workspace volume source* for an
  agent container, consumed by the coder. Distinct outputs, consumers, and lifecycles —
  not two resolvers of one concept.
- A **host-bind** source — a `host_path` — **podman-local only; meaningful on a single
  host.** Future multi-host backends MUST NOT be required to realise it; a backend may
  report it as not-supported. Carried for Phase-1 migration continuity (RFC §8 demotes the
  IaC `brief_workspace.md` host-FS *mechanism* to this backend realisation); a later RFC
  moves it into the podman adapter's extension vocabulary when the first non-podman
  backend lands.
- A **persistent** source — an `id` — stateful storage (the redis AOF) — maps to a PVC;
  **`Service`-arm only**.
- An **empty** source — scratch (the `/recon` dir); the absence of a declared workspace,
  not a failure.

A pure value object of the provisioning model.

## ContainerProbe

A member container's declared readiness check (RFC §4) — a TCP probe, an HTTP probe (with
a `path`), or an exec probe, each carrying a timeout and a retry count. Run **natively**
by a real backend (K3s / Nomad readiness gates); the podman backend runs agentry's own
readiness loop against it. An HTTP probe against the MCP path is the structural fix for
**#2004** (a sidecar *up* but MCP-dead) — the unrun behavioural probe the IaC RFC
diagnosed. **Renamed from `Probe`** to avoid colliding with the provisioning engine's
`*Probe` verify-battery port family (`RedisProbe` / `NetworkProbe` / `ImageProbe` / …) —
a within-context homonym the dialect would otherwise flag. A rich enum over the probe
kind, never a bool or a stringly-typed kind. A pure value object of the provisioning
model.

## SccacheSpec

The sccache compile-cache's desired state: whether it is `enabled`, the
`key_prefix` its redis keys are namespaced under (`agentry`), and the
`redis_instance` it stores into — a `RedisRole`, namely `Sccache`, the typed
pointer to the dedicated `agentry-sccache-redis`. Delegates to
`configuration.md ## SccacheConfig` (an empty struct today — sccache is wired by
convention); this declares the desired state, not a parallel config type. A pure
value object of the provisioning model.

## SubstrateSpec

The aggregate root of the provisioning model: the whole desired substrate as one
declarative value, composing the leaf value objects — the `network`
(`NetworkSpec`), the redis trio (`redis`, a list of `RedisInstance`, one per
`RedisRole`), the `redis_image` they all run (one `ImageRef` for the trio — they
differ in policy, not binary — `docker.io/library/redis:7-alpine`), `meili`
(`MeiliManifest`), and `sccache` (`SccacheSpec`).
Pure data, zero logic; the committed `provisioning/` manifest files (matching
`seed/*.json`) are its serialised form.

The redis trio is a list, not three named fields, by design: "exactly three, one
per role, pairwise-distinct" is the invariant the R3 verify check enforces
behaviourally — the model declares freely, the verify battery checks. The image
set (`images`, a list of `ImageManifest`) composes the declared image-classes and
lands as an additive field with that type (RFC §4). It defaults to empty — the
per-image-class taxonomy and the bake logic that consumes it are deferred (RFC
§15.3) — so the aggregate still brings up and verifies the running substrate and
is meaningful with no image declared.

## ImageManifest

One baked image-class's declarative recipe (RFC §4 / §5) — a value object of the
provisioning model: the `base` image it builds *from* (an `ImageRef`, debian-slim
today), the `package_manager` (the provisioning-owned `PackageManager`) used to
install its `packages` (a list of OS package names), the `bootstrap_commands`
(a list) run during the bake, the image it `produces`, and the `smoke_tools` the
I2 fence runs inside it. It replaces the dropped spawn-time `binaries` /
`extra_bootstrap` / `package_manager`: spawn-time package installation is
eliminated (RFC §5), so a spawn brings up a baked image and customises with code
only, while the Image phase bakes a small set of pinned image-classes with tools
embedded (debian-slim now, hardened later by digest swap).

`produces` is the image's own identity — an `ImageRef` carrying the `name` roles
reference and, once baked, the pinned content `Digest` the bake mints and commits
(RFC §4). It is the target the I1 verify check inspects and pins: a running image
whose digest diverges from this pin is a `Fail`, while a class still digest-absent
(not yet baked) is `Degraded`, not `Fail`. (`base` is what the class builds
*from*; `produces` is what the bake builds.)

`smoke_tools` is the representative set of embedded binaries whose
`tool --version` the I2 smoke-fence runs *inside* the produced image to prove they
link against its libc (the glibc trap, RFC §5) — a subset of the baked binaries,
not necessarily every package; an empty list declares no smoke check for the
class.

An optional `builder` (a `## BuilderRecipe`) makes the bake **multi-stage**: when
present, the `agent` slim class (debian-slim, no toolchain) embeds Rust binaries
(`cfdb` / `graph-specs`) compiled in a separate builder stage and copied into the
runtime, rather than installed at spawn. An absent `builder` bakes single-stage —
for a class with no compiled binaries to embed (every committed class today
carries a `builder`, each embedding gitea-sourced Rust binaries).

The committed `SubstrateSpec.images` declares the **three production image-classes**
(over two base images — `debian:trixie-slim` and `rust:1.96`), realised from their
declaration by `provisioning up` (RFC §6 step 6) — built in-image, glibc-safe, on a
clean machine, with no `/host-binary-cache` recycling:

- **`localhost/agentry-agent`** (`debian:trixie-slim` + apt `git` / `curl` /
  `ca-certificates`) embeds `cfdb` + `graph-specs`, compiled in a multi-stage
  `rust:1.96` `builder` and copied into the slim runtime — for the Claude-Max +
  cheap-model roles (the `coder` family). The per-role `claude` CLI, host tools,
  and the role-runner binary stay mounted, never baked.
- **`localhost/agentry-toolchain`** (`rust:1.96`) embeds the same `cfdb` +
  `graph-specs` (the same `builder`) plus `sccache` + `cargo-machete` and the
  `rustfmt` / `clippy` components — for the compile-capable roles
  (`reviewer-mechanical`, `auditor`, `archaeologist`).
- **`localhost/agentry-ra-query`** (`rust:1.96`) embeds `ra-query`, compiled in
  the same multi-stage `builder` from its pinned gitea source with no spawn-time
  install — the per-brief semantic-index member the toolchain-free coder reaches
  over `agentry-net` (a declared `Batch` member per `RFC-declarative-workloads`
  §4, superseding the bespoke sidecar of `RFC-ra-query-sidecar-semantic-index`).

All three retire the `/host-binary-cache` mount the Image layer (RFC §5) eliminates. The
draft-time derivation is in `specs/drafts/provisioning.md ## Image phase`.

## BuilderRecipe

The builder-stage recipe of a multi-stage image bake (RFC §5) — a value object of
the provisioning model, the optional `builder` of an `## ImageManifest`. It
carries the builder-stage `image` (a toolchain `ImageRef`, e.g. `rust:1.96`, that
the embedded binaries compile inside — debian-based and forward-glibc-compatible
to the runtime `base`, so a binary built there links in the runtime), the `steps`
(the builder-stage `RUN` build commands — e.g. a pinned `cargo install --git`
per tool), and the `artifacts` (the builder-stage paths the runtime stage copies
out via `COPY --from=build` — the produced binaries, never the toolchain).

The `steps` fetch their private gitea source **in-image** — each a pinned `cargo
install --git https://oauth2:${GITEA_TOKEN}@<gitea>/<repo>.git --rev <pin> --root
/usr/local --locked <pkg>`, reusing the `ra-query-binary` doctrine
(`justfile:33-71`, RFC §5). The `## PodmanBaker` adapter enables the git-CLI fetch
(`CARGO_NET_GIT_FETCH_WITH_CLI`, and `http.sslVerify false` for the self-signed lab
cert, scoped to the throwaway builder stage) and supplies `GITEA_TOKEN` as a
**BuildKit build-secret** mounted on each compile `RUN` (`--mount=type=secret`),
sourced from the host environment at bake time. The token authenticates the clone
yet **never enters an image layer, `podman inspect`, or the build cache** (RFC §5 /
§6.1's argv-secret prohibition, extended to bake layers). There is **no host-side
clone**: the bake is reproducible from a clean machine, which is what retires the
host binary-cache (RFC §5) — a host-staged build context would re-create the very
host-checkout dependency the Image layer exists to eliminate. `BuilderRecipe`
therefore carries the *recipe* — the `cargo install --git` command referencing
`${GITEA_TOKEN}` symbolically — never a credential value. The glibc-safety
guarantee is the compile happening inside the target image-class, and the post-bake
`## ImageProbe` I2 smoke-fence on the *produced* image is the proof the copied
binary links.

**Distinct from `## ImageManifest`:** the manifest is the whole class recipe
(base, packages, produced identity, smoke set); `BuilderRecipe` is only the
optional builder-stage sub-recipe one class may carry. **Distinct from the
`SecretSource` port (`provisioning.md` / RFC §6.1):** that resolves the one
*substrate-creation* secret (the redis auth password) consumed *inside*
`provisioning up`; the bake's `GITEA_TOKEN` is a *bake-time* build-secret the
composition root supplies to `podman build`. Both obey §6.1 — the secret is never a
value in the committed manifest — but they are different secrets, supplied at
different lifecycle points by different callers, so `BuilderRecipe` references the
token symbolically and holds no credential.

## PackageManager

*`provisioning-model` (RFC §4, §5). Lands Phase 2 (image pipeline); **donated** from
`registry.md ## PackageManager`.* The package-manager flavour a bake step invokes to install an
image-class's `packages` — `Apk` (Alpine) or `Apt` (Debian/Ubuntu). A closed set, so a rich enum,
never a `String` (dialect). Today it lives in `orchestrator-types` and `registry.md` owns it as the
**spawn-time** selector for a role's `binaries`; RFC §5 **eliminates spawn-time package
installation**, so its surviving meaning is **bake-time** (the selector `ImageManifest` carries) and
its owning context becomes Provisioning. It donates to the `provisioning-model` leaf — the same
`Mount`→`MountSpec` donation precedent — so `ImageManifest` can reach it without
inverting the dependency arrow (`orchestrator-types → provisioning-model`, the edge P1 already added
for `ImageRef`). **Transitional:** until the install-path drop retires spawn-time install (RFC §4
"DROP-after-bake" / §11), `AgentRole` still references the donated enum *from the leaf* — one type,
two consumers, the spawn-time one on its way out. The `## PackageManager` heading `git mv`s from
`registry.md` to `provisioning.md` in the donating slice (a second heading for one type is a gate
violation); the registry prose is deleted there, not duplicated.

## CheckOutcome

The outcome of a single provisioning check — and, in aggregate, of a whole
verify run. A rich enum, never a `bool`: `Pass` is a clean success; `Fail`
carries what was `expected` against what was `actual`; `Degraded` carries the
`reason` a check could not run cleanly yet did not hard-fail (e.g. a redis
`NOAUTH`). Named `CheckOutcome` to avoid the taken `ProbeOutcome`
(`intake_validation.md`). A value object of the provisioning engine.

## RedisProbeResult

What a redis round-trip (SET / GET / DEL of a sentinel key) observed against one
instance — the R1 check's observation: `RoundTripped` (the cycle completed and
the value matched), `AuthRequired` (the server demanded auth the probe could not
satisfy — `NOAUTH` — no secret supplied), `AuthRejected` (the probe authenticated
with the resolved secret and the server **rejected** it — `WRONGPASS`; it carries
the server's cause, never the secret), or `Unreachable` (the round-trip could not
complete — connect refused, timeout, or value mismatch; it carries the cause). A
value object of the provisioning engine.

It is the observation, kept distinct from the verdict: `classify()` maps it to a
`CheckOutcome` — `RoundTripped` → `Pass`, `AuthRequired` → `Degraded` (per R1's
`NOAUTH → Degraded`), `AuthRejected` → `Fail` naming **create/connect password
divergence** as the candidate cause (the password `up` created the instance with
differs from the one verify resolved — RFC §6.1's auth-aware R1), and
`Unreachable` → `Fail`. Separating the I/O observation (produced by the adapter)
from the verdict mapping (the engine's R1 rule) keeps the rule a pure function,
testable without a redis. The `RedisProbe` port that yields it and the redis
adapter that implements that port land with the running check.

## RedisConfigResult

What a `CONFIG GET` read of a redis instance's runtime policy observed — the R2
check's observation: `Observed` (the three policy keys were read: the `appendonly`
durability flag, the `maxmemory` byte ceiling, and the `maxmemory_policy`),
`AuthRequired` (the server demanded auth the probe could not satisfy — `NOAUTH`),
or `Unreachable` (the config could not be read; it carries the cause). A value
object of the provisioning engine.

It is the observation, kept distinct from the verdict: `evaluate(declared)`
compares it against the declared `RedisPolicy` and yields a `CheckOutcome` —
`Observed` matching the model on all three policy fields → `Pass`, any field
diverging → `Fail` naming the model-vs-runtime mismatch, `AuthRequired` →
`Degraded`, `Unreachable` → `Fail`. The declared human `maxmemory` form (`4gb`) is
normalized to bytes before comparison against the runtime byte count; an absent
declared `maxmemory` / `maxmemory_policy` expects the redis defaults (`0` /
`noeviction`). The `requires_auth` posture is not read here — auth liveness is
R1's concern, and `CONFIG GET requirepass` would surface the secret. This is the
#1268 / #1270 ENOSPC guard made executable: exactly the check that catches a state
instance silently running `appendonly no`, or a cache instance without
`allkeys-lru`. Separating the I/O observation (the adapter's `CONFIG GET`) from the
comparison (the engine's R2 rule) keeps the rule a pure function, testable without
a redis. The `RedisProbe` read-policy method that yields it and the adapter that
implements it land with the running check (the next slice).

## CrossWriteResult

What a cross-instance write probe observed — the R3 isolation check's
observation. A unique sentinel written to one instance is then looked for in a
second: `Isolated` (the sentinel was absent from the second instance — the two
are separate stores), `Leaked` (the sentinel appeared in the second instance —
they share a store, exactly the #1268 / #1270 sharing), `AuthRequired` (a server
demanded auth — `NOAUTH`), or `Unreachable` (the probe could not complete; it
carries the cause). A value object of the provisioning engine.

It is the observation, kept distinct from the verdict: `classify()` maps it to a
`CheckOutcome` — `Isolated` → `Pass`, `Leaked` → `Fail`, `AuthRequired` →
`Degraded`, `Unreachable` → `Fail`. This is the behavioural half of R3, the
executable form of the "three SEPARATE instances" rule (CLAUDE.md ## Terminal
rules): it proves at runtime that a write to one redis does not surface in
another. R3's other half is a pure model check, `run_r3_distinct` (a function —
no heading of its own), which confirms the trio is pairwise-distinct (distinct
roles, names, and published ports) before any I/O — catching a malformed manifest
that declares two instances as one. The `cross_write` port method that yields this
observation, the `run_r3` single-pair runner, and the adapter that performs the
write / read / cleanup land with the running check; `run_r3_trio` applies it to
the unordered pairs of the trio.

## RedisProbe

The verify battery's redis I/O boundary — the async port the redis checks reach
an instance through. `round_trip(endpoint)` performs a SET / GET / DEL of a
sentinel key against the model-injected `endpoint` and reports a
`RedisProbeResult`; the `run_r1` runner calls it then `RedisProbeResult::classify()`,
labelling the verdict `R1`. `read_policy(endpoint)` reads the instance's runtime
policy (`CONFIG GET appendonly / maxmemory / maxmemory-policy`) and reports a
`RedisConfigResult`; the `run_r2` runner calls it then
`RedisConfigResult::evaluate(declared)`, labelling the verdict `R2`.
`cross_write(writer_endpoint, reader_endpoint)` writes a unique sentinel to one
instance and looks for it in a second, reporting a `CrossWriteResult`; the
`run_r3` runner calls it then `CrossWriteResult::classify()`, labelling the
verdict `R3`. The engine owns all three rules; the I/O is the adapter's. Distinct
from the `Provisioner` port (which converges the substrate toward a
`SubstrateSpec`): this only observes. Endpoints are model-injected, never
hardcoded-localhost; the probes are event-driven (no poll / sleep). A port of the
provisioning engine.

## RedisRoundTripProbe

The local-podman-substrate implementation of `RedisProbe`: it opens a redis
client to the endpoint, runs the SET / GET / DEL sentinel cycle, and maps what it
saw — a clean cycle whose value matched is `RoundTripped`; a `NOAUTH` server error
(no secret supplied) is `AuthRequired`; a `WRONGPASS` server error (the supplied
secret was rejected) is `AuthRejected` — R1 is auth-aware (RFC §6.1), so a rejected
secret is a create/connect divergence, distinct from an unsatisfiable `NOAUTH`; any
connect / timeout / value mismatch is `Unreachable`. The endpoint may embed the
auth secret, so it is never echoed into a detail. It also implements `read_policy`
for R2: a
`CONFIG GET appendonly / maxmemory / maxmemory-policy` parsed into a
`RedisConfigResult::Observed`; the same `NOAUTH` / `WRONGPASS` server error is
`AuthRequired` (the predicate is shared with `round_trip`'s mapping); a connect
error or an incomplete reply is `Unreachable`. It is the first member of
`provisioning-podman`, the local-substrate adapter (Phase 2 folds the spawner tree
into the same crate), and carries no daemon-crate dependency (the
dependency-direction fence) — it depends only on the `provisioning` engine,
`provisioning-model`, and `redis`.

The adapter also runs each redis check **across the trio** (`run_r1_trio` /
`run_r2_trio`): for each `RedisInstance` it derives the host-published endpoint
(`redis://127.0.0.1:{host_port}`, since each instance is bound to loopback) and
runs the check, labelling each `R1:{role}` / `R2:{role}` and aggregating them into
a `ProvisionVerdict`. For R1, a `requires_auth` instance is round-tripped against
an **authenticated** endpoint: the resolved secret is percent-encoded into the URL
via `url::Url::set_password`, byte-identical to the daemon's connect-side
`Config::load` construction — so a clean round-trip proves the create-side conf and
the connect-side URL agree, and a `WRONGPASS` is the create/connect divergence
(`AuthRejected` → `Fail`). R2 does not authenticate (it `Degraded`s on the auth'd
instance's `NOAUTH`, unchanged). R2's trio run compares each instance's observed
policy against its declared `policy` via `evaluate`. The DNS-only sccache instance
(`host_port: None`) is `Degraded`, not `Fail` — host-side verify cannot reach a
network-only instance, and that is not the instance's fault; a container-side
probe is deferred. Endpoint derivation (host-reachability) is the adapter's; the
engine keeps owning the per-check rule and the verdict type.

It also implements `cross_write` for R3: it writes a per-call-unique sentinel key
to the writer endpoint, reads it back from the reader endpoint (`Leaked` if
present — a shared store; `Isolated` if absent), and best-effort deletes the
sentinel from the writer; a `NOAUTH` / `WRONGPASS` error is `AuthRequired`, any
connect error is `Unreachable`. The trio form `run_r3_trio` iterates the unordered
pairs of the trio: each pair of host-reachable instances is cross-written and
classified, labelled `R3:{role}-{role}`; a pair touching the DNS-only sccache
instance is `Degraded`.

## DnsResolution

What an inter-container DNS probe observed — the N1 check's observation:
`Resolved` (the target container name resolved on the network, to an `address`),
`Unresolved` (the name did not resolve — aardvark-dns down or the target absent),
or `NetworkMissing` (the container network itself does not exist; it carries the
cause). A value object of the provisioning engine.

It is the observation, kept distinct from the verdict: `classify()` maps it to a
`CheckOutcome` — `Resolved` → `Pass`, `Unresolved` → `Fail`, `NetworkMissing` →
`Fail`. This is the executable form of "inter-container DNS works" (the N1 check,
foreshadowed by `## NetworkSpec`): it proves a container can resolve another by
name on `agentry-net`, catching aardvark-dns down or the network missing. The
`NetworkProbe` port that yields it and the adapter that performs the resolution
land with the running check.

## NetworkProbe

The verify battery's container-network I/O boundary — the async port the N1 check
resolves a container name through. `resolve(network, target)` attempts to resolve
`target` (a container name) on `network` from an ephemeral container attached to
it, reporting a `DnsResolution`; the `run_n1` runner calls it then
`DnsResolution::classify()`, labelling the verdict `N1`. The engine owns the
rule; the I/O is the adapter's. Distinct from the `RedisProbe` port (which
observes a redis instance over TCP): this observes name resolution on a container
network. Network and target are model-injected, never hardcoded. A port of the
provisioning engine.

## PodmanNetworkProbe

The local-podman-substrate implementation of `NetworkProbe`: it first checks the
network exists (`podman network exists`), then runs an ephemeral container on it
(`podman run --rm --network <network> <image> getent hosts <target>`) and maps
what it saw — a zero exit carrying a resolved address is `Resolved`; a non-zero
`getent` exit is `Unresolved`; an absent network is `NetworkMissing`. The probe
`image` is injected (any image carrying `getent` reachable on the network — the
substrate's redis image serves); `getent hosts` is used rather than busybox
`nslookup`, which does not resolve against aardvark-dns. A member of
`provisioning-podman`, it carries no daemon-crate dependency (the
dependency-direction fence) — it depends only on the `provisioning` engine and
`tokio` (async process spawning).

## MeiliHealth

What a meili `/health` probe observed — the M1 check's observation: `Available`
(the endpoint reported the search substrate is up), `Unavailable` (reached but not
healthy — a non-success status or an unexpected body; it carries the detail), or
`Unreachable` (the endpoint could not be reached; it carries the cause). A value
object of the provisioning engine.

It is the observation, kept distinct from the verdict: `classify()` maps it to a
`CheckOutcome` — `Available` → `Pass`, `Unavailable` → `Fail`, `Unreachable` →
`Fail`. This is the executable form of "the search substrate is up" (the M1 check,
RFC §9): it proves the meili instance answers its health endpoint, catching the
search substrate being down. The `MeiliProbe` port that yields it and the adapter
that performs the `GET /health` land with the running check.

## MeiliProbe

The verify battery's meili I/O boundary — the async port the M1 check reaches
meili through. `health(url)` performs a `GET {url}/health` against the
model-injected `url` and reports a `MeiliHealth`; the `run_m1` runner calls it
then `MeiliHealth::classify()`, labelling the verdict `M1`. The engine owns the
rule; the I/O is the adapter's. Distinct from the `RedisProbe` and `NetworkProbe`
ports (redis TCP / container-network DNS): this observes an HTTP health endpoint. The
`url` is delegated to `configuration.md ## MeiliConfig` (`cfg.meili.url`) and
model-injected, never hardcoded. A port of the provisioning engine.

## HttpMeiliProbe

The implementation of `MeiliProbe`: a `reqwest` client issues `GET {url}/health`
with a bounded timeout and maps what it saw — a success status whose body reports
availability is `Available`; a non-success status or an unexpected body is
`Unavailable`; a transport / connect error is `Unreachable`. A member of
`provisioning-podman`, it carries no daemon-crate dependency (the
dependency-direction fence) — it depends only on the `provisioning` engine and
`reqwest` (the workspace HTTP client). The `url` carries no hardcoded literal (it
is injected), so the hardcoded-url fence is honoured.

## RunnerProvenanceResult

What a role-runner binary's `--version` read observed — the U1 check's
observation: `Observed` (the `--version` line parsed; it carries the runner's
embedded git `sha`) or `Unreadable` (the exec failed, returned empty / non-zero,
or did not parse as build provenance; it carries the cause). A value object of
the provisioning engine.

It is the observation, kept distinct from the verdict: `evaluate(basis)` compares
the observed `sha` against the injected deploy `basis` (`$HEAD`) and yields a
`CheckOutcome` — an equal SHA → `Pass`, a differing SHA → `Fail` naming
basis-vs-runner (the container-SHA staleness caught at *provision*, before the
daemon launches, not at spawn), `Unreadable` → `Fail`. Separating the I/O
observation (the adapter's exec + parse) from the comparison (the engine's U1
rule) keeps the rule a pure function, testable without a runner binary. The
`RunnerProbe` port that yields it and the `HostRunnerProbe` adapter that performs
the exec land with the running check.

## RunnerProbe

The verify battery's role-runner I/O boundary — the async port the U1 check reads
a runner binary's embedded build provenance through. `provenance(runner)` executes
`<runner> --version` and reports a `RunnerProvenanceResult`; the `run_u1` runner
calls it then `RunnerProvenanceResult::evaluate(basis)`, labelling the verdict
`U1`. The engine owns the rule; the I/O is the adapter's. It reads the
`{ sha, built_at, version }` contract a runner emits on `--version` —
`BuildProvenance`, owned in `orchestrator-types` (the one legal workspace
dependency), so U1 needs no relocation precursor: the daemon's spawn-time
`check_container_sha_freshness` and the engine's provision-time U1 consume the
same shared type. Distinct from the `RedisProbe` / `NetworkProbe` / `MeiliProbe`
ports (redis TCP / container-network DNS / meili HTTP): this observes a host-side
runner binary's `--version`. The runner path and the basis are model-injected,
never hardcoded. A port of the provisioning engine.

## HostRunnerProbe

The host-side implementation of `RunnerProbe`: it execs `<runner> --version`,
parses the single JSON line into `orchestrator-types`' `BuildProvenance`, and
reports the embedded SHA as a `RunnerProvenanceResult::Observed`; a non-zero /
empty / unparseable `--version` is `Unreadable`. A member of `provisioning-podman`,
it carries no daemon-crate dependency (the dependency-direction fence) — it
depends only on the `provisioning` engine, `orchestrator-types` (for
`BuildProvenance`), `serde_json`, and `tokio` (async process spawning).

The adapter also runs U1 **across the deployed runner glob** (`run_u1_all`): it
enumerates the `*-runner` binaries in a model-injected directory, probes each, and
labels each check `U1:{binary-name}` (sorted, for a deterministic verdict order).
The **#713 guard**: an empty glob — the directory absent / unreadable, or holding
no `*-runner` binary — is a single `U1` `Fail` check, never a silent pass: a
redeploy that staged zero runners must abort, not green. The engine keeps owning
the per-runner rule (`run_u1` / `evaluate`); the adapter owns the exec, the parse,
and the glob enumeration.

## LockProbeResult

What probing the daemon's single-instance lock observed — the D1 check's
observation: `Free` (the exclusive lock was acquired and released at once, so no
daemon holds it — the pre-launch coast is clear), `Held` (the lock was contended;
a daemon already holds it, carrying its PID when the lock file was readable), or
`Unreadable` (the lock path could not be probed — an I/O error other than an
absent lock; it carries the cause). A value object of the provisioning engine.

It is the observation, kept distinct from the verdict: `classify()` maps it to a
`CheckOutcome` — `Free` → `Pass`, `Held` → `Fail` naming the holder (the #1866
double-daemon guard, caught at provision before a second daemon launches),
`Unreadable` → `Fail`. Separating the I/O observation (the adapter's flock) from
the mapping (the engine's D1 rule) keeps the rule a pure function, testable
without a real lock. The `LockProbe` port that yields it and the `HostLockProbe`
adapter that performs the flock land with the running check.

## LockProbe

The verify battery's instance-lock I/O boundary — the async port the D1 check
probes the daemon's single-instance lock through. `try_acquire(state_dir)`
attempts the daemon's own exclusive lock in the model-injected state directory,
releasing it immediately, and reports a `LockProbeResult`; the `run_d1_lock`
runner calls it then `LockProbeResult::classify()`, labelling the verdict `D1`.
The engine owns the rule; the I/O is the adapter's.

Distinct from `orchestration.md`'s `InstanceLock` — the daemon's RAII guard that
*holds* the lock for process lifetime (`INV-orchestration-single-daemon-instance`,
the #1866 guard). This is a transient *acquirability* probe at the other end of
the lifecycle: it conforms to the same lock-file convention (the daemon's lock
filename under the state dir) without holding it, and — the dependency-direction
fence — cannot import the daemon's guard, so it re-implements the acquire (the
same pattern by which `FileSource` re-implements `orchestrator-infra`'s 0600
refusal rather than depending on it). The `state_dir` is model-injected, never
hardcoded. A port of the provisioning engine.

## HostLockProbe

The host-side implementation of `LockProbe`: it opens the lock file the daemon
flocks (`<state_dir>/orchestratord.lock`) read-only and attempts a non-blocking
exclusive `flock`, releasing at once on success. A clean acquire → `Free`; a
would-block → `Held`, reading the holder PID the daemon stamps into the lock file
(best effort); an absent lock file → `Free`; any other I/O error → `Unreadable`.
Non-destructive — the read-only open never truncates the daemon's stamped PID.

A member of `provisioning-podman`, it carries no daemon-crate dependency (the
dependency-direction fence) — it depends only on the `provisioning` engine, `fs2`
(the same `flock` wrapper the daemon's `InstanceLock` uses), and `std`. Like the
U1 runner-SHA check, D1 is deploy-context, not `SubstrateSpec`-context: it is not
part of `run_battery` (which verifies a declared substrate); the redeploy path
composes it at the pre-launch gate (the daemon-not-yet-started step), where a
held lock aborts rather than launching a second daemon over a running one.

## MarkerProbeResult

What reading the running daemon's build-provenance marker observed — the D1
post-boot half's observation: `Observed` (the marker parsed; it carries the
daemon's embedded git `sha`), `Absent` (no marker at the key — the daemon never
wrote one, so it is not up or not at this basis), or `Unreadable` (the read
failed or did not parse as build provenance; it carries the cause). A value
object of the provisioning engine.

It is the observation, kept distinct from the verdict: `evaluate(basis)` compares
the observed `sha` against the injected deploy `basis` (`$HEAD`) and yields a
`CheckOutcome` — an equal SHA → `Pass`, a differing SHA → `Fail` naming
basis-vs-daemon (the running daemon is not the build the redeploy staged),
`Absent` → `Fail`, `Unreadable` → `Fail`. Separating the I/O observation (the
adapter's redis read) from the comparison (the engine's D1 rule) keeps the rule a
pure function, testable without a real marker. The `MarkerProbe` port that yields
it and the `RedisMarkerProbe` adapter that performs the read land with the
running check.

## MarkerProbe

The verify battery's daemon-marker I/O boundary — the async port the D1 post-boot
half reads the running daemon's build-provenance marker through.
`marker(endpoint)` reads the marker from the model-injected redis endpoint and
reports a `MarkerProbeResult`; the `run_d1_marker` runner calls it then
`MarkerProbeResult::evaluate(basis)`, labelling the verdict `D1`. The engine owns
the rule; the I/O is the adapter's. It reads the same `{ sha, built_at, version }`
`BuildProvenance` the daemon writes — `orchestrator-types`' shared type at the
shared `MARKER_KEY` — so D1 needs no relocation precursor: the daemon's
dispatch-time `check_container_sha_freshness` and the engine's provision-time
post-boot D1 consume the same shared marker.

Distinct from the `LockProbe` port (the D1 pre-launch half — a host flock) and
from `RunnerProbe` (U1 — a runner binary's `--version`): this reads a redis key.
The two D1 halves answer the §9 single-daemon guard at the two ends of the
redeploy: `LockProbe` pre-launch (is the coast clear), `MarkerProbe` post-boot
(is the live daemon the build we staged). The `endpoint` and the `basis` are
model-injected, never hardcoded. A port of the provisioning engine.

## RedisMarkerProbe

The local-podman-substrate implementation of `MarkerProbe`: it GETs the daemon's
build-provenance marker (`orchestrator-types`' `MARKER_KEY`) from a redis
endpoint via `redis-rs`, parses the `BuildProvenance` JSON the daemon wrote, and
reports the embedded SHA as a `MarkerProbeResult::Observed`; a missing key is
`Absent`, a connect / GET error or unparseable value is `Unreadable`. The
state-redis endpoint embeds the auth secret (RFC §6.1), so it is never echoed
into a detail or log — the `D1` check id already identifies it; the server error
strings carry no secret, so they are safe to surface.

A member of `provisioning-podman`, it carries no daemon-crate dependency (the
dependency-direction fence) — it depends only on the `provisioning` engine,
`orchestrator-types` (for `BuildProvenance` / `MARKER_KEY`), `redis`, and
`serde_json`. Like U1 and the D1 pre-launch half, the post-boot half is
deploy-context, not `SubstrateSpec`-context: it is not part of `run_battery`; the
redeploy path composes it at the post-boot gate (after the daemon is up), where a
marker that does not match the basis means the live daemon is not the build the
redeploy just staged.

## ImageDigestResult

What an image-digest read observed — the I1 check's observation: `Present` (the
image is present locally, carrying the observed content digest, an `algorithm:hex`
string), `Absent` (no local image of that name), or `Unreadable` (the inspect
failed or returned no parseable digest; it carries the cause). A value object of
the provisioning engine.

It is the observation, kept distinct from the verdict: `evaluate(pinned)` compares
the observed digest against the manifest's pinned digest (the `algorithm:hex`
string committed on the image-class's `produces` `ImageRef`) and yields a
`CheckOutcome` — a matching `Present` → `Pass`, a differing `Present` → `Fail`
naming pinned-vs-actual (a rebuilt-not-committed image), `Absent` → `Fail`,
`Unreadable` → `Fail`. Separating the I/O observation (the adapter's `inspect`)
from the comparison (the engine's I1 rule) keeps the rule a pure function,
testable without podman. The `ImageProbe` port that yields it and the
`PodmanImageProbe` adapter that performs the inspect land with the running check.

## ToolSmokeResult

What an in-image tool smoke-test observed — the I2 check's observation (the glibc
smoke-fence, RFC §5): `Linked` (the tool executed and returned cleanly inside the
image — it links against the image's libc), `Failed` (the tool was present but did
not run — a broken / glibc-skewed build; it carries the cause), or `Unreachable`
(the image itself could not be run — absent, or the container failed to start; it
carries the cause). A value object of the provisioning engine.

It is the observation, kept distinct from the verdict: `classify()` maps it to a
`CheckOutcome` — `Linked` → `Pass`, `Failed` → `Fail`, `Unreachable` → `Fail`.
This is the executable form of "a binary that cannot link there is never
installed" (RFC §5): the Image bake runs the same smoke post-bake to refuse a bad
build, and the battery runs it as a standing check. Separating the I/O observation
(the adapter's `podman run`) from the verdict mapping (the engine's I2 rule) keeps
the rule a pure function, testable without podman. The `ImageProbe` port that
yields it and the `PodmanImageProbe` adapter that performs the run land with the
running check.

## ImageProbe

The verify battery's built-image I/O boundary — the async port the image checks
read a built image through. `digest(image)` reads the local image's content digest
(by name) and reports an `ImageDigestResult`; the `run_i1` runner calls it then
`ImageDigestResult::evaluate(pinned)`, labelling the verdict `I1`.
`smoke(image, tool)` executes `tool --version` *inside* the image and reports a
`ToolSmokeResult`; the `run_i2` runner calls it then `ToolSmokeResult::classify()`,
labelling the verdict `I2` (the glibc smoke-fence). The engine owns the rules; the
I/O is the adapter's. Distinct from the redis / network / meili / runner ports:
this observes a built container image. The image name and tool are model-injected,
never hardcoded. A port of the provisioning engine.

## PodmanImageProbe

The local-podman implementation of `ImageProbe`: `digest` runs
`podman image inspect --format '{{.Digest}}' <image>` and maps the read — a content
digest is `Present`; a "no such image" / "image not known" non-zero exit is
`Absent`; any other non-zero exit or an empty digest is `Unreadable`. `smoke` runs
`podman run --rm <image> <tool> --version` and maps the exit — a zero exit (the
tool linked and ran) is `Linked`; podman's exit `125` (it could not run the image
itself — absent / unpullable) is `Unreachable`; any other non-zero exit is
`Failed` (the tool is present but could not run). A
member of `provisioning-podman`, it carries no daemon-crate dependency (the
dependency-direction fence) — it depends only on the `provisioning` engine,
`provisioning-model` (for `ImageManifest`), and `tokio` (async process spawning).
The `"podman"` process literal is isolated in `image_probe.rs`, the provisioning
context's image-check podman-surface file (exempted by the
`arch-ban-podman-outside-spawner` fence, mirroring `network_probe.rs`).

The adapter also runs I1 / I2 **across the declared image-classes**
(`run_i1_images` / `run_i2_images`): for each `ImageManifest` in
`SubstrateSpec.images`, `run_i1_images` inspects the produced image and compares
its digest against the `produces` pin (labelled `I1:{produced-name}`; a
digest-absent class is `Degraded`), and `run_i2_images` smoke-tests each of the
class's `smoke_tools` inside the produced image (labelled
`I2:{produced-name}:{tool}`). The engine keeps owning the per-image rules
(`run_i1` / `evaluate`, `run_i2` / `classify`); the adapter owns the I/O and the
per-class iteration.

## BakeOutcome

What one bake produced — the rich result of converging a single `ImageManifest`
into a built, pinned image (RFC §5): `Baked` (the image built, passed the
smoke-fence, and a content `Digest` was minted — the value committed back to the
manifest's `produces`) or `Failed` (the bake stopped at a named `BakeStage`,
carrying the cause). A rich enum, never a `bool` (dialect): the `Failed` stage is
what makes a bake failure a typed, *located* state rather than an opaque non-zero
exit. A value object of the provisioning engine; the `Baker` port returns it.

## BakeStage

Where in a bake a failure occurred — the located phase a `BakeOutcome::Failed`
names: `Build` (the image build itself — the base pull, the package install via the
`PackageManager`, and the `bootstrap_commands`, run as one image build — failed),
`Smoke` (the build succeeded but the post-bake `--version` smoke-fence found a tool
that does not link / run inside the produced image — the glibc trap, the I2 check
reused at bake time), or `Mint` (the image built and smoked clean, but its content
digest could not be read or was malformed). A closed enum, never a `String`
(dialect) — the typed stage is what makes a bake failure a *located* state. The
in-image binary-compile joins as a further stage when it lands. A value object of
the provisioning engine.

## Baker

The Image-layer bake mechanism — the async port that converges one declared
`ImageManifest` into a built, pinned image (RFC §5): it builds from the `base`,
installs `packages` via the `package_manager`, runs the `bootstrap_commands`, runs
the post-bake `--version` smoke-fence (the I2 check, reused at bake time to refuse a
bad build), and mints the produced content `Digest` — reporting a `BakeOutcome`.
**Distinct from `Provisioner`:** `Provisioner` converges the *durable substrate*
(the redis trio, network, meili — the Provision layer); `Baker` converges an
*image-class* (the Image layer). Different lifecycle layer and cadence (an
image-version bump vs continuous plumbing convergence), so a distinct port — not a
`Provisioner` method. The bake I/O is the adapter's (`provisioning-podman`); the
engine owns the `BakeOutcome` / `BakeStage` contract. A port of the provisioning
engine.

The engine also owns the commit rule: `commit_digests` applies a bake run's minted
digests back onto the declared image-classes — for each `Baked` outcome the
same-index class has its `produces` pinned to that digest (a `Failed` class is left
unpinned), reporting how many were pinned. It is a pure transformation over the
declared image set (RFC §4 "builds, mints a new digest, and commits it"); the
composition root persists the updated manifest, and the next `verify` run's I1 pins
against exactly that digest.

## PodmanBaker

The local-podman implementation of `Baker`: it generates a Containerfile from the
`ImageManifest` (a `FROM` the — optionally digest-pinned — `base`, a package-install
step via the `PackageManager` when `packages` is non-empty — `apk add --no-cache`
for Alpine, `apt-get update && apt-get install -y` for Debian — and a step per
`bootstrap_command`), runs `podman build` to produce the image tagged by the
manifest's `produces` name, then reuses `PodmanImageProbe` for the post-bake
smoke-fence (`smoke` on each `smoke_tool`) and the produced-digest read (`digest`),
minting a validated `Digest` — mapping a build / smoke / digest-read failure to a
`Failed` `BakeOutcome` at the matching `BakeStage`. A member of `provisioning-podman`,
it carries no daemon-crate dependency (the dependency-direction fence) — it depends
only on the `provisioning` engine and `provisioning-model`. The `"podman"` process
literal for the build is isolated in `baker.rs`, the provisioning context's bake
podman-surface file (exempted by the `arch-ban-podman-outside-spawner` fence,
mirroring `network_probe.rs` / `image_probe.rs`); the smoke and digest podman calls
are delegated to `PodmanImageProbe` (in `image_probe.rs`), so they are not
duplicated here.

The adapter also bakes **across the declared image-classes** (`run_bake_all`): it
bakes each `ImageManifest` in `SubstrateSpec.images` in order, returning one
`BakeOutcome` per class index-aligned with the declared set — the order the engine's
`commit_digests` relies on to pin each minted digest onto the right class. The
`provisioning bake` command composes the two: `run_bake_all` → `commit_digests` →
persist the manifest, exiting non-zero if any class failed (RFC §5).

## ConvergeOutcome

What one substrate-resource reconcile produced — the result of converging a declared
resource toward its desired state (the Provision layer, RFC §6 step 6): `Created`
(the resource was absent and is now brought into existence), `AlreadyConverged` (it
already matched the declared state — the idempotent no-op case), or `Failed` (the
reconcile did not complete; it carries the cause). A rich enum, never a `bool`
(dialect): "did it converge" alone loses the created-vs-already distinction an
operator needs, and a failure is a located, typed state rather than an opaque error.
The mutating mirror of the verify battery's `CheckOutcome` — that *observes*, this
*converges*. A value object of the provisioning engine.

## Provisioner

The substrate-convergence port — reconciles the durable substrate toward a declared
`SubstrateSpec` (RFC §3.7 / §6 step 6: the `provisioning up` side, the mirror of the
verify battery). It expresses *declare + reconcile-to-declared*, not a hand-rolled
control loop — continuous plumbing convergence is delegated to the executor backend
(RFC §3.4 three planes); the port brings each declared resource into existence at
bootstrap / redeploy. Each method reconciles one resource and reports a
`ConvergeOutcome`, idempotently (re-running a converged resource yields
`AlreadyConverged`). `ensure_network` brings the declared container network into
existence; `ensure_meili` brings the declared Meilisearch container up on that
network — restarting a present-but-stopped one (the #1417 guard) rather than
no-op'ing it; `ensure_redis` brings one declared redis instance up from the trio's
`redis_image` with its `policy`'s durability / eviction flags, the resolved auth
secret — a `RedactedPassword` token, never a bare value (RFC §6.1) — applied when
the policy demands it (never carried in the model).
The reconcile I/O is the adapter's (`provisioning-podman`); the engine
owns the `ConvergeOutcome` contract. **Distinct from `Baker`** (which converges an
*image-class*, the Image layer) and from the verify ports (which *observe*, never
mutate). The `Executor` (dispatch / await / signal) and `Forge` (PR / merge) ports
are REUSED and owned elsewhere (`spawner.md ## Executor`; `Forge` forge-agnostic),
not redefined here. A port of the provisioning engine.

The reconciles are composed by `converge_substrate` (the `provisioning-podman`
adapter, mirroring `run_battery`): against a declared `SubstrateSpec`, via the
model-injected `Provisioner`, it runs network → redis trio → meili in dependency
order, returning each reconcile labelled (`network`, `redis:{name}`, `meili`) with
its `ConvergeOutcome`. The `provisioning up` command runs it against the real
`PodmanProvisioner` and exits non-zero if any reconcile failed (the bootstrap mirror
of `verify`'s hard gate). The redis secret is resolved at the composition root
(`provisioning up` / `verify`) through the `SecretSource` port — `FileSource`
(`--redis-password-file`) or `KeepassxcSecretSource` (`--keepassxc-*`), the operator's
pick — into a `RedactedPassword` threaded to `ensure_redis`, never a bare value
(RFC §6.1): provisioning neither reads the
daemon's on-disk config file nor any `AGENTRY_`-prefixed env itself — those belong
to the canonical `Config` loader (`configuration.md ## RedisConfig`) it must neither
depend on (the dependency-direction fence) nor duplicate (the config-file-name /
agentry-env fences). The `provisioning up` command **also reconciles the declared
image-classes** (RFC §6 step 6 "reconcile … digests"): alongside `converge_substrate`
it bakes each `spec.images` class from its declaration via the `Baker` port
(`PodmanBaker`) — a distinct lifecycle from the durable substrate, so composed in the
command root rather than as a `Provisioner` method, and exiting non-zero if either the
substrate converge or any class bake failed. The committed manifest carries
digest-absent recipes; the bake builds each image by its `produces` name from the
in-image `cargo install --git` recipe (the build-secret read from the `GITEA_TOKEN`
env), so a clean machine realises the images from the declaration with no host-clone
and no committed-digest churn, and verify's I2 smoke-fence proves the built image.

## PodmanProvisioner

The local-podman implementation of `Provisioner`: `ensure_network` checks
`podman network exists` and, when the network is absent, runs `podman network create`;
`ensure_meili` / `ensure_redis` check `podman container exists` and either
`podman start` the present container (idempotent — reviving an `Exited` one, the
#1417 guard) for `AlreadyConverged`, or `podman run -d` it (`--name`, `--network`,
`-p 127.0.0.1:host:container` when a host port is published — omitted for the
DNS-only sccache instance) for `Created`; the redis run carries its
policy-derived `redis-server` command (`redis_args` — the NON-SECRET
`--appendonly` / `--maxmemory[-policy]` flags). **The auth secret is never on
argv** (RFC §6.1): for a `requires_auth` instance the resolved password is written
to a 0600 host `redis.conf` (`requirepass …`, written as a redis double-quoted
string so the password redis parses is byte-identical to the resolved token — the
create side of the byte-identical create/connect contract) mounted read-only at
`/etc/redis/redis.conf`, and the instance runs `redis-server /etc/redis/redis.conf
…` — closing the security contest that `--requirepass <value>` on the container
argv is exposed by `/proc/<pid>/cmdline` and, persistently, by `podman inspect
.Config.Cmd`. The mount rides the read-only `mounts` parameter `run_detached`
carries; the conf lives under the XDG data dir (`agentry/provisioning/`),
persistent across reboot so a restart still finds it. A no-auth instance gets no
conf and no mount. A create / start failure (or an exec error) is `Failed` with the
cause; a redis instance whose policy requires auth but is given no password is
`Failed` before any podman call.
A member of `provisioning-podman`, it carries no daemon-crate dependency (the
dependency-direction fence) and no `"podman"` process literal of its own — the
network podman calls are owned by `network_probe.rs` and the service-container calls
by `container.rs` (the provisioning context's podman surfaces, exempted by the
`arch-ban-podman-outside-spawner` fence), which this adapter composes. The durable
state instance's data volume (survive-`rm` persistence) lands with the redeploy
integration; create-or-start `up` does not remove containers, so the container
layer is durable across its restarts.

## SecretSource

The apply-time secret-resolution port (RFC §6.1) — the provisioning engine's
boundary for obtaining the one auth secret consumed *inside* substrate creation:
the state-redis password the `requires_auth` instance demands. `resolve` yields a
`RedactedPassword` for the secret the source is configured for, or a `SecretError`
naming why resolution failed. It is a sync port — resolution is a one-shot at apply
time, not a hot-path I/O loop — and object-safe: the composition root picks the
adapter per deployment and holds it as a `&dyn SecretSource`. It lives in the
engine's `secrets` sub-module rather than the crate root because the engine's
public surface is at its module ceiling. The adapters are owned elsewhere
(`provisioning-secrets` — `FileSource` and `KeepassxcSecretSource`), and the CLI
composition root picks one per deployment: `--redis-password-file` selects
`FileSource`, the three `--keepassxc-*` flags select `KeepassxcSecretSource`, and
specifying both — or the keepassxc flags partially — is a usage error. The engine
owns the port plus the `RedactedPassword` / `SecretError` contract.

The committed `SubstrateSpec` declares only `requires_auth` — a flag, never the
value (a literal password in a manifest is a credential in git). The value is
resolved here at apply time from a backend on the deployed host, never from the
manifest and never from the daemon's `Config` (the dependency-direction fence
forbids the `orchestrator-infra` edge). The port admits any backend — file,
keepassxc, and later sops / vault / TPM — without an engine change.

**Distinct from `SecretResolver`** (`secret_resolver.md`, the orphaned
pre-IaC-pivot draft). Both ultimately read a credential, but `SecretResolver` is
*per-brief dispatch-time* injection into runner containers — its context carries
`target_repo`, `workspace_root`, and the role's passthru env — and is owned by
Configuration / `orchestrator-infra`. `SecretSource` is *apply-time substrate
creation* — no `target_repo`, no workspace, no brief; a configured source in, a
`RedactedPassword` out — owned by Provisioning. Different caller, input,
lifecycle, and owning context, so REUSE / EXTEND is wrong; this is a genuine
CREATE in a distinct bounded context. The homonym is named so it is not filed as
a split-brain.

## RedactedPassword

The in-memory carrier of a resolved secret — a newtype over the secret string
that zeroizes its buffer on drop and carries a **hand-written** redacting `Debug`
(not a derive, not a convention) so the value can never reach a log or a panic
message through `{:?}`. `expose` returns the underlying token for the one
legitimate consumer (the create-side writing it into the redis auth surface); the
type has no other access path, does not derive `Clone`, and no struct that holds
it may derive `Debug`. The adapters apply the canonical trim (whitespace-trimmed)
before constructing it, so the create-side token and the connect-side `Config`
percent-encoding derive from the byte-identical string — the contract the
auth-aware R1 check will enforce. A value object of the provisioning engine
(`secrets` sub-module).

## SecretError

Why an apply-time secret resolution failed — a rich error, never an opaque string
or a bare `io::Error`: `NotFound` (no secret at the configured location),
`PermissionsTooOpen` (the backing file's mode is anything other than 0600 — the
refusal carries the path + the observed mode + a `chmod 600` remediation,
mirroring `load_signing_key`'s refusal), `Empty` (the resolved value was blank
after trimming), `Io` (an underlying read failed), and `Backend` (a backend
command failed — `keepassxc-cli` could not be launched, exited non-zero, or
returned non-UTF-8 output). The variant is what makes a resolution failure an
actionable, located state — `provisioning up` surfaces the path and a remediation
rather than silently creating a password-less instance. Owned by the provisioning
engine (`secrets` sub-module).

## FileSource

The `SecretSource` adapter that reads the secret from a caller-supplied file path
— today's `--redis-password-file`, lifted from an inline `Option<&str>` read into
the port. It stats the file and **refuses** any mode other than 0600 (a
`PermissionsTooOpen` carrying the observed mode + a `chmod 600` remediation,
mirroring `orchestrator-infra`'s signing-key refusal — provisioning
re-implements the pattern rather than depending on that crate, the
dependency-direction fence), reads the contents, applies the canonical trim, and
returns a `RedactedPassword` (or `NotFound` / `Empty` / `Io`). Because the file is
a bare bearer credential, its 0600 + not-in-git status is its entire lock. A
member of `provisioning-secrets`.

## KeepassxcSecretSource

The `SecretSource` adapter that resolves the secret from a keepassxc database
unlocked by a key-file alone — the **single fenced `keepassxc-cli` call site**
(one cfdb ban rule, mirroring the podman-literal fence: the literal is permitted
only in this adapter's file and banned everywhere else in production source). It
shells `keepassxc-cli show` with `--no-password --key-file <key> --attributes
Password <db> <entry>` — the paths + entry name ride on argv (non-secret) and the
password value returns on **stdout**, into a buffer the adapter **zeroizes after
extraction**. It stats both the key-file and the kdbx and refuses either looser
than 0600 (reusing `FileSource`'s owner-only enforcement) — because
`--no-password --key-file` unlocks the kdbx by the **key-file alone**, the
key-file is a bare bearer credential whose 0600 + not-in-git status is the entire
lock; the kdbx, key-file, and `redis.password` are added to not-in-git
enforcement. A non-zero exit (or a launch failure, or non-UTF-8 output) is a
`Backend` error carrying the cause; an empty value is `Empty`. The `keepass` Rust
crate is rejected (no stable 1.x; crypto-dep churn) in favour of the vendored CLI.
Brand-agnostic: keepassxc is one adapter; the port admits sops / vault / TPM
without an engine change. A member of `provisioning-secrets`.

## ProvisionCheck

One check's result in the verify battery: its `id` (the check label, e.g. `R1`)
and its `outcome` (a `CheckOutcome`). Each check is behavioural — not an
existence read. The `id` is a `String` label today; a typed `CheckId` catalog
replaces it when the runner lands with the checks. A value object of the
provisioning engine.

## ProvisionVerdict

The aggregate result of a verify run: the `checks` that ran. The whole-run
decision is *derived* from the checks via `outcome()`, never stored, so it can
never drift from the checks it summarises — any failed check yields `Fail`, else
any degraded check yields `Degraded`, else `Pass`, with the `Fail` / `Degraded`
naming the offending check ids. The aggregate reuses `CheckOutcome` rather than a
separate `Verdict` type: `Verdict` is owned by `outcome.md ## Verdict` (the brief
terminal verdict, `orchestrator-types`), so a second would be a homonym
split-brain. The `Degraded` aggregate is what lets the redeploy sequence's
graceful-degrade cases (`NOAUTH`, missing pass-file, degraded-skip) be typed
states, not silent skips. A value object of the provisioning engine.

The substrate battery is composed by `run_battery` (the `provisioning-podman`
adapter): against a declared `SubstrateSpec`, via the model-injected ports, it
runs R1 (round-trip) + R2 (policy) + R3 (pairwise-distinct + cross-write
isolation) across the redis trio, N1 (inter-container DNS) for each redis
container by name, M1 (meili `/health`), and I1 (image-digest pinning) + I2
(in-image tool smoke) for each declared image-class, aggregating every
`ProvisionCheck` into one `ProvisionVerdict`. The adapter owns the composition and
derives the host-published endpoints (loopback, like the per-check runners); the
engine owns the per-check rules and the `outcome()` aggregation. A host-side run
reports
`Degraded` for the DNS-only sccache instance (its R1/R2/R3 host-side checks cannot
reach a network-only instance; a container-side probe is deferred) while the
host-reachable instances pass — so the aggregate is `Degraded`, not `Fail`, on a
healthy substrate.

The standalone `provisioning verify` entry point (RFC deliverable #2) loads a
committed `SubstrateSpec` manifest, runs the verify against the real podman
adapters, prints the per-check report, and exits on the aggregate: non-zero only
on `Fail` (the RFC §6 hard gate that ABORTS the daemon launch), and zero on `Pass`
or `Degraded` (the graceful-degrade path is a typed state, not a launch blocker).
A manifest that cannot be read or parsed is a distinct non-zero exit — the verify
never ran.

What runs depends on the deploy context. With no `--basis` it is the substrate
battery alone — the deliverable that proves the substrate bootstraps and
self-verifies in isolation, with no daemon and no briefs. With `--basis $HEAD`
(the redeploy gate) it also composes the deploy-context checks the battery
excludes: **pre-launch** (RFC §6 step 7, the default) adds U1 (every staged
`*-runner --version .sha == basis` over `--runner-dir`) and the D1 pre-launch
guard (the instance lock acquirable under `--state-dir`); **`--post-boot`** (RFC
§6 step 9, after the daemon is up) runs the D1 post-boot check instead — the
running daemon's build-provenance marker `.sha == basis`, read from the state
redis at the auth-aware endpoint built byte-identically to R1's. The redis secret
is resolved at the composition root via the `SecretSource` port (as for `up`), so
the post-boot marker read authenticates to the state instance. The pre-launch
deploy-context composition is `run_prelaunch_checks`; the post-boot check is
`run_d1_marker` against `marker_endpoint`.

## WorkloadVerdict

The per-`Batch`-unit verify result (RFC §7) — the aggregate of the W1–W3 checks
the engine runs over one per-brief `Batch` unit before its primary container
starts, reusing `ProvisionCheck` / `CheckOutcome` for each check. The whole-unit
decision is *derived* from the checks via `outcome()`, never stored, so it can
never drift from the checks it summarises — any failed check yields `Fail`, else
any degraded check yields `Degraded`, else `Pass`, the `Fail` / `Degraded` naming
the offending check ids (the same derivation `ProvisionVerdict` uses, shared so the
two aggregates can never derive divergently). An empty battery is vacuously `Pass`.

**Distinct from `ProvisionVerdict`:** both are engine-produced and both live in
Provisioning, but `ProvisionVerdict` judges the standing `Service` substrate at
boot / redeploy, while `WorkloadVerdict` judges one per-brief `Batch` unit before
its primary container starts — a within-context distinct-from, named so it is not
filed as a homonym split-brain. The W1–W3 checks, their probe ports, and the
composing runner land with a later slice; this slice lands the result vocabulary. A
value object of the provisioning engine.

## VolumePopulationResult

What probing a declared workspace volume's population observed — the W1 check's
observation (RFC §7): `Populated` (the volume is populated, carrying the git `sha`
its `GitClone` source resolved to — the observed HEAD of the clone), `Unpopulated`
(the volume is **declared** — a `GitClone` — but left **empty**, the boot blocker
the IaC RFC named, caught at the unit before the primary container starts), or
`Unreadable` (the volume could not be inspected; it carries the cause). A value
object of the provisioning engine.

It is the observation, kept distinct from the verdict: `evaluate(expected)` compares
the observed `sha` against the declared one and yields a `CheckOutcome` — a matching
`Populated` → `Pass`, a differing `Populated` → `Fail` naming declared-vs-observed
(the workspace at the wrong revision), `Unpopulated` → `Fail` (the boot blocker),
`Unreadable` → `Fail`. Separating the I/O observation from the comparison keeps W1's
rule a pure function, testable without a filesystem. W1 runs over a `Batch`'s
`GitClone` workspace volume; a unit that declares no workspace (a `VolumeSource::Empty`
probe-only role) is **not** a W1 failure — that disambiguation is the W1 rule's,
which runs no probe where there is nothing to populate. The `VolumeProbe` port that
yields it and the `run_w1` rule are realised by the `HostWorkspaceProbe` adapter; the
composing runner that drives W1–W3 over a `Batch` lands with the dispatch boot-gate.

## VolumeProbe

The W1 check's workspace-volume I/O boundary — the async port the W1 check observes a
declared workspace volume's population through. `population(location)` inspects the
realised workspace at the composition-derived `location` and reports a
`VolumePopulationResult`; the `run_w1` rule then calls
`VolumePopulationResult::evaluate(sha)` against the declared `GitClone` sha, labelling
the verdict `W1`. The engine owns the rule; the I/O is the adapter's. Distinct from the
substrate probe ports (redis / network / meili / image / runner): this observes a
per-`Batch` workspace volume, not a standing-substrate resource. The location is
composition-derived, never hardcoded. A port of the provisioning engine.

## HostWorkspaceProbe

The host-side implementation of `VolumeProbe` — it reads the git HEAD of a realised
workspace clone via `git -C <location> rev-parse HEAD`. A populated clone reports
`Populated { sha }` (the observed HEAD); a directory that is empty, not a git repo, or
has no commit reports `Unpopulated` (the boot blocker — `git rev-parse HEAD` exits
non-zero); a probe that cannot run at all (git absent / exec error) reports
`Unreadable`. The `GitClone` workspace is realised host-side as a bind-of-worktree
before the primary container starts, so the host reads its HEAD pre-launch — which is
why W1 catches an empty clone before the coder runs. Stateless; the `location` is
composition-derived, never hardcoded. An adapter of the provisioning podman backend.

## ReadinessResult

What executing a member container's declared `ContainerProbe` observed — the W2
check's observation (RFC §7): `Ready` (the member answered its readiness probe — an
HTTP `2xx` on the declared path, a TCP connect, or a clean exec), `Unready` (the
member was reached but is not ready — a non-success status or an unexpected body, the
#2004 case of a sidecar *up* but MCP-dead; it carries the cause), or `Unreachable`
(the member could not be reached; it carries the cause). A value object of the
provisioning engine.

It is the observation, kept distinct from the verdict: `classify()` maps it to a
`CheckOutcome` — `Ready` → `Pass`, `Unready` → `Fail`, `Unreachable` → `Fail`.
Separating the I/O observation from the verdict mapping keeps W2's rule a pure
function, testable without a live container. The HTTP-against-MCP-path probe is the
structural fix for **#2004** (a sidecar up but MCP-dead — the unrun behavioural probe
the IaC RFC diagnosed). **Distinct from the model's `ContainerProbe`** (the *declared*
readiness check — *what* to probe): this is the *observation* of running one. The
`ReadinessProbe` port that yields it and the `run_w2` rule are realised by the
`MemberReadinessProbe` adapter; the composing runner that drives W1–W3 over a `Batch`
lands with the dispatch boot-gate.

## ReadinessProbe

The W2 check's member-readiness I/O boundary — the async port the W2 check executes a
member's declared `ContainerProbe` through. `check(target, declared)` runs the
`declared` readiness probe (an `Http { path }` GET, a `Tcp` connect, or an `Exec`)
against the member at `target` and reports a `ReadinessResult`; the `run_w2` rule then
calls `ReadinessResult::classify()`, labelling the verdict `W2` — the
`Http { path: /mcp }` form closes #2004. The engine owns the rule; the I/O is the
adapter's. **Distinct from the model's `ContainerProbe`** (the *declared* readiness
check — what to probe) and from the substrate probe ports: this *executes* a declared
member probe and reports the observation. The target is composition-derived, never
hardcoded. A port of the provisioning engine.

The W3 intra-unit-wiring check needs no new port: `run_w3` reuses the `NetworkProbe`
port (resolving a member's name on the unit's shared network is the same observation
`run_n1` makes for the substrate), labelling the verdict `W3`.

## MemberReadinessProbe

The local implementation of `ReadinessProbe` — it executes a member's declared
`ContainerProbe` against the member at `target`. An `Http { path }` probe is a
`GET http://{target}{path}` via `reqwest` (the `/mcp` form closes #2004 — a sidecar
*up* but MCP-dead is a non-success status → `Unready`); a `Tcp` probe is a bounded TCP
connect; an `Exec` probe is not realisable from outside the container (the model
declares no command) and reports `Unready`. Each attempt is bounded by the declared
`timeout_secs`. It is a **single-attempt** primitive — the declared `retries` and any
backoff are the readiness-loop's concern (the gate that composes this probe), not this
I/O primitive. Stateless; the `target` is composition-derived, never hardcoded. An
adapter of the provisioning podman backend. **Distinct from `PodmanNetworkProbe`**
(which resolves a name on the network for W3): this connects to a member and judges its
readiness for W2.

The W3 check reuses the existing `PodmanNetworkProbe` adapter — no new adapter is
introduced for intra-unit wiring.
