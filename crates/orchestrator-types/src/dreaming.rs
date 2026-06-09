//! Dreaming — the self-improvement loop's bounded context.
//!
//! Defines the trigger surface, the meta-captain role assignment, and the
//! diagnostic crew catalog. Reuses every operational primitive (`Brief`,
//! `AgentRole`, `TeamTopology`, `Verdict`, `ReviewFinding`, `TraceMetric`,
//! `AssertionAnchor`) — introduces only the three concepts here plus the
//! `Lesson` artifact (`lessons` module).
//!
//! See `specs/concepts/dreaming.md`.

use serde::{Deserialize, Serialize};

use crate::brief::BriefId;
use crate::review::Severity;
use crate::{RoleName, TeamName};

/// Canonical name of the dream topology. The single source of truth shared
/// by the `dream_listener` self-trigger guard and the `meta_captain_dispatcher`
/// brief composer, so neither duplicates the literal.
pub const SELF_DREAM_TOPOLOGY: &str = "agentry-self-dream-v0";

/// Canonical name of the ops-dispatcher topology. Single source of truth for
/// the `meta_captain_dispatcher` FleetIdle arm and the seed JSON, so neither
/// duplicates the literal. Per `specs/concepts/dreaming.md ## OpsDispatcher`.
pub const OPS_DISPATCHER_TOPOLOGY: &str = "agentry-ops-dispatcher-v0";

/// Canonical name of the captain-mission topology. The mission wake dispatches
/// into its OWN topology — not `agentry-self-dream-v0` (forward operational
/// dispatch must not ride the offline/retrospective dreaming context) and not
/// the fleet-idle path. Per `specs/drafts/mission.md ## The loop WAKE`.
pub const CAPTAIN_MISSION_TOPOLOGY: &str = "agentry-captain-mission-v0";

/// The closed set of events on which the meta-captain wakes. Closed and
/// additive-only — new variants land in their own brief.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    /// Terminal `VerdictKind::Failed` recorded for any brief on
    /// `agentry:verdicts`.
    BriefFailed,
    /// A `ReviewFinding` with `severity = Blocker` landed on a brief's
    /// outbox.
    GateViolation,
    /// No in-flight briefs for `idle_threshold_seconds` (default 600,
    /// env-overridable via `AGENTRY_DREAMING__IDLE_SECONDS`).
    FleetIdle,
    /// Bounded cron cadence for proactive sweeps that must run even when
    /// the fleet is busy. Cadence env-overridable via
    /// `AGENTRY_DREAMING__ROUTINE_CRON`.
    RoutineTick,
    /// Per-`(captain_instance, target_repo)` scheduler tick — the mission-driven
    /// loop's wake signal. Routes into its own arm → a brief into
    /// `agentry-captain-mission-v0`. NOT `agentry-self-dream-v0` (forward
    /// operational dispatch must not ride the offline/retrospective dreaming
    /// context). Per `specs/drafts/mission.md ## The loop WAKE`.
    CaptainTick,
}

/// The captain role assigned to `agentry-self-dream-v0`. Functionally
/// identical to the operational captain; the only difference is which
/// topology it dispatches into and which crew it composes. Newtype carrying
/// the topology name so a rename of the dream topology forces a compile
/// error at the role-runtime layer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MetaCaptain {
    pub topology: TeamName,
}

/// The set of `AgentRole` names registered for `agentry-self-dream-v0`.
/// Each role consumes one signal class and emits zero or more `Lesson`
/// records. Crew is additive-only — adding a role lands in its own brief
/// with the role's registry entry and (if needed) a `LessonKind` variant.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticCrew {
    pub roles: Vec<RoleName>,
}

/// A single piece of evidence attached to a DreamBrief.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceItem {
    pub kind: String,
    pub anchor: String,
}

/// The brief shape that dreaming-crew members author and dispatch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DreamBrief {
    pub brief_id: BriefId,
    pub crew_member: String,
    pub evidence: Vec<EvidenceItem>,
    pub default_severity: Severity,
    pub sweep_origin: bool,
}

/// The `DiagnosticCrew` role that mediates the `FleetIdle` trigger to crew
/// brief dispatch. Single authorised path from a `fleet.idle` event to a
/// submitted crew brief. Carries `idle_seconds_observed` from the trigger
/// envelope; full dispatch logic wired in Slice B #948.
/// See `specs/concepts/dreaming.md ## DiagnosticCrew ### ops-dispatcher`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpsDispatcher {
    pub idle_seconds_observed: u64,
}

/// The mapping from a Trigger to the list of crew members MetaCaptain
/// dispatches against. See `specs/concepts/dreaming.md ## CrewComposition`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrewComposition {
    pub trigger: Trigger,
    pub crew_members: Vec<String>,
    pub priority: u8,
}
