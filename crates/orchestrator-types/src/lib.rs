//! Pure types for the agentry orchestrator.
//!
//! Data records (Brief, AgentRole, TeamTopology, Project, Contract), task-shape
//! and validator descriptors (TaskShape, ValidatorPipeline), plus the runtime
//! bookkeeping types (WorkPermit, Verdict, Event). No logic here — only shapes
//! and serde round-trip.

#![forbid(unsafe_code)]

pub mod brief;
pub mod build_provenance;
pub mod commit_sha;
pub mod contract;
pub mod dreaming;
pub mod event;
pub mod kind;
pub mod lesson_council;
pub mod lesson_status;
pub mod lessons;
pub mod lifecycle;
pub mod must_decide_human;
pub mod permit;
pub mod pipeline;
pub mod post_mortem_payload;
pub mod profile;
pub mod project;
pub mod review;
pub mod role;
pub mod role_precondition;
pub mod role_spec;
pub mod run_data;
pub mod target_repo;
pub mod team;
pub mod verdict;
pub mod workspace;

pub use brief::{Brief, BriefId, Budget, EscalationMode, Payload, RedeployTarget};
pub use build_provenance::{BuildProvenance, MARKER_KEY};
pub use commit_sha::{CommitSha, CommitShaParseError};
pub use contract::{Assertion, AssertionAnchor, AssertionId, Contract};
pub use dreaming::{
    CrewComposition, DiagnosticCrew, DreamBrief, EvidenceItem, MetaCaptain, Trigger,
};
pub use event::{DoneReason, Event, EventKind, EventVerdict, ToolCall};
pub use kind::TaskShape;
pub use lesson_council::{CouncilVerdict, LessonCouncil};
pub use lesson_status::LessonStatus;
pub use lessons::{Lesson, LessonId, LessonKind, LessonStore};
pub use must_decide_human::MustDecideHumanKind;
pub use permit::{PermitScope, ToolAllowlist, WorkPermit};
pub use pipeline::ValidatorPipeline;
pub use post_mortem_payload::PostMortemPayload;
pub use profile::{
    parse_profile_toml, Profile, ProfileAcceptanceSection, ProfileMethodologySection,
    ProfileParseError, ProfileRoleSection,
};
pub use project::{Project, ProjectSlug, StandingOrders};
pub use review::{FindingOrigin, ReviewFinding, Severity};
pub use role::{
    merge_role_with_packs, AgentRole, AllowedTools, Mount, PackageManager, RoleName, RoleRef,
    SubstrateClass, ToolPack, WorkspaceMount,
};
pub use role_precondition::RolePrecondition;
pub use role_spec::{
    Locality, ResourceClass, RoleSpec, RoutedMessage, RunHandle, RunOutcome, RunSignal, TeamContext,
};
pub use run_data::RunData;
pub use target_repo::{TargetRepo, TargetRepoParseError};
pub use team::{MessageEdge, NodeClass, NodeId, PermitOverrides, TeamName, TeamTopology};

/// Apply a `PermitOverrides` payload to an already-minted permit, in place.
///
/// Orthogonal narrowing:
/// - `fs_write` non-empty → drop all existing `fs:write:*` scope entries and
///   add `fs:write:<p>` for each listed path (intersection becomes the list).
/// - `fs_read` the same.
/// - `tool_allowlist` non-empty → intersect the permit's allowlist with the
///   override list (permit keeps only tools present in BOTH).
///
/// Empty fields are no-ops (baseline scope preserved).
pub fn apply_overrides(permit: &mut WorkPermit, o: &PermitOverrides) {
    if !o.fs_write.is_empty() {
        permit
            .permit_scope
            .0
            .retain(|s| !s.starts_with("fs:write:"));
        for p in &o.fs_write {
            permit.permit_scope.0.push(format!("fs:write:{p}"));
        }
    }
    if !o.fs_read.is_empty() {
        permit.permit_scope.0.retain(|s| !s.starts_with("fs:read:"));
        for p in &o.fs_read {
            permit.permit_scope.0.push(format!("fs:read:{p}"));
        }
    }
    if !o.tool_allowlist.is_empty() {
        use std::collections::HashSet;
        let want: HashSet<&String> = o.tool_allowlist.iter().collect();
        permit.tool_allowlist.0.retain(|t| want.contains(t));
    }
}

/// Canonical resolver for the `fs:write:*` half of a permit's scope. This is
/// the ONE place that decides whether a write tool's target path is in scope;
/// `check_tool_call` delegates here so the allowlist check and the scope check
/// never drift into a split-brain.
///
/// It performs ONLY the filesystem-write scope check — it does NOT consult
/// `tool_allowlist` / [`WorkPermit::allows`]. Tool-name bounding is enforced
/// upstream by `claude --allowedTools` and (post-hoc) by `check_tool_call`'s
/// allowlist gate.
///
/// A tool counts as a write tool when its lowercased name is `write` or
/// `edit`. A write tool whose `args` carry a string `path` must match at least
/// one of the permit's `fs:write:` scope entries (see
/// [`fs_write_scope_authorizes`]); if none match, returns `Err`. A non-write
/// tool, or a write tool whose `args` carry no string `path`, returns `Ok(())`.
pub fn check_permit_scope(
    permit: &WorkPermit,
    tool: &str,
    args: &serde_json::Value,
) -> Result<(), String> {
    const WRITE_TOOLS: &[&str] = &["write", "edit"];
    if !WRITE_TOOLS.contains(&tool.to_lowercase().as_str()) {
        return Ok(());
    }
    let Some(path) = args.get("path").and_then(|v| v.as_str()) else {
        return Ok(());
    };
    let allowed = permit
        .permit_scope
        .0
        .iter()
        .any(|entry| fs_write_scope_authorizes(entry, path));
    if allowed {
        Ok(())
    } else {
        Err(format!("fs:write scope denied: {path}"))
    }
}

/// Whether ONE `fs:write:` scope entry authorizes `candidate`.
///
/// Strip the `fs:write:` prefix to obtain the allowed pattern; an entry
/// without that prefix can never authorize a write. A pattern ending in `/**`
/// is a prefix glob: drop the two trailing asterisks (the prefix still ends in
/// the slash) and the candidate matches when it `starts_with` that prefix.
/// Otherwise the candidate must equal the pattern exactly. So
/// `fs:write:/workspace/**` authorizes `/workspace/crates/foo/src/bar.rs` and
/// rejects `/etc/passwd`, while `fs:write:/workspace/Cargo.toml` authorizes
/// only that exact path.
fn fs_write_scope_authorizes(entry: &str, candidate: &str) -> bool {
    let Some(pattern) = entry.strip_prefix("fs:write:") else {
        return false;
    };
    if let Some(prefix) = pattern.strip_suffix("**") {
        candidate.starts_with(prefix)
    } else {
        candidate == pattern
    }
}

/// Check if a tool call is permitted. Returns Ok(()) on allow; Err(reason) on block.
/// Rules:
///   1. `tool` must be in `permit.tool_allowlist`.
///   2. The filesystem-write scope is resolved by [`check_permit_scope`] — the
///      single canonical resolver — and its `Err` is propagated.
pub fn check_tool_call(
    permit: &WorkPermit,
    tool: &str,
    args: &serde_json::Value,
) -> Result<(), String> {
    if !permit.allows(tool) {
        return Err(format!("unauthorized tool call: {tool}"));
    }
    check_permit_scope(permit, tool, args)?;
    Ok(())
}

pub use verdict::{Verdict, VerdictKind};
pub use workspace::WorkspaceRef;

use serde::{Deserialize, Serialize};

/// Redis key namespace — everything lives under `agentry:`.
pub const NS: &str = "agentry";

/// Monotonic timestamp for events and verdicts.
pub type Ts = chrono::DateTime<chrono::Utc>;

/// Produce a fresh UTC timestamp.
#[must_use]
pub fn now() -> Ts {
    chrono::Utc::now()
}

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
