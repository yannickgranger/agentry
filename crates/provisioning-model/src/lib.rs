//! Pure declarative desired-state types for the Provisioning bounded context.
//!
//! The innermost domain-model layer: pure value objects, ZERO logic, ZERO
//! workspace-crate dependencies. The compiler-enforced crate boundary IS the
//! separation of concerns (see `specs/concepts/provisioning.md` and
//! `docs/rfc/RFC-provisioning-bounded-context.md` §3.1). Nothing flows into it.

#![forbid(unsafe_code)]

use schemars::JsonSchema;
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

/// A pinned content digest — the content-addressed identity of an image build,
/// in the registry `algorithm:hex` form. A pure value object of the
/// provisioning model: immutable, equality-by-value, and self-validating.
///
/// A `Digest` only comes into being from a well-formed `algorithm:hex` string
/// (today `sha256:` followed by a 64-character lowercase hex string); a
/// malformed input yields no `Digest` via [`Digest::parse`], so any `Digest` in
/// hand is a valid one. The fields are private so the only way to construct one
/// is through the validating parser. It exposes its [`algorithm`](Digest::algorithm)
/// and [`hex`](Digest::hex) parts, and serialises back to the bare
/// `algorithm:hex` string.
///
/// The model surface stays exactly `ImageRef` + `Digest`: the validation
/// outcome is expressed without a separate public error type — a malformed
/// parse simply produces `None`. See `specs/concepts/provisioning.md ## Digest`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Digest {
    algorithm: String,
    hex: String,
}

impl Digest {
    /// Parse a `algorithm:hex` digest string into a validated [`Digest`].
    ///
    /// Returns `None` for any malformed input — the only accepted form today is
    /// `sha256:` followed by exactly 64 lowercase hex characters. A `None`
    /// result is the validation outcome; no half-constructed `Digest` is ever
    /// produced (the model surface carries no separate error type).
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        let (algorithm, hex) = s.split_once(':')?;
        // Today only sha256 is recognised: 64 lowercase hex chars.
        if algorithm != "sha256" {
            return None;
        }
        if hex.len() != 64
            || !hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return None;
        }
        Some(Self {
            algorithm: algorithm.to_string(),
            hex: hex.to_string(),
        })
    }

    /// The digest algorithm, e.g. `sha256`.
    #[must_use]
    pub fn algorithm(&self) -> &str {
        &self.algorithm
    }

    /// The content hash, e.g. the 64-character lowercase hex string.
    #[must_use]
    pub fn hex(&self) -> &str {
        &self.hex
    }
}

impl fmt::Display for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.algorithm, self.hex)
    }
}

impl Serialize for Digest {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Digest {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Digest::parse(&raw).ok_or_else(|| {
            de::Error::custom(format!(
                "invalid content digest: {raw:?} (expected algorithm:hex)"
            ))
        })
    }
}

impl JsonSchema for Digest {
    fn schema_name() -> String {
        "Digest".to_string()
    }

    fn json_schema(gen: &mut schemars::gen::SchemaGenerator) -> schemars::schema::Schema {
        // Wire form is the bare `algorithm:hex` string.
        String::json_schema(gen)
    }
}

/// The pinned identity of a container image on the substrate side: a `name`
/// plus an optional pinned content [`Digest`]. A pure value object of the
/// provisioning model — immutable, equality-by-value. Replaces the bare
/// `String` that `AgentRole.image` carried: the role declares *which* image by
/// name and, when pinned, *exactly which build* by digest.
///
/// **Wire-compatibility invariant (behaviour-neutral).** `ImageRef` keeps the
/// existing bare-string JSON form: a digest-absent `ImageRef` serialises to,
/// and deserialises from, the plain image-name string — a lossless round-trip
/// in both directions. The digest is additive: it appears on the wire only when
/// present, carried by the OCI `name@algorithm:hex` convention. Every seed role
/// is digest-absent today, so the wire is unchanged.
///
/// See `specs/concepts/provisioning.md ## ImageRef`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ImageRef {
    name: String,
    digest: Option<Digest>,
}

impl ImageRef {
    /// The image name (the `repository[:tag]` portion), e.g. `alpine:3.21` or
    /// `docker.io/library/rust:1.96`.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The pinned content digest, if this reference pins one. `None` for the
    /// name-pinned image-classes of today.
    #[must_use]
    pub fn digest(&self) -> Option<&Digest> {
        self.digest.as_ref()
    }

    /// Return this reference pinned to `digest` — same `name`, digest replaced.
    /// How a freshly-minted bake digest is recorded on an image-class's
    /// `produces` (RFC §4 "builds, mints a new digest, and commits it").
    #[must_use]
    pub fn with_digest(self, digest: Digest) -> Self {
        Self {
            name: self.name,
            digest: Some(digest),
        }
    }
}

impl From<&str> for ImageRef {
    fn from(s: &str) -> Self {
        Self::from(s.to_string())
    }
}

impl From<String> for ImageRef {
    fn from(s: String) -> Self {
        // Split the OCI `name@algorithm:hex` form: when the part after `@`
        // parses as a valid digest, pin it; otherwise the whole string is the
        // name (bare-string form). A malformed `@…` tail is treated as part of
        // the name so no input is rejected at the `From` boundary.
        if let Some((name, tail)) = s.split_once('@') {
            if let Some(digest) = Digest::parse(tail) {
                return Self {
                    name: name.to_string(),
                    digest: Some(digest),
                };
            }
        }
        Self {
            name: s,
            digest: None,
        }
    }
}

impl fmt::Display for ImageRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.digest {
            Some(d) => write!(f, "{}@{}", self.name, d),
            None => f.write_str(&self.name),
        }
    }
}

impl Serialize for ImageRef {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // Digest-absent → bare name string (lossless with the legacy wire);
        // digest-present → OCI `name@algorithm:hex`.
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for ImageRef {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ImageRefVisitor;

        impl Visitor<'_> for ImageRefVisitor {
            type Value = ImageRef;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an image reference string (name or name@algorithm:hex)")
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                Ok(ImageRef::from(v))
            }

            fn visit_string<E: de::Error>(self, v: String) -> Result<Self::Value, E> {
                Ok(ImageRef::from(v))
            }
        }

        deserializer.deserialize_str(ImageRefVisitor)
    }
}

impl JsonSchema for ImageRef {
    fn schema_name() -> String {
        "ImageRef".to_string()
    }

    fn json_schema(gen: &mut schemars::gen::SchemaGenerator) -> schemars::schema::Schema {
        // Wire form is the bare image string (additive digest tail when pinned).
        String::json_schema(gen)
    }
}

/// Which container/orchestration runtime realises a workload. Selected at the
/// composition root from declared config (`Config.substrate_class`), never a
/// per-role field and never defaulted — an undeclared substrate fails loudly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum SubstrateClass {
    /// Rootless podman — the only wired backend today.
    Podman,
    /// Docker daemon.
    Docker,
    /// LXC container.
    Lxc,
    /// Any SSH-reachable Linux box.
    Ssh,
    /// libvirt VM.
    Vm,
}

/// A host→container bind mount, optionally read-only. Used by Claude-Max
/// agents to bring in the `claude` binary and `~/.claude/.credentials.json`
/// without baking them into an image.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MountSpec {
    /// Absolute host path.
    pub source: String,
    /// Absolute container path.
    pub target: String,
    /// If `true`, the mount is read-only (`:ro`). Defaults to `false`.
    #[serde(default)]
    pub readonly: bool,
}

/// One of the three separate redis instances the substrate runs. A closed
/// taxonomy, so an enum, never a `String`: `State` carries durable brief state
/// and trace streams, `Sccache` is the compile cache, `Test` is the ephemeral
/// verifier sandbox. The three MUST stay separate — sharing fills the state AOF
/// and trips ENOSPC (#1268 / #1270); this is the typed name of that rule.
///
/// See `specs/concepts/provisioning.md ## RedisRole`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum RedisRole {
    /// `agentry-dev-redis` — durable brief state + trace streams.
    State,
    /// `agentry-sccache-redis` — the compile cache.
    Sccache,
    /// `agentry-test-redis` — the ephemeral verifier sandbox.
    Test,
}

/// The per-instance operational posture of a redis instance — its durability,
/// eviction, and auth shape. A pure value object of the provisioning model.
/// This is the unit the R2 verify check reads back via `CONFIG GET` and
/// compares against the model; the policy mismatch that fills the state AOF is
/// exactly #1268 / #1270.
///
/// `requires_auth` is a **posture flag, never the secret**: a declarative
/// manifest committed to `provisioning/` must not embed the redis password. The
/// password value is owned by `configuration.md ## RedisConfig` (its `url` may
/// embed it) and injected at bring-up; this declares only *whether* auth is
/// required.
///
/// See `specs/concepts/provisioning.md ## RedisPolicy`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RedisPolicy {
    /// `true` when the instance appends to an on-disk AOF (durable). The state
    /// instance is `true`; the cache and test instances are `false`.
    pub appendonly: bool,
    /// Memory ceiling, e.g. `4gb` (state) or `8gb` (sccache). `None` for the
    /// save-nothing test instance, which sets no ceiling.
    pub maxmemory: Option<String>,
    /// Eviction policy, e.g. `noeviction` (state) or `allkeys-lru` (sccache).
    /// `None` for the test instance.
    pub maxmemory_policy: Option<String>,
    /// Whether the instance requires a password to connect — `true` for state,
    /// `false` for the cache and test instances. The secret itself is never
    /// stored here (see the type docs).
    pub requires_auth: bool,
}

/// One redis instance's desired state: which `role` it plays, its container
/// `name`, the optional `host_port` it is published on, the `container_port`
/// it listens on, and its `policy`. A pure value object of the provisioning
/// model.
///
/// `host_port` is `None` for the sccache instance, which `agentry-net-up`
/// attaches to the network DNS-only with no host mapping. The connection
/// details (URL, credentials, timeouts) are delegated to
/// `configuration.md ## RedisConfig`; this declares the desired *instance*
/// shape, not a parallel connection type.
///
/// See `specs/concepts/provisioning.md ## RedisInstance`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RedisInstance {
    /// Which of the three separate instances this is.
    pub role: RedisRole,
    /// The container name, e.g. `agentry-dev-redis`.
    pub name: String,
    /// The host port the instance is published on, when it is published at all:
    /// `Some(6380)` for state, `Some(6381)` for test, `None` for the DNS-only
    /// sccache instance.
    pub host_port: Option<u16>,
    /// The port the instance listens on inside the container (always `6379`).
    pub container_port: u16,
    /// The instance's durability / eviction / auth posture.
    pub policy: RedisPolicy,
}

/// The podman network every spawned container joins, identified by `name`
/// (`agentry-net`). A pure value object of the provisioning model.
///
/// Inter-container DNS is provided by the network's aardvark-dns and verified
/// by the N1 check; the network identity is the only stored desired-state
/// field.
///
/// See `specs/concepts/provisioning.md ## NetworkSpec`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NetworkSpec {
    /// The podman network name, e.g. `agentry-net`.
    pub name: String,
}

/// The Meilisearch instance's desired state: the container `name`, the `image` to
/// run, the `host_port` it is published on, and the `container_port` it listens on.
/// A pure value object of the provisioning model.
///
/// The connection URL is delegated to `configuration.md ## MeiliConfig`
/// (`cfg.meili.url`); this declares the desired *instance* shape. `name` is the
/// substrate container name the `Provisioner` reconciles (`agentry-meilisearch`) —
/// the verify side reaches Meili by URL, but converge needs the container identity.
///
/// See `specs/concepts/provisioning.md ## MeiliManifest`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MeiliManifest {
    /// The substrate container name, e.g. `agentry-meilisearch`.
    pub name: String,
    /// The image to run, e.g. `getmeili/meilisearch:v1.10` (name-pinned today).
    pub image: ImageRef,
    /// The host port Meili is published on (`7700`).
    pub host_port: u16,
    /// The port Meili listens on inside the container (`7700`).
    pub container_port: u16,
}

/// The sccache compile-cache desired state: whether it is `enabled`, the
/// `key_prefix` its keys are namespaced under (`agentry`), and the
/// `redis_instance` it stores into (`RedisRole::Sccache`, the dedicated
/// `agentry-sccache-redis`). A pure value object of the provisioning model.
///
/// Delegates to `configuration.md ## SccacheConfig` (an empty struct today —
/// sccache is wired by convention); this declares the desired state, not a
/// parallel config type.
///
/// See `specs/concepts/provisioning.md ## SccacheSpec`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SccacheSpec {
    /// Whether the compile cache is enabled.
    pub enabled: bool,
    /// The key prefix sccache namespaces its redis keys under (`agentry`).
    pub key_prefix: String,
    /// Which redis instance backs the cache (`RedisRole::Sccache`).
    pub redis_instance: RedisRole,
}

/// The whole desired substrate as one declarative value — the aggregate root of
/// the provisioning model. It composes the leaf value objects: the `network`,
/// the redis trio (`redis`), `meili`, and `sccache`. A pure
/// value object: pure data, zero logic; the committed `provisioning/` manifest
/// files are its serialised form.
///
/// The redis trio is a list (one `RedisInstance` per `RedisRole`), not three
/// named fields: "exactly three, one per role, pairwise-distinct" is the
/// invariant the R3 verify check enforces behaviourally — the model declares,
/// the verify battery checks. The image set (`ImageManifest`) is deferred to
/// Phase 2 (the image pipeline) and joins as an additive field then.
///
/// See `specs/concepts/provisioning.md ## SubstrateSpec`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SubstrateSpec {
    /// The podman network every spawned container joins.
    pub network: NetworkSpec,
    /// The redis trio — one instance per `RedisRole`.
    pub redis: Vec<RedisInstance>,
    /// The image every redis instance runs (`docker.io/library/redis:7-alpine`).
    /// One image for the whole trio — they differ in policy, not in binary — so it
    /// lives on the spec rather than redundantly on each `RedisInstance`. The
    /// `Provisioner` runs each instance from it; the verify side never needed it
    /// (it connects by URL).
    pub redis_image: ImageRef,
    /// The Meilisearch instance.
    pub meili: MeiliManifest,
    /// The sccache compile cache.
    pub sccache: SccacheSpec,
    /// The declared image-classes baked for the substrate (RFC §4/§5). The
    /// committed manifest declares three — `localhost/agentry-agent`,
    /// `localhost/agentry-toolchain`, `localhost/agentry-ra-query` — each a
    /// multi-stage bake embedding gitea-sourced Rust binaries
    /// (`specs/concepts/provisioning.md ## ImageManifest`). `#[serde(default)]`
    /// so a manifest with no `images` key still deserialises.
    #[serde(default)]
    pub images: Vec<ImageManifest>,
}

/// One baked image-class's declarative recipe (RFC §4/§5): the `base` image it
/// builds *from*, the `package_manager` used to install `packages` into it, the
/// `bootstrap_commands` run during the bake, and the image it `produces` (the
/// identity roles reference and the I1 verify check pins). Pure declarative data
/// — the bake logic that consumes it is deferred (RFC §15.3). It replaces the
/// dropped spawn-time `binaries` / `extra_bootstrap` / `package_manager`:
/// spawn-time package install is eliminated (RFC §5), so a spawn brings up a
/// baked image and customises with code only.
///
/// See `specs/concepts/provisioning.md ## ImageManifest`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImageManifest {
    /// The pinned base image the class builds *from* (debian-slim today).
    pub base: ImageRef,
    /// The package manager the bake uses to install `packages`.
    pub package_manager: PackageManager,
    /// The OS packages installed into the image-class at bake time.
    pub packages: Vec<String>,
    /// Extra build steps run during the bake.
    pub bootstrap_commands: Vec<String>,
    /// The image this class *produces* — its `name` (what roles reference), and,
    /// once baked, its pinned content `Digest`. The I1 verify check inspects the
    /// running image of this `name` and compares its digest against this pin;
    /// digest-absent (not yet baked) is `Degraded`, not `Fail`.
    pub produces: ImageRef,
    /// The embedded tools whose `tool --version` the I2 smoke-fence runs *inside*
    /// the produced image to prove they link against its libc (the glibc trap).
    /// A representative set of the baked binaries, not necessarily every package;
    /// an empty list declares no smoke check for the class.
    pub smoke_tools: Vec<String>,
    /// An optional multi-stage builder recipe (RFC §5). When set, the bake emits
    /// a `FROM <builder.image> AS build` stage that compiles the embedded
    /// binaries, and the runtime stage copies `builder.artifacts` out of it —
    /// the shape the slim `agent` class uses to embed `cfdb`/`graph-specs`
    /// without shipping a toolchain in the runtime. Unset bakes single-stage
    /// (today's path), so a manifest predating this field round-trips.
    /// `#[serde(default)]` keeps the key omittable under `deny_unknown_fields`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub builder: Option<BuilderRecipe>,
}

/// The builder-stage recipe of a multi-stage image bake (RFC §5). When an
/// [`ImageManifest`] declares a `builder`, the bake emits a `FROM <image> AS
/// build` stage that runs `steps`, then the runtime stage copies each
/// `artifacts` path out of it (`COPY --from=build`). The slim runtime base ships
/// no toolchain, so the embedded binaries are compiled in this builder stage —
/// debian-based and forward-glibc-compatible to the runtime, so a binary built
/// here links there (the post-bake I2 `--version` smoke-fence proves it).
///
/// The `steps` fetch their private gitea source **in-image** via a pinned
/// `cargo install --git` (the `ra-query-binary` doctrine, RFC §5 / `justfile:33-71`):
/// the adapter enables the git-CLI fetch and supplies `GITEA_TOKEN` as a BuildKit
/// build-secret mounted per step, so the token authenticates the clone yet **never
/// enters an image layer or `podman inspect`** (RFC §6.1). No host-side clone — the
/// bake is reproducible from a clean machine, retiring the host binary-cache. The
/// recipe carries the *recipe* (the `cargo install --git` command referencing
/// `${GITEA_TOKEN}` symbolically) — never a credential value.
///
/// See `specs/concepts/provisioning.md ## BuilderRecipe`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BuilderRecipe {
    /// The builder-stage base image (a toolchain image, e.g. `rust:1.96`) the
    /// embedded binaries compile inside. Debian-based and forward-glibc-
    /// compatible to the runtime `base`, so a binary built here links there.
    pub image: ImageRef,
    /// The build steps run in the builder stage, one `RUN` each — e.g. a pinned
    /// `cargo install --git https://oauth2:${GITEA_TOKEN}@<gitea>/<repo>.git --rev
    /// <pin> --root /usr/local --locked <pkg>` per tool. The adapter mounts
    /// `${GITEA_TOKEN}` as a build-secret; the step references it symbolically, so
    /// the recipe holds no credential value.
    pub steps: Vec<String>,
    /// The builder-stage paths the runtime stage copies out (`COPY --from=build
    /// <path> <path>`) — the produced binaries, never the toolchain itself.
    pub artifacts: Vec<String>,
}

/// The package-manager flavour a bake step (or, transitionally, spawn-time install) invokes.
/// `Apk` targets Alpine images; `Apt` targets Debian/Ubuntu images. A closed enum — never a
/// `String`. Donated from the registry bounded context per RFC §5 (spawn-time install drops
/// after bake; surviving meaning is bake-time, owned by Provisioning).
///
/// See `specs/concepts/provisioning.md ## PackageManager`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum PackageManager {
    /// Alpine — `apk add --no-cache <packages>`.
    Apk,
    /// Debian/Ubuntu — `apt-get update && apt-get install -y <packages>`.
    Apt,
}

/// Supporting member types of the Workload family — the closed-set lifecycle
/// vocabularies and per-member sub-records the `Workload` arms compose.
///
/// Each item here is a rich type (an enum over a closed set, never a `bool` or a
/// `String`; a small record, never a tuple), but each is a supporting **member**
/// of its owning spec concept (`## ServiceSpec` / `## BatchSpec` / `## ContainerSpec`
/// / `## Volume`), not a concept in its own right — so none carries a `##` heading
/// in `specs/concepts/`. They live inside this `pub mod` precisely because the
/// graph-specs rust reader parses only **top-level** `pub` items at file root and
/// explicitly ignores declarations nested in a `pub mod foo { … }`
/// (`specs/dialect.md ## What the Rust reader ignores`); nesting them keeps them
/// public and richly typed without minting an un-headed concept. The Captain owns
/// whether any of these ever graduates to its own top-level concept.
pub mod workload {
    use super::{ContainerProbe, ContainerSpec, ImageRef, Volume};
    use schemars::JsonSchema;
    use serde::{Deserialize, Serialize};

    /// How a `Service` member container is restarted when it exits — a closed set
    /// (member of `## ServiceSpec`). The restart vocabulary a standing workload
    /// declares; the backend realises it natively (a podman `--restart` policy, a
    /// K8s `restartPolicy`). Lives only on the `Service` arm — a `Batch` has no
    /// restart policy (a crashed batch is a brief outcome, not something to
    /// restart), so the field's absence on `BatchSpec` makes that invariant
    /// structural.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub enum RestartPolicy {
        /// Always restart the container when it exits, for any reason.
        Always,
        /// Restart only on a non-zero exit.
        OnFailure,
        /// Never restart — a one-shot member of a standing unit.
        Never,
    }

    /// When a `Batch` is considered complete — a closed set (member of
    /// `## BatchSpec`). Judged over the **primary member only**: the co-scheduled
    /// non-primary members (a long-running server such as ra-query that never
    /// exits on its own) are EXCLUDED from this judgement and torn down when the
    /// unit completes (see `## BatchSpec`). `AllSucceed` is run-to-completion (the
    /// primary exits zero); `AnySucceeds` completes the unit as soon as the
    /// primary succeeds. Lives only on the `Batch` arm — a `Service` does not
    /// "finish".
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub enum Completion {
        /// The unit completes when the primary member exits successfully (the
        /// co-scheduled non-primary members are excluded — they never exit on
        /// their own and would otherwise stall the unit forever).
        AllSucceed,
        /// The unit completes as soon as the primary member exits successfully.
        AnySucceeds,
    }

    /// What a `Batch` does when a member fails — a closed set (member of
    /// `## BatchSpec`). `Fail` records the brief outcome (a crashed batch is a
    /// brief outcome); `Retry { max }` re-runs the failed member up to a bounded
    /// count before failing the unit. Lives only on the `Batch` arm.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub enum OnFailure {
        /// Fail the whole unit — the crash is the brief outcome.
        Fail,
        /// Re-run the failed member up to `max` times before failing the unit.
        Retry {
            /// The maximum number of re-runs before the unit fails.
            max: u32,
        },
    }

    /// A declared environment binding on a member container (member of
    /// `## ContainerSpec`) — either a literal `Value` declared inline in the
    /// role/topology data, or a `From` reference the render seam resolves (a
    /// secret name, an endpoint key) at render time. A rich enum, never a
    /// stringly-typed `"$REF"` convention: the two cases are distinct kinds, not
    /// two readings of one string.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub enum EnvValue {
        /// A literal value declared inline in the role/topology data.
        Value(String),
        /// A reference resolved at render time (a secret name, an endpoint key).
        From(String),
    }

    /// A declared key/value environment entry on a member container (member of
    /// `## ContainerSpec`) — a `key` bound to an `EnvValue`. A small record rather
    /// than a bare tuple so the wire form names its parts.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub struct EnvEntry {
        /// The environment variable name.
        pub key: String,
        /// The value bound to it — literal or render-resolved.
        pub value: EnvValue,
    }

    /// A declared mount of a named `Volume` into a member container (member of
    /// `## ContainerSpec`) — the named `volume` at a `path`, read-only or
    /// read-write. A member declares "mount the `workspace` volume at `/workspace`
    /// read-only" by name and path; mount-versus-clone is the source's concern
    /// (`VolumeSource`), not the mounting container's. **Distinct from the
    /// substrate `MountSpec`** (a host→container bind by absolute paths): a
    /// `VolumeMount` references a named unit-scoped `Volume`, never a host path.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub struct VolumeMount {
        /// The name of the unit-scoped `Volume` this mounts.
        pub volume: String,
        /// The container path the volume is mounted at.
        pub path: String,
        /// If `true`, the mount is read-only. Defaults to `false` (read-write).
        #[serde(default)]
        pub readonly: bool,
    }

    /// An optional resource request on a member container (member of
    /// `## ContainerSpec`) — the CPU (`cpu_millis`) and memory (`memory_mib`) the
    /// backend reserves; both optional, so a member may request neither.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub struct ResourceRequest {
        /// The requested CPU in millicores (e.g. `500` = half a core). `None`
        /// requests none.
        #[serde(default)]
        pub cpu_millis: Option<u32>,
        /// The requested memory in MiB. `None` requests none.
        #[serde(default)]
        pub memory_mib: Option<u32>,
    }

    /// The declared form a [`ContainerSpec`](super::ContainerSpec) is *substituted*
    /// from — the argument bundle of the sole constructor
    /// [`ContainerSpec::from_declared`](super::ContainerSpec::from_declared), and the
    /// container's wire form (its hand-written serde routes declared JSON through
    /// `from_declared`, exactly as `Digest`'s serde routes through `Digest::parse`).
    ///
    /// This is a supporting member of `## ContainerSpec`, **not** the render seam's
    /// public declared form (a later slice owns that, if it is needed at all). It is a
    /// transparent data carrier: the construction *monopoly* lives on `ContainerSpec`
    /// (private fields + sole constructor), so this declared carrier is free to be a
    /// plain public-field record. It is nested here, so graph-specs assigns it no
    /// concept heading.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub struct DeclaredContainerSpec {
        /// The unit-scoped member identity — the name a `Batch` designates its
        /// `primary` by and the backend names this member's container off
        /// `(unit, member)`. The sole wire-in carrier for `ContainerSpec.name`:
        /// the hand-written serde routes through this field, so without it the
        /// identity silently fails to round-trip.
        pub name: String,
        /// The image the container runs.
        pub image: ImageRef,
        /// The command (and arguments) the container runs.
        #[serde(default)]
        pub command: Vec<String>,
        /// The declared environment bindings (literal or render-resolved).
        #[serde(default)]
        pub env: Vec<EnvEntry>,
        /// The volumes the container mounts, by name at a path.
        #[serde(default)]
        pub volume_mounts: Vec<VolumeMount>,
        /// The ports the container exposes.
        #[serde(default)]
        pub ports: Vec<u16>,
        /// The declared readiness probes.
        #[serde(default)]
        pub container_probes: Vec<ContainerProbe>,
        /// The optional resource request.
        #[serde(default)]
        pub resources: Option<ResourceRequest>,
    }

    /// The declared form a [`BatchSpec`](super::BatchSpec) is constructed from — the
    /// argument carrier of the validating constructor
    /// [`BatchSpec::new`](super::BatchSpec::new) and the `Batch`'s wire form (its
    /// hand-written serde routes declared JSON through `new`, so deserializing an invalid
    /// aggregate — a `primary` naming no member — is rejected). A supporting member of
    /// `## BatchSpec`: a transparent data carrier whose construction monopoly lives on
    /// `BatchSpec` (private fields + the sole validating constructor), so this carrier is
    /// free to be a plain public-field record. Nested here, so graph-specs assigns it no
    /// concept heading.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    pub struct DeclaredBatchSpec {
        /// The identity of the per-brief unit.
        pub name: String,
        /// The unit's member containers — a uniform list; the `primary` is one of them.
        pub members: Vec<ContainerSpec>,
        /// The name of the primary member (must match one member's `name`).
        pub primary: String,
        /// The unit-scoped volumes the members mount by name.
        #[serde(default)]
        pub volumes: Vec<Volume>,
        /// When the unit is considered complete.
        pub completion: Completion,
        /// What the unit does when a member fails.
        pub on_failure: OnFailure,
    }
}

/// The aggregate root of the declarative workload model — an orchestrator-agnostic
/// declared unit of co-scheduled containers sharing a network and volumes (RFC §4).
/// An **enum over per-kind specs sharing a value-object kernel**, never a struct with
/// a `kind` discriminant: `Service(ServiceSpec)` for the standing, reconciled-to-stay-up
/// unit, and `Batch(BatchSpec)` for the run-to-completion unit. The enum-per-variant
/// shape makes per-kind invariants **structural, not reconcile-time** — a `Batch`
/// cannot carry a restart policy and a `Service` cannot carry completion semantics
/// because the type that would hold them does not exist on that arm, so a `Workload`
/// whose fields contradict its kind is *unrepresentable*. The aggregate's identity is
/// its `name` (exposed by [`Workload::name`]). A pure value object of the provisioning
/// model.
///
/// The variants are **externally tagged** on the wire (`{"service": { … }}` /
/// `{"batch": { … }}`) rather than internally tagged — internal tagging
/// (`#[serde(tag = "kind")]`) does not compose with the `deny_unknown_fields` the
/// member specs carry (dry-run §15 model finding), so external tagging is the
/// faithful wire form.
///
/// See `specs/concepts/provisioning.md ## Workload`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Workload {
    /// The standing, reconciled-to-stay-up arm.
    Service(ServiceSpec),
    /// The run-to-completion arm.
    Batch(BatchSpec),
}

impl Workload {
    /// The aggregate's identity — the `name` of whichever arm this is. The
    /// `Workload`'s identity is its `name`; both arms carry one.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Workload::Service(s) => &s.name,
            Workload::Batch(b) => b.name(),
        }
    }
}

/// The `Service` arm's spec — a standing workload, reconciled to stay up (RFC §4).
/// Carries the shared container kernel (`container`, a `ContainerSpec`; plus the
/// unit-scoped `volumes`) and a stable `name` identity, a `restart` policy, and a
/// `replicas` count, and **no completion semantics** (a `Service` does not "finish").
/// Maps to a StatefulSet / Deployment (K3s), a `service` job (Nomad), or a
/// restart-policy container (podman). The durable substrate declares here — the redis
/// trio, meili, and the network attach are `Service` workloads. A pure value object of
/// the provisioning model.
///
/// See `specs/concepts/provisioning.md ## ServiceSpec`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ServiceSpec {
    /// The stable identity of the standing unit.
    pub name: String,
    /// The member container kernel.
    pub container: ContainerSpec,
    /// The unit-scoped volumes the members mount by name.
    #[serde(default)]
    pub volumes: Vec<Volume>,
    /// How a member container is restarted when it exits.
    pub restart: workload::RestartPolicy,
    /// The desired number of replicas the backend reconciles to keep up.
    pub replicas: u32,
}

/// The `Batch` arm's spec — a run-to-completion workload (RFC §4). Carries a uniform list
/// of `members` (each a `ContainerSpec` — every entry the same kind of thing), the name of
/// the `primary` member, the unit-scoped `volumes`, a stable `name`, and **completion** and
/// **on-failure** semantics, and **no restart policy or replica count** — a crashed `Batch`
/// is a brief outcome, not something to restart. Maps to a Job (K3s), a `batch` job (Nomad),
/// or a `podman run` + await (podman). The coder container together with its ra-query member
/// is **one `Batch`**. A pure value object of the provisioning model.
///
/// **Uniform members, one primary.** There is no `container` / `sidecars` split: every
/// member is a `ContainerSpec`, and the only per-member distinction is which one is the
/// `primary` — the member the daemon feeds the brief bundle to and reads agent events from.
/// `completion` / `on_failure` describe the **primary's** exit; the non-primary members are
/// **co-scheduled infrastructure** (a long-running server such as ra-query that never exits
/// on its own), excluded from the completion judgement and torn down when the primary
/// completes. That is a *property of not being the primary*, not a separate member type —
/// the one invariant the old split carried ("only the primary's exit is the brief outcome;
/// non-primary members are torn down on its completion") transfers intact.
///
/// **`primary` validity is a domain invariant.** A `BatchSpec` whose `primary` names no
/// member is an invalid aggregate, caught at **construction**: [`BatchSpec::new`] is the
/// monopolistic validating constructor (mirroring [`ContainerSpec::from_declared`]),
/// returning [`BatchSpecError::PrimaryNotFound`] when `primary` matches no member's `name`.
/// The fields are private and the hand-written serde routes declared JSON **through**
/// `new`, so the validation fires on malformed seed deserialization and an invalid value is
/// never representable. The render seam always succeeds (it builds the members and sets the
/// primary name itself).
///
/// See `specs/concepts/provisioning.md ## BatchSpec`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchSpec {
    name: String,
    members: Vec<ContainerSpec>,
    primary: String,
    volumes: Vec<Volume>,
    completion: workload::Completion,
    on_failure: workload::OnFailure,
}

impl BatchSpec {
    /// Construct a validated `BatchSpec` — the SOLE constructor, the type-level half of the
    /// primary-names-a-member invariant. Returns [`BatchSpecError::PrimaryNotFound`] when
    /// `primary` does not match the `name` of any entry in `members`. Mirrors
    /// [`ContainerSpec::from_declared`] as the one way in (the hand-written serde routes
    /// declared JSON through it).
    pub fn new(
        name: String,
        members: Vec<ContainerSpec>,
        primary: String,
        volumes: Vec<Volume>,
        completion: workload::Completion,
        on_failure: workload::OnFailure,
    ) -> Result<Self, BatchSpecError> {
        if !members.iter().any(|m| m.name() == primary) {
            return Err(BatchSpecError::PrimaryNotFound { name: primary });
        }
        Ok(Self {
            name,
            members,
            primary,
            volumes,
            completion,
            on_failure,
        })
    }

    /// The identity of the per-brief unit.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The unit's member containers — a uniform list; the `primary` is one of them.
    #[must_use]
    pub fn members(&self) -> &[ContainerSpec] {
        &self.members
    }

    /// The name of the primary member — the run-to-completion unit whose exit is the brief
    /// outcome. Guaranteed to match a member's `name` (the constructor invariant).
    #[must_use]
    pub fn primary(&self) -> &str {
        &self.primary
    }

    /// The primary member container — the entry whose `name` is `primary`. Always `Some`
    /// for a constructed `BatchSpec`; the `Option` avoids a panic path in the leaf.
    #[must_use]
    pub fn primary_member(&self) -> Option<&ContainerSpec> {
        self.members.iter().find(|m| m.name() == self.primary)
    }

    /// The unit-scoped volumes the members mount by name.
    #[must_use]
    pub fn volumes(&self) -> &[Volume] {
        &self.volumes
    }

    /// When the unit is considered complete.
    #[must_use]
    pub fn completion(&self) -> workload::Completion {
        self.completion
    }

    /// What the unit does when a member fails.
    #[must_use]
    pub fn on_failure(&self) -> workload::OnFailure {
        self.on_failure
    }
}

impl Serialize for BatchSpec {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // Wire form IS the declared carrier — project to it and serialise that.
        workload::DeclaredBatchSpec::from(self.clone()).serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for BatchSpec {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // Declared JSON is the only wire path in, and it lands through the sole validating
        // constructor — an invalid aggregate is rejected as a deserialization error.
        let declared = workload::DeclaredBatchSpec::deserialize(deserializer)?;
        BatchSpec::try_from(declared).map_err(de::Error::custom)
    }
}

impl JsonSchema for BatchSpec {
    fn schema_name() -> String {
        "BatchSpec".to_string()
    }

    fn json_schema(gen: &mut schemars::gen::SchemaGenerator) -> schemars::schema::Schema {
        // Wire form is the declared carrier.
        workload::DeclaredBatchSpec::json_schema(gen)
    }
}

impl TryFrom<workload::DeclaredBatchSpec> for BatchSpec {
    type Error = BatchSpecError;

    fn try_from(d: workload::DeclaredBatchSpec) -> Result<Self, Self::Error> {
        BatchSpec::new(
            d.name,
            d.members,
            d.primary,
            d.volumes,
            d.completion,
            d.on_failure,
        )
    }
}

impl From<BatchSpec> for workload::DeclaredBatchSpec {
    fn from(b: BatchSpec) -> Self {
        workload::DeclaredBatchSpec {
            name: b.name,
            members: b.members,
            primary: b.primary,
            volumes: b.volumes,
            completion: b.completion,
            on_failure: b.on_failure,
        }
    }
}

/// The error a [`BatchSpec`] construction returns when the declared aggregate is invalid
/// (RFC-uniform-workload-members §2). Today its sole case is `PrimaryNotFound` — a `primary`
/// name matching no member — the structural enforcement of the primary-names-a-member
/// invariant at construction / deserialization time. A domain error of the provisioning
/// model.
///
/// See `specs/concepts/provisioning.md ## BatchSpecError`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BatchSpecError {
    /// The `primary` name matched no member's `name`.
    PrimaryNotFound {
        /// The primary name that matched no member.
        name: String,
    },
}

impl fmt::Display for BatchSpecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BatchSpecError::PrimaryNotFound { name } => {
                write!(f, "primary `{name}` names no member of the batch")
            }
        }
    }
}

impl std::error::Error for BatchSpecError {}

/// A member container of a `Workload` (RFC §4) — the shared kernel both arms compose: a
/// unit-scoped `name` (the member identity a `Batch` designates its `primary` by), an
/// `image` (`ImageRef`), a `command`, `env` (declared key/values or render-resolved
/// references), `volume_mounts` (a `Volume` named at a path, read-only or read-write),
/// `ports`, `container_probes` (a list of `ContainerProbe`), and optional `resources`.
/// The image-free domain `RoleSpec` resolves *into* a `ContainerSpec` at render time
/// (the render seam, a later slice). A sidecar is a member `ContainerSpec` of a `Batch`,
/// declared in role/topology data. A pure value object of the provisioning model.
///
/// **Construction is monopolistic** — the type-level half of the substitute-never-infer
/// fence (`INV-provisioning-renderer-substitutes-not-infers`). Its fields are PRIVATE and
/// the **sole** constructor is [`ContainerSpec::from_declared`]; there is no field-by-field
/// public construction and no second public constructor. The hand-written `Serialize` /
/// `Deserialize` round-trip the declared JSON form **through** `from_declared`, exactly as
/// `Digest`'s serde routes through `Digest::parse` — so deserialising declared data is the
/// only wire path in, and it lands through the one constructor. This makes fabricating a
/// `ContainerSpec` with *inferred* (rather than substituted) field values impossible at
/// compile time, strictly stronger than `pub(crate)` and closing both in-crate and
/// out-of-crate construction with no separate cfdb rule. This mirrors the proven in-leaf
/// `Digest` pattern (private fields + a sole validating constructor + hand-serde). The
/// render seam (a later slice) *calls* this constructor; it does not own it.
///
/// See `specs/concepts/provisioning.md ## ContainerSpec`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContainerSpec {
    name: String,
    image: ImageRef,
    command: Vec<String>,
    env: Vec<workload::EnvEntry>,
    volume_mounts: Vec<workload::VolumeMount>,
    ports: Vec<u16>,
    container_probes: Vec<ContainerProbe>,
    resources: Option<workload::ResourceRequest>,
}

impl ContainerSpec {
    /// Construct a [`ContainerSpec`] by **substituting** a declared container — the SOLE
    /// constructor, the type-level half of `INV-provisioning-renderer-substitutes-not-infers`.
    /// There is no field-by-field construction and no second public constructor: a declared
    /// container is the only thing a `ContainerSpec` is ever built from (the renderer
    /// substitutes declared data, never infers structure). Mirrors `Digest::parse` as the one
    /// way in.
    #[must_use]
    pub fn from_declared(declared: workload::DeclaredContainerSpec) -> Self {
        Self {
            name: declared.name,
            image: declared.image,
            command: declared.command,
            env: declared.env,
            volume_mounts: declared.volume_mounts,
            ports: declared.ports,
            container_probes: declared.container_probes,
            resources: declared.resources,
        }
    }

    /// The unit-scoped member identity — the name a `Batch` designates its `primary` by and
    /// the backend names this member's container off `(unit, member)`.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The image the container runs.
    #[must_use]
    pub fn image(&self) -> &ImageRef {
        &self.image
    }

    /// The command (and arguments) the container runs.
    #[must_use]
    pub fn command(&self) -> &[String] {
        &self.command
    }

    /// The declared environment bindings.
    #[must_use]
    pub fn env(&self) -> &[workload::EnvEntry] {
        &self.env
    }

    /// The volumes the container mounts, by name at a path.
    #[must_use]
    pub fn volume_mounts(&self) -> &[workload::VolumeMount] {
        &self.volume_mounts
    }

    /// The ports the container exposes.
    #[must_use]
    pub fn ports(&self) -> &[u16] {
        &self.ports
    }

    /// The declared readiness probes.
    #[must_use]
    pub fn container_probes(&self) -> &[ContainerProbe] {
        &self.container_probes
    }

    /// The optional resource request, if one is declared.
    #[must_use]
    pub fn resources(&self) -> Option<&workload::ResourceRequest> {
        self.resources.as_ref()
    }

    /// Project this `ContainerSpec` back to its declared form — the inverse of
    /// [`from_declared`](ContainerSpec::from_declared), used by the hand-written
    /// `Serialize` so the wire form is exactly the declared carrier.
    fn to_declared(&self) -> workload::DeclaredContainerSpec {
        workload::DeclaredContainerSpec {
            name: self.name.clone(),
            image: self.image.clone(),
            command: self.command.clone(),
            env: self.env.clone(),
            volume_mounts: self.volume_mounts.clone(),
            ports: self.ports.clone(),
            container_probes: self.container_probes.clone(),
            resources: self.resources.clone(),
        }
    }
}

impl Serialize for ContainerSpec {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // Wire form IS the declared carrier — project to it and serialise that.
        self.to_declared().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ContainerSpec {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // Declared JSON is the only wire path in, and it lands through the sole
        // constructor — exactly as `Digest`'s `Deserialize` routes through `Digest::parse`.
        let declared = workload::DeclaredContainerSpec::deserialize(deserializer)?;
        Ok(ContainerSpec::from_declared(declared))
    }
}

impl JsonSchema for ContainerSpec {
    fn schema_name() -> String {
        "ContainerSpec".to_string()
    }

    fn json_schema(gen: &mut schemars::gen::SchemaGenerator) -> schemars::schema::Schema {
        // Wire form is the declared carrier.
        workload::DeclaredContainerSpec::json_schema(gen)
    }
}

/// A named, unit-scoped volume of a `Workload` (RFC §4) — members mount it **by name**
/// at a path, read-only or read-write. Mount-versus-clone is the **source's** concern
/// (`VolumeSource`), not the mounting container's: a member declares the mount without
/// knowing whether the backend realises the source as a host bind, a git-sync
/// init-container, or a PVC. A pure value object of the provisioning model.
///
/// See `specs/concepts/provisioning.md ## Volume`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Volume {
    /// The unit-scoped name members mount this volume by.
    pub name: String,
    /// The strategy by which the backend realises the volume.
    pub source: VolumeSource,
}

/// The strategy by which a `Volume` is realised, chosen by the backend (RFC §4) — a rich
/// enum, never a bool or a bare path. `GitClone { target_repo, sha, branch }` is the
/// workspace (the `(repo_url, base_branch)` tuple lifted to declared data; realised as a
/// bind-of-worktree on podman or a git-sync init-container + `emptyDir` on K3s).
/// `HostBind { host_path }` is **podman-local only** — a multi-host backend may return a
/// not-supported outcome for it. `Persistent { id }` is stateful storage (maps to a PVC;
/// `Service`-arm only). `Empty` is scratch — the absence of a declared workspace, not a
/// failure. A pure value object of the provisioning model.
///
/// **Distinct from `repo_materialization`**: that produces a content-addressed code
/// snapshot consumed by the anchor resolver / cfdb; `GitClone` declares the *workspace
/// volume source* for an agent container, consumed by the coder — distinct outputs,
/// consumers, and lifecycles, not two resolvers of one concept.
///
/// See `specs/concepts/provisioning.md ## VolumeSource`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VolumeSource {
    /// The workspace — a git checkout of `target_repo` at `sha` on `branch`.
    GitClone {
        /// The repository the workspace is cloned from.
        target_repo: String,
        /// The commit the workspace is checked out at.
        sha: String,
        /// The branch the workspace tracks.
        branch: String,
    },
    /// A host-path bind — **podman-local only; meaningful on a single host.**
    HostBind {
        /// The absolute host path bound into the volume.
        host_path: String,
    },
    /// Stateful storage (the redis AOF) — maps to a PVC; `Service`-arm only.
    Persistent {
        /// The stable identity of the persistent volume.
        id: String,
    },
    /// Scratch — the absence of a declared workspace, not a failure.
    Empty,
}

/// A member container's declared readiness check (RFC §4) — `Tcp`, `Http { path }`, or
/// `Exec`, each with a `timeout_secs` and a `retries` count. Run **natively** by a real
/// backend (K3s / Nomad readiness gates); the podman backend runs agentry's own readiness
/// loop against it. An `Http { path: /mcp }` probe is the structural fix for #2004 (a
/// sidecar *up* but MCP-dead). **Renamed from `Probe`** to avoid colliding with the
/// provisioning engine's `*Probe` verify-battery port family (`RedisProbe` / `NetworkProbe`
/// / `ImageProbe`) — a within-context homonym the dialect would otherwise flag. A rich enum
/// over the probe kind, never a bool or a stringly-typed kind. A pure value object of the
/// provisioning model.
///
/// See `specs/concepts/provisioning.md ## ContainerProbe`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ContainerProbe {
    /// A TCP-connect probe — readiness is an accepted connection.
    Tcp {
        /// How long one attempt waits before timing out, in seconds.
        timeout_secs: u64,
        /// How many attempts before the probe is judged failed.
        retries: u32,
    },
    /// An HTTP probe against `path` — readiness is a successful response (the
    /// `path: /mcp` form closes #2004).
    Http {
        /// The HTTP path probed for readiness.
        path: String,
        /// How long one attempt waits before timing out, in seconds.
        timeout_secs: u64,
        /// How many attempts before the probe is judged failed.
        retries: u32,
    },
    /// An in-container command probe — readiness is a zero exit.
    Exec {
        /// How long one attempt waits before timing out, in seconds.
        timeout_secs: u64,
        /// How many attempts before the probe is judged failed.
        retries: u32,
    },
}
