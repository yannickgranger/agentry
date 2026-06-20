//! Pure types for the agentry orchestrator.
//!
//! This crate holds the dependency-light shared wire types consumed by the runtime, infra, and role-runtime crates.
//!
//! Data records (Brief, AgentRole, TeamTopology, Project, Contract), task-shape
//! and validator descriptors (TaskShape, ValidatorPipeline), plus the runtime
//! bookkeeping types (WorkPermit, Verdict, Event). Dependency-light, but not
//! logic-free: as the shared kernel it also owns cross-context ports (the
//! `Executor` and `TraceWriter` traits) and the self-validating value logic
//! several types carry (`permit`, `mission`, `commit_sha`, …).

#![forbid(unsafe_code)]

pub mod brief;
pub mod build_provenance;
pub mod commit_sha;
pub mod contract;
pub mod daemon_liveness;
pub mod dreaming;
pub mod event;
pub mod executor;
pub mod kind;
pub mod lesson_council;
pub mod lesson_status;
pub mod lessons;
pub mod lifecycle;
pub mod mission;
pub mod must_decide_human;
pub mod pending_redeploy;
pub mod pending_topology_apply;
pub mod permit;
pub mod pipeline;
pub mod post_mortem_payload;
pub mod profile;
pub mod project;
pub mod recon;
pub mod review;
pub mod role;
pub mod role_precondition;
pub mod role_spec;
pub mod run_data;
pub mod target_repo;
pub mod team;
pub mod time;
pub mod trace_writer;
pub mod verdict;
pub mod workspace;

pub use brief::{Brief, BriefId, Budget, BudgetSize, EscalationMode, Payload, RedeployTarget};
pub use build_provenance::{BuildProvenance, MARKER_KEY};
pub use commit_sha::{CommitSha, CommitShaParseError};
pub use contract::{AnchorKind, Assertion, AssertionAnchor, AssertionId, Contract};
pub use daemon_liveness::{daemon_liveness_key, DaemonLiveness, LivenessState};
pub use dreaming::{
    CrewComposition, DiagnosticCrew, DreamBrief, EvidenceItem, MetaCaptain, Trigger,
};
pub use event::{
    is_disagreement_park_cause, DoneReason, Event, EventKind, EventVerdict, ToolCall,
    CAUSE_INFRA_ACCEPTANCE, CAUSE_REWORK_CONFLICT_DISAGREED, CAUSE_REWORK_NOOP_DISAGREED,
    CAUSE_SELF_REVIEW_DISAGREED, CAUSE_SELF_REVIEW_LANE_1,
};
pub use executor::{EventStream, Executor, ExecutorError};
pub use kind::TaskShape;
pub use lesson_council::LessonCouncil;
pub use lesson_status::LessonStatus;
pub use lessons::{Lesson, LessonId, LessonKind, LessonStore};
pub use mission::{
    objective_rejections_key, orient, MissionIntent, MissionObjective, MissionState,
    ObjectiveRejectionRecord, ObjectiveState, OffensiveCandidate,
};
pub use must_decide_human::MustDecideHumanKind;
pub use pending_redeploy::{
    pending_redeploy_key, PendingRedeploy, PENDING_REDEPLOY_STALE_AFTER_SECONDS,
};
pub use pending_topology_apply::{
    pending_topology_apply_key, topology_parked_key, PendingTopologyApply,
    PENDING_TOPOLOGY_APPLY_STALE_AFTER_SECONDS,
};
pub use permit::{apply_overrides, check_permit_scope, check_tool_call};
pub use permit::{PermitScope, ToolAllowlist, WorkPermit};
pub use pipeline::ValidatorPipeline;
pub use post_mortem_payload::PostMortemPayload;
pub use profile::{
    parse_profile_toml, Profile, ProfileAcceptanceSection, ProfileMethodologySection,
    ProfileParseError, ProfileRoleSection,
};
pub use project::{Project, ProjectSlug, StandingOrders};
pub use provisioning_model::{Digest, ImageRef, MountSpec, SubstrateClass};
pub use recon::{
    Citation, ReconDecision, ReworkDecision, ReworkEntry, RECON_DECISION_FILENAME,
    REWORK_DECISION_FILENAME, REWORK_DECISION_PRIOR_FILENAME,
};
pub use review::{
    FindingOrigin, ReviewFinding, Severity, RA_QUERY_UNAVAILABLE_RULE, SUBSTRATE_BLOCKER_RULES,
};
pub use role::{
    merge_role_with_packs, validate_mcp_server, AgentRole, AllowedTools, McpServer, PackageManager,
    ProfileClass, RoleName, RoleRef, ToolPack, WorkspaceMount,
};
pub use role_precondition::RolePrecondition;
pub use role_spec::{
    Locality, ResourceClass, RoleSpec, RoutedMessage, RunHandle, RunOutcome, RunSignal, TeamContext,
};
pub use run_data::RunData;
pub use target_repo::{TargetRepo, TargetRepoParseError};
pub use team::{MessageEdge, NodeClass, NodeId, PermitOverrides, TeamName, TeamTopology};
pub use time::now;
pub use trace_writer::{EventSourceError, TraceWriter};
pub use verdict::{Verdict, VerdictKind};
pub use workspace::{BriefWorkspace, GitWorkspace, WorkspaceRef};

use serde::{Deserialize, Serialize};

/// Redis key namespace — everything lives under `agentry:`.
pub const NS: &str = "agentry";

/// Monotonic timestamp for events and verdicts.
pub type Ts = chrono::DateTime<chrono::Utc>;

/// A versioned reference to a Role or Team record.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct VersionedRef {
    pub name: String,
    pub version: u32,
}

impl VersionedRef {
    #[must_use]
    pub fn new(name: impl Into<String>, version: u32) -> Self {
        Self {
            name: name.into(),
            version,
        }
    }

    #[must_use]
    pub fn redis_key(&self, kind: &str) -> String {
        format!("{NS}:{kind}:{}:v{}", self.name, self.version)
    }
}
