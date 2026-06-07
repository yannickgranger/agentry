//! TaskShape — typed classification of a brief by authoring intent.
//!
//! Captain-facing enum: the brief author declares which task shape they
//! scoped. Drives the contract-required predicate at intake (via requires_contract at line 38, consumed at crates/orchestrator-runtime/src/intake_validation.rs:8)
//! and seeds the vocabulary the topology catalog draws from. The daemon
//! consumes a derived `ValidatorPipeline` produced by
//! `From<TaskShape> for ValidatorPipeline`; see `pipeline.rs`.
//!
//! Renamed from `BriefKind` by B2.5 of the captain-doctrine work to
//! resolve a name collision with the validator-pipeline enum. File path
//! preserved for git-history continuity from B2.

use crate::contract::AnchorKind;
use serde::{Deserialize, Serialize};

/// Task-shape classification of a brief. Authored by the brief submitter;
/// future slices key contract requirements and topology selection off this.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TaskShape {
    TrivialDoc,
    TrivialMechanical,
    Mechanical,
    BugFix,
    Feature,
    Migration,
    Portage,
    Sweep,
    Triage,
}

impl TaskShape {
    /// Whether a brief of this kind requires a typed Contract at intake.
    ///
    /// Match is exhaustive over all variants on purpose: adding a future
    /// variant must force a deliberate contract-requirement decision; a
    /// wildcard arm would let new variants silently default.
    ///
    /// NOT anchor-derivable: `Mechanical`, `Portage`, `Sweep`, and `Triage`
    /// require a contract but no anchor — they have 5 live callers
    /// (`captain.rs`, `brief_sequencer.rs`) and stay standalone.
    #[must_use]
    pub fn requires_contract(self) -> bool {
        match self {
            TaskShape::TrivialDoc | TaskShape::TrivialMechanical => false,
            TaskShape::Mechanical
            | TaskShape::BugFix
            | TaskShape::Feature
            | TaskShape::Migration
            | TaskShape::Portage
            | TaskShape::Sweep
            | TaskShape::Triage => true,
        }
    }

    /// The `AnchorKind`s a brief of this shape must have covered by at least
    /// one topology role (via `AgentRole.verified_anchor_kinds`). Empty slice
    /// means no anchor coverage is required.
    ///
    /// Match is exhaustive over all variants on purpose: adding a future
    /// variant must force a deliberate coverage decision.
    #[must_use]
    pub fn required_anchor_kinds(self) -> &'static [AnchorKind] {
        match self {
            TaskShape::BugFix | TaskShape::Feature | TaskShape::Migration => {
                &[AnchorKind::Behavior]
            }
            TaskShape::TrivialDoc
            | TaskShape::TrivialMechanical
            | TaskShape::Mechanical
            | TaskShape::Portage
            | TaskShape::Sweep
            | TaskShape::Triage => &[],
        }
    }

    /// Whether a brief of this kind must prove behavior against real
    /// infrastructure — i.e. carry at least one Behavior anchor.
    ///
    /// Thin derivation of [`required_anchor_kinds`]: true iff `Behavior` is
    /// in the required set. Strictly stronger than [`requires_contract`].
    ///
    /// [`required_anchor_kinds`]: TaskShape::required_anchor_kinds
    /// [`requires_contract`]: TaskShape::requires_contract
    #[must_use]
    pub fn requires_behavior_anchor(self) -> bool {
        self.required_anchor_kinds().contains(&AnchorKind::Behavior)
    }
}
