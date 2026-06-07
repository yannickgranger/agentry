//! Contract — typed validation contract authored by the captain per brief.
//!
//! A contract declares what must be true after a brief lands. Each
//! `Assertion` is anchored either to a cfdb qname (verifiable structurally),
//! a graph-specs concept (verifiable as spec-conformance), or a behavior
//! target (verifiable against real infra). Assertions without an anchor are
//! rejected at parse time — the discriminator is mandatory by the enum's
//! shape, and `deny_unknown_fields` forbids stray top-level fields.
//!
//! Type schema. Brief integration (Brief.contract Option<Contract>),
//! captain CLI plumbing, and daemon intake validation (validate_brief_contract
//! + anchor_resolver) all consume this module as the single source of truth.

use crate::brief::BriefId;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::PathBuf;

/// Identifier for a single assertion within a contract (e.g. `"A1"`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AssertionId(pub String);

impl fmt::Display for AssertionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Payload-free discriminant of [`AssertionAnchor`]. Mirrors the variant names;
/// [`AssertionAnchor::kind`] is the single source of truth — the exhaustive
/// match forces a new `AnchorKind` variant in lockstep with every new
/// `AssertionAnchor` variant. `rename_all = "snake_case"` ensures wire names
/// equal `AssertionAnchor`'s `tag` values (`"cfdb"` / `"spec_concept"` /
/// `"behavior"`) so `verified_anchor_kinds: ["behavior"]` round-trips.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AnchorKind {
    Cfdb,
    SpecConcept,
    Behavior,
}

/// Where an assertion is grounded. Discriminated union: every assertion is
/// anchored to exactly one verifiable form. The `kind` discriminator is
/// emitted on the wire as `"cfdb"`, `"spec_concept"`, or `"behavior"`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AssertionAnchor {
    /// A cfdb qname that must resolve in the workspace's cfdb keyspace.
    Cfdb { qname: String },
    /// A section in `specs/concepts/` that must resolve via graph-specs.
    ///
    /// `path` is the **full repo-relative path** (e.g.
    /// `specs/concepts/brief_contract.md`) — the canonical form every emitter
    /// (`captain_ground`, briefs) uses. The resolver normalizes it against the
    /// materialized `specs/concepts` snapshot dir.
    SpecConcept { path: PathBuf, section: String },
    /// A behavioral claim verified **semantically** against the brief's diff
    /// by a cheap-model verifier (`behavior-anchor-verifier`). The anchor
    /// carries only a prose description of the behavior the brief must test;
    /// the verifier reads the diff and judges whether a test exercising that
    /// behavior is present. It deliberately carries no test path or name —
    /// those are syntactic and drift (the coder owns where the test lives and
    /// what it is called); only the behavior matters.
    /// See `specs/concepts/brief_contract.md::Behavior anchor verification`.
    Behavior {
        /// Prose description of the behavior the brief must add a test for.
        behavior: String,
    },
}

impl AssertionAnchor {
    /// Payload-free discriminant — which [`AnchorKind`] this anchor is.
    ///
    /// Exhaustive match: adding a new `AssertionAnchor` variant requires a
    /// corresponding `AnchorKind` variant to be added first.
    #[must_use]
    pub fn kind(&self) -> AnchorKind {
        match self {
            Self::Cfdb { .. } => AnchorKind::Cfdb,
            Self::SpecConcept { .. } => AnchorKind::SpecConcept,
            Self::Behavior { .. } => AnchorKind::Behavior,
        }
    }
}

/// One claim about post-brief state. Carries an id, a prose description,
/// and an anchor that grounds the claim in something verifiable.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Assertion {
    pub id: AssertionId,
    pub prose: String,
    pub anchor: AssertionAnchor,
}

/// Top-level container. A signed brief carries an optional Contract; this
/// brief introduces the type only — Brief integration is a later slice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contract {
    pub brief_id: BriefId,
    pub assertions: Vec<Assertion>,
    pub precursor_artifacts: Vec<PathBuf>,
}
