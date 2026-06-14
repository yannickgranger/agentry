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
