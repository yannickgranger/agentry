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

/// Where the agent runs. User picks; orchestrator adapts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum SubstrateClass {
    /// Rootless podman on the dev box. Default.
    #[default]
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

/// The ra-query sidecar's desired state: the `image` to run, the `mcp_port` it
/// serves the MCP endpoint on, and the `mcp_path` of that endpoint. A pure
/// value object of the provisioning model.
///
/// The sidecar's RAII Drop-kill *behaviour* is owned by
/// `spawner.md ## RaQuerySidecarGuard`; this is the declarative shape only.
///
/// See `specs/concepts/provisioning.md ## SidecarSpec`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SidecarSpec {
    /// The sidecar image to run.
    pub image: ImageRef,
    /// The port the sidecar serves its MCP endpoint on.
    pub mcp_port: u16,
    /// The path of the MCP endpoint, e.g. `/mcp`.
    pub mcp_path: String,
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
/// the redis trio (`redis`), `meili`, the `sidecar`, and `sccache`. A pure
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
    /// The ra-query sidecar.
    pub sidecar: SidecarSpec,
    /// The sccache compile cache.
    pub sccache: SccacheSpec,
    /// The declared image-classes baked for the substrate (RFC §4/§5). Empty
    /// until the bake pipeline declares them — the per-image-class taxonomy is
    /// deferred (RFC §15.3). `#[serde(default)]` so a manifest with no `images`
    /// key still deserialises (the committed Phase-1 manifest predates it).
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
