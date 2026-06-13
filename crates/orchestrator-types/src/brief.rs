//! Brief — the unit of work.
//!
//! Submitted on the `agentry:briefs` Redis stream. Immutable after submission.
//! Scope changes = a new Brief with `parent_brief` set.

use crate::target_repo::TargetRepo;
use crate::{now, Ts, VersionedRef};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// Brief identifier: `brf_<uuidv7>`. Sortable by creation time.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BriefId(pub String);

impl BriefId {
    /// Generate a fresh brief id using UUIDv7 (time-ordered).
    #[must_use]
    pub fn fresh() -> Self {
        Self(format!("brf_{}", uuid::Uuid::now_v7()))
    }

    /// Redis key: `agentry:brief:{id}:state` — latest `BriefStateRecord`.
    #[must_use]
    pub fn key_state(&self) -> String {
        format!("agentry:brief:{}:state", self.0)
    }

    /// Redis key: `agentry:brief:{id}:state_log` — append-only FSM transition stream.
    #[must_use]
    pub fn key_state_log(&self) -> String {
        format!("agentry:brief:{}:state_log", self.0)
    }

    /// Redis key: `agentry:brief:{id}:state_projector_cursor` — synthetic step-N counter.
    #[must_use]
    pub fn key_state_projector_cursor(&self) -> String {
        format!("agentry:brief:{}:state_projector_cursor", self.0)
    }

    /// Redis key: `agentry:brief:{id}:trace` — authoritative event log.
    #[must_use]
    pub fn key_trace(&self) -> String {
        format!("agentry:brief:{}:trace", self.0)
    }

    /// Redis key: `agentry:brief:{id}:verdict_emitted` — SETNX emission gate (24 h TTL).
    #[must_use]
    pub fn key_verdict_emitted(&self) -> String {
        format!("agentry:brief:{}:verdict_emitted", self.0)
    }

    /// Redis key: `agentry:brief:{id}:motive` — durable failure-motive record.
    /// Upserted best-effort at data-availability time (on every rework round);
    /// 30-day TTL stamped at write time so reaper-verdicted briefs (which skip
    /// the cleanup TTL pass) are still bounded. Outlives the trace stream.
    /// (brief_state_stream.md ## StateProjector #### Retention bounds
    /// "Failure-motive durability")
    #[must_use]
    pub fn key_motive(&self) -> String {
        format!("agentry:brief:{}:motive", self.0)
    }

    /// Redis key: `agentry:brief:{id}:body` — full brief body storage.
    #[must_use]
    pub fn key_body(&self) -> String {
        format!("agentry:brief:{}:body", self.0)
    }

    /// Redis key: `agentry:brief:{id}:children_pending` — set of pending child brief ids.
    #[must_use]
    pub fn key_children_pending(&self) -> String {
        format!("agentry:brief:{}:children_pending", self.0)
    }

    /// Redis key: `agentry:brief:{id}:children_verdicts` — map of child verdicts.
    #[must_use]
    pub fn key_children_verdicts(&self) -> String {
        format!("agentry:brief:{}:children_verdicts", self.0)
    }

    /// Redis key: `agentry:brief:{id}:verifier_pending` — set of pending verifier roles.
    #[must_use]
    pub fn key_verifier_pending(&self) -> String {
        format!("agentry:brief:{}:verifier_pending", self.0)
    }

    /// Redis key: `agentry:brief:{id}:verifier_verdict` — latest verifier verdict.
    #[must_use]
    pub fn key_verifier_verdict(&self) -> String {
        format!("agentry:brief:{}:verifier_verdict", self.0)
    }

    /// Redis key: `agentry:brief:{id}:audit` — per-brief permit-violation audit stream.
    #[must_use]
    pub fn key_audit(&self) -> String {
        format!("agentry:brief:{}:audit", self.0)
    }

    /// Redis key: `agentry:brief:{id}:walker_claim` — atomic walk-ownership claim.
    /// Held for the duration of a walk; released at terminal via compare-and-delete.
    /// INV-brief_lifecycle-single-walker.
    #[must_use]
    pub fn key_walker_claim(&self) -> String {
        format!("agentry:brief:{}:walker_claim", self.0)
    }

    /// Redis key: `agentry:brief:{id}:reaper_first_seen` — server-side
    /// first-observation stamp (unix seconds) the no-state-orphan sweep
    /// ages from. Written `SET NX` by the reaper itself on first sighting
    /// of a `:body` without `:state`, so the aging clock can never be
    /// forged by a client-supplied `submitted_at` or inherited from a
    /// stale trace stream (#1964). Deleted with the other residual keys
    /// when the orphan is reaped.
    #[must_use]
    pub fn key_reaper_first_seen(&self) -> String {
        format!("agentry:brief:{}:reaper_first_seen", self.0)
    }

    /// Scan pattern for all sibling keys of this brief: `agentry:brief:{id}:*`.
    /// Used by the terminal-TTL retention sweep (`lifecycle_driver::apply_terminal_ttl`).
    #[must_use]
    pub fn key_siblings_pattern(&self) -> String {
        format!("agentry:brief:{}:*", self.0)
    }

    /// Parse a `BriefId` from a body key of the shape `agentry:brief:<id>:body`.
    /// Returns `None` when the key does not match the canonical layout or the
    /// id segment is empty. Single resolver for body-key → `BriefId` parsing;
    /// callers must delegate here so a namespace shape change propagates
    /// automatically rather than requiring a multi-site grep.
    #[must_use]
    pub fn from_body_key(key: &str) -> Option<Self> {
        let rest = key.strip_prefix("agentry:brief:")?;
        let id = rest.strip_suffix(":body")?;
        if id.is_empty() {
            return None;
        }
        Some(Self(id.to_string()))
    }

    /// Returns `true` when this id identifies a bookkeeping brief synthesised
    /// automatically by the orchestrator on work-brief landing — specifically
    /// the intent-indexer companion whose id is formatted as
    /// `brf_idx_<source_brief_id>_<timestamp>` at the synthesis site in
    /// `dispatch_on_landing::emit_intent_indexer_chain_trigger`. This predicate
    /// is the single authoritative resolver of the `brf_idx_` prefix; all
    /// callers (dashboard tallies, scripts) must delegate here so that a
    /// producer format change propagates automatically.
    #[must_use]
    pub fn is_bookkeeping(&self) -> bool {
        self.0.starts_with("brf_idx_")
    }
}

/// Scan pattern for all brief state keys: `agentry:brief:*:state`.
/// Used by the daemon resume path and the dashboard reattach.
pub fn brief_state_scan_pattern() -> &'static str {
    "agentry:brief:*:state"
}

/// Scan pattern for all brief body keys: `agentry:brief:*:body`.
/// Used by the reaper's orphan-body sweep.
pub fn brief_body_scan_pattern() -> &'static str {
    "agentry:brief:*:body"
}

/// Canonical auto-branch constructor: builds the `auto/<brief_id>` git branch
/// name. This is the single location of the `"auto/"` literal — all callers
/// that need to construct an auto-branch name must go through this function so
/// the fence defined in arch-ban-auto-branch-literal.cypher holds.
pub fn auto_branch(brief_id: &str) -> String {
    format!("auto/{brief_id}")
}

impl fmt::Display for BriefId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Escalation mode: how the brief handles decisions outside standing orders.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EscalationMode {
    /// No human involvement; team decides based on standing orders.
    Autonomous,
    /// Human ack required at phase-end transitions. Default — safest.
    #[default]
    Supervised,
    /// Human decides every step.
    Manual,
}

/// T-shirt wall-clock preset on `Budget.size`. Resolved to `max_wall_seconds`
/// by intake via a const table; the reaper and every other consumer only ever
/// read `max_wall_seconds` — they never see `size`. `S` = 1200 s (one-seam
/// mechanical), `M` = 2400 s (daemon default, two-boot-aware), `L` = 3600 s
/// (REQUIRES a non-empty `Budget.size_rationale`). No `XL` — past 3600 the
/// slice is mis-sized by definition. Mutually exclusive with explicit
/// `max_wall_seconds`; intake rejects a brief carrying both.
/// (specs/concepts/briefing.md ## BudgetSize)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BudgetSize {
    S,
    M,
    L,
}

/// Hard budget caps for a brief. Permit broker enforces.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Budget {
    pub max_tokens: Option<u64>,
    pub max_wall_seconds: Option<u64>,
    pub max_usd: Option<f64>,
    /// T-shirt wall-clock preset. Mutually exclusive with `max_wall_seconds`;
    /// resolved to `max_wall_seconds` at intake. Absent means use the reaper's
    /// `DEFAULT_WALL_CLOCK_SECONDS` fallback unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<BudgetSize>,
    /// Required when `size = L`: names why the split-the-slice test does not
    /// apply. Intake rejects `L` without a non-empty rationale.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_rationale: Option<String>,
}

/// Freeform payload: what the team is asked to do. Typed at the team level,
/// opaque to the orchestrator.
pub type Payload = serde_json::Value;

/// Redeploy targets a brief may require after merge. The captain CLI's
/// `redeploy` subcommand (F8b) reads this field and runs the appropriate
/// rebuild for each listed target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RedeployTarget {
    Daemon,
    OrchestratorCli,
    CaptainCli,
    RoleRunner,
}

/// A Brief — the unit of work.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Brief {
    /// Unique id.
    pub id: BriefId,
    /// Project slug this brief belongs to (optional for ad-hoc briefs).
    pub project: Option<String>,
    /// Which team topology should handle this brief.
    pub topology: VersionedRef,
    /// Opaque payload — the team interprets it.
    pub payload: Payload,
    /// Captain-authored task shape. Optional for backwards compatibility;
    /// existing payloads deserialize to `None`. The daemon translates this
    /// into a `crate::pipeline::ValidatorPipeline` via the `From` impl in
    /// `pipeline.rs` before dispatching validators.
    #[serde(default)]
    pub kind: Option<crate::kind::TaskShape>,
    /// Optional validation contract authored by the captain. When
    /// `kind.requires_contract()` is true and `contract` is None, the daemon
    /// logs a WARN at intake (B3) and will reject at intake in a later slice
    /// (B6). Existing briefs without this field deserialize with
    /// `contract: None`.
    #[serde(default)]
    pub contract: Option<crate::contract::Contract>,
    /// Hard budget; runtime enforces.
    #[serde(default)]
    pub budget: Budget,
    /// How to handle decisions outside standing orders.
    #[serde(default)]
    pub escalation: EscalationMode,
    /// If this brief replaces/extends an earlier one, reference it.
    #[serde(default)]
    pub parent_brief: Option<BriefId>,
    /// Free-form cohort labels propagated to every agent the brief spawns.
    /// Set by the dispatching authority (captain/officer/human submitter);
    /// the orchestrator does not assign or interpret them. Monitoring
    /// selectors use these to address subsets of the agent fleet.
    #[serde(default)]
    pub cohort_labels: Vec<String>,
    /// Targets that must be redeployed after this brief merges. F8b's
    /// captain `redeploy` subcommand reads this and runs the rebuild;
    /// F8a only carries the data. Empty (and skipped on the wire) for
    /// briefs that don't touch redeployable code.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub redeploy_required: Vec<RedeployTarget>,
    /// Who submitted this brief (opaque identifier of the client).
    pub submitted_by: String,
    /// Submission time.
    pub submitted_at: Ts,
}

impl Brief {
    /// Build a new brief with a fresh id and current timestamp.
    #[must_use]
    pub fn new(submitted_by: impl Into<String>, topology: VersionedRef, payload: Payload) -> Self {
        Self {
            id: BriefId::fresh(),
            project: None,
            topology,
            payload,
            kind: None,
            contract: None,
            budget: Budget::default(),
            escalation: EscalationMode::default(),
            parent_brief: None,
            cohort_labels: Vec::new(),
            redeploy_required: Vec::new(),
            submitted_by: submitted_by.into(),
            submitted_at: now(),
        }
    }

    #[must_use]
    pub fn with_project(mut self, slug: impl Into<String>) -> Self {
        self.project = Some(slug.into());
        self
    }

    #[must_use]
    pub fn with_budget(mut self, b: Budget) -> Self {
        self.budget = b;
        self
    }

    #[must_use]
    pub fn with_escalation(mut self, m: EscalationMode) -> Self {
        self.escalation = m;
        self
    }

    #[must_use]
    pub fn with_cohort_labels(mut self, labels: Vec<String>) -> Self {
        self.cohort_labels = labels;
        self
    }

    /// Lazy accessor for the brief's `target_repo` routing key.
    ///
    /// Reads `payload.target_repo` as a JSON string and parses it through
    /// [`TargetRepo::from_str`]. Returns `None` when the field is absent,
    /// non-string, or fails parse validation. Every call re-parses; no
    /// caching.
    #[must_use]
    pub fn target_repo(&self) -> Option<TargetRepo> {
        self.payload
            .get("target_repo")
            .and_then(|v| v.as_str())
            .and_then(|s| TargetRepo::from_str(s).ok())
    }
}
