use serde::{Deserialize, Serialize};

/// The closed set of critical-problem classes that mandate operator escalation.
///
/// Doctrine-binding from CLAUDE.md ## HITL discipline. Closed: extending
/// this enum requires a doctrine PR updating that section.
///
/// Distinct from `EscalationMode` — see specs/concepts/must_decide_human.md.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum MustDecideHumanKind {
    /// An irreversible action on shared state is imminent.
    ///
    /// `detail` names the specific action (e.g. "force-push to main",
    /// "delete agentry:briefs:* keys"). Operator must confirm before the
    /// Captain proceeds; there is no standing approval.
    IrreversibleSharedStateAction { detail: String },

    /// The Captain is genuinely stuck after exhausting all discovery surfaces.
    ///
    /// At most one of the three optional fields will be `Some` — whichever
    /// surface gap caused the block. The Captain reports the blocker; the
    /// operator supplies the missing information, updates doctrine, or redirects.
    CaptainGenuinelyStuck {
        blocker_issue: Option<u64>,
        doctrine_ambiguity: Option<String>,
        missing_surface: Option<String>,
    },

    /// The received instruction conflicts with a safety rule or doctrine constraint.
    ///
    /// `instruction` is the verbatim text of the conflicting instruction.
    /// `doctrine_ref` cites the CLAUDE.md section or spec H2 that the
    /// instruction would violate. The Captain refuses and the operator
    /// decides whether to retract, update doctrine, or confirm the refusal.
    InstructionConflictsDoctrine {
        instruction: String,
        doctrine_ref: String,
    },
}
