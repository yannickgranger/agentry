//! LOC ceiling: 2100 (enforced by scripts/arch-check.sh; raising requires council-reviewed PR per RFC #1094 ## D8 S1b).
//! Pre-commit callers gate (Phase 2.3 of #87).
//!
//! Rejects newly-introduced `pub` items that have zero in-repo callers (orphan
//! API surface). There is no allowlist escape hatch: a new caller-less `pub`
//! is a Blocker, full stop — wire it into a call path or narrow it to
//! `pub(crate)`. Pure-function helpers live here so the runner can compose the
//! gate against `ra-query` without leaking I/O concerns into the predicate, and
//! so the parser and decision shape are unit-testable without a `ra-query`
//! binary or a real workspace.
//!
//! Cluster E (self-review classification — `UnappliedVerb`, `SelfReviewResult`,
//! `SelfReviewClassification`, and associated helpers) is co-located here
//! alongside the existing fence-emission code per RFC D1 cluster E.
//!
//! ## DiffOnly filter exclusions
//!
//! Cognitive complexity is a function-scope metric: it measures the total
//! structural complexity of a function body, not any individual statement.
//! A brief that edits two lines inside a function with pre-existing complexity
//! 39 did not *introduce* that complexity. Accordingly, `complexity_to_findings`
//! emits per-function findings and is excluded from the future DiffOnly
//! line-scope filter (S3b). `unwraps_to_findings` emits per-site and IS
//! eligible for the DiffOnly filter once S3b lands.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

use orchestrator_types::{FindingOrigin, ReviewFinding, Severity};

use super::{pub_surface_at, PubItem};
use crate::bundle::{string_array_field, PriorFinding};
use crate::git_diff;
use crate::parse_util::{
    head_bytes, slice_json_array, slice_json_object, slice_last_json_array, strip_fences,
};
use crate::trace::emit_event;
use crate::trace::ra_query_present;
use crate::{RA_QUERY_TOOL, UNWRAPS_CATEGORY};

// ---------- fence policy types (cluster F, folded in S1a.7b.1) ----------

/// Map a textual severity (`"blocker"`/`"warn"`/...) to [`Severity`].
/// Unknown strings (and `None`) default to `Severity::Warn` to match the
/// daemon-side fallback behaviour.
pub fn parse_severity(opt: Option<&str>) -> Severity {
    match opt.unwrap_or("warn") {
        "blocker" => Severity::Blocker,
        _ => Severity::Warn,
    }
}

/// Fence variant — each maps to one ra-query subcommand call and one
/// rule string in the emitted `FindingOrigin::Mechanical { rule }`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FenceKind {
    /// `ra-query complexity`, per-function cognitive complexity > threshold
    Complexity,
    /// `ra-query unwraps`, severity at threshold or above
    Unwraps,
    /// `ra-query callers <file:line:col>` — zero callers on a new pub item
    CallersZero,
}

/// Severity ladder for `ra-query unwraps` output.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum UnwrapSeverity {
    Low,
    Medium,
    High,
    Critical,
}

/// Threshold comparison shape. Three forms cover all current fences.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Threshold {
    /// Numeric count > N (complexity)
    GreaterThan(u32),
    /// Severity at or above N (unwraps)
    SeverityAtLeast(UnwrapSeverity),
    /// Numeric count == N (callers zero check)
    EqualTo(u32),
}

/// File-scope policy column of `FENCE_MATRIX`: which changed `*.rs` files a
/// fence row scans. Policy data only — no behaviour of its own.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FenceScope {
    /// Changed files outside `tests/` (complexity and callers-zero).
    SrcOnly,
    /// Every changed `*.rs` file including `tests/` (unwraps fence, per
    /// INV-reviewer_fence-scope-parity).
    AllChanged,
}

/// The fence policy table. Adding a sixth fence is one row addition.
pub const FENCE_MATRIX: &[(FenceKind, Threshold, Severity, FenceScope)] = &[
    // All metric fences (complexity / unwraps) emit Blocker.
    // Diff-scoping is per-row via FenceScope: only files within the row's
    // scope are passed to ra-query, so pre-existing debt in out-of-scope
    // files is never flagged. (per reviewer_fence.md
    // INV-reviewer_fence-threshold-comparison: "No fence emits a
    // Warn-severity finding (all are Blocker by construction)")
    (
        FenceKind::Complexity,
        Threshold::GreaterThan(15),
        Severity::Blocker,
        FenceScope::SrcOnly,
    ),
    // Unwraps uses AllChanged: the mechanical reviewer compiles with
    // --all-targets (lints tests/), so the fence must match that surface
    // (INV-reviewer_fence-scope-parity).
    (
        FenceKind::Unwraps,
        Threshold::SeverityAtLeast(UnwrapSeverity::Low),
        Severity::Blocker,
        FenceScope::AllChanged,
    ),
    // CallersZero stays Blocker and SrcOnly — it's a new-pub-with-zero-callers
    // split-brain signal, NOT a metric on pre-existing code.
    (
        FenceKind::CallersZero,
        Threshold::EqualTo(0),
        Severity::Blocker,
        FenceScope::SrcOnly,
    ),
];

/// Source / tool string embedded in every blocker finding emitted by the gate.
pub const GATE_SOURCE: &str = "pre_commit_callers_gate";

/// Category string the gate uses on its blocker findings — matches the brief's
/// finding contract exactly.
pub const GATE_CATEGORY: &str = "orphan_pub_item";

/// One newly-introduced pub item discovered by parsing a unified diff.
///
/// `bare_name` is what gets passed to `ra-query callers <name>` (matching the
/// existing `dead-pub-check` binary). `fqn` is the workspace-stable identifier
/// matched against the allowlist — `<crate_name>::<bare_name>` for files under
/// `crates/<dir>/...`, falling back to the bare name otherwise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPubItem {
    pub kind: String,
    pub bare_name: String,
    pub fqn: String,
    pub file: String,
    pub line: u32,
}

/// Outcome of evaluating the gate against a set of new pub items.
#[derive(Debug)]
pub enum GateDecision {
    /// `ra-query` is unavailable; the gate is opt-in via the binary's presence.
    SkippedNoRaQuery,
    /// A `ra-query callers` invocation failed mid-flight; degrade open.
    SkippedResolverFailed(String),
    /// No blockers fired.
    Clean,
    /// One or more orphan pubs detected — these are emitted as Blocker findings
    /// and the runner emits `done failed` with `pre_commit_callers_gate_failed`.
    BlockersFired(Vec<ReviewFinding>),
}

/// True iff the item should fire a Blocker — zero in-repo callers. There is no
/// allowlist: a new caller-less `pub` is always an orphan.
pub fn is_orphan_pub_item(callers_count: usize) -> bool {
    callers_count == 0
}

/// Compose the orphan-pub Blocker finding for one item.
pub fn orphan_pub_item_finding(item: &NewPubItem) -> ReviewFinding {
    let file = item.file.to_owned();
    let message = format!(
        "{} at {}:{} has zero in-repo callers; wire it into a call path or narrow it to pub(crate) — there is no allowlist",
        item.fqn, file, item.line,
    );
    ReviewFinding {
        file: Some(file),
        line: Some(item.line),
        severity: Severity::Blocker,
        origin: FindingOrigin::Mechanical {
            tool: GATE_SOURCE.into(),
            rule: Some(GATE_CATEGORY.into()),
        },
        category: GATE_CATEGORY.into(),
        message,
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }
}

/// Pure decision over the gate inputs. The runner wires `ra_query_available`
/// from a presence probe and `resolver` from `ra-query callers <file:line:col>`;
/// this function returns the shape the runner pattern-matches on to decide
/// whether to continue, skip, or emit `done failed`. The resolver receives the
/// full `NewPubItem` so it can derive the position-form location.
pub fn decide_gate<F>(
    ra_query_available: bool,
    items: &[NewPubItem],
    mut resolver: F,
) -> GateDecision
where
    F: FnMut(&NewPubItem) -> Result<usize, String>,
{
    if !ra_query_available {
        return GateDecision::SkippedNoRaQuery;
    }
    let mut findings = Vec::new();
    for item in items {
        match resolver(item) {
            Ok(count) => {
                if is_orphan_pub_item(count) {
                    findings.push(orphan_pub_item_finding(item));
                }
            }
            Err(e) => return GateDecision::SkippedResolverFailed(e),
        }
    }
    if findings.is_empty() {
        GateDecision::Clean
    } else {
        GateDecision::BlockersFired(findings)
    }
}

/// Parse a unified diff for newly-introduced `pub` items. Recognised forms:
/// `pub fn|struct|enum|trait|type|const|static|mod <name>` and
/// `pub use <path>[ as <name>]`. `pub(crate)` / `pub(super)` / `pub(in path)`
/// are intentionally skipped — not publicly-visible API surface.
pub fn parse_new_pub_items(diff: &str) -> Vec<NewPubItem> {
    let mut items = Vec::new();
    let mut removed: Vec<(String, String)> = Vec::new();
    let mut current_file: Option<String> = None;
    let mut new_line: u32 = 0;
    let mut in_hunk = false;
    for raw in diff.lines() {
        match classify_diff_line(raw) {
            DiffLine::FileHeader(file) => {
                current_file = Some(file);
                in_hunk = false;
            }
            DiffLine::OtherHeader => {
                in_hunk = false;
            }
            DiffLine::HunkStart(line) => {
                new_line = line;
                in_hunk = true;
            }
            DiffLine::HunkStartMalformed => {
                // Skip — leave hunk state untouched.
            }
            DiffLine::Body(body) if in_hunk => {
                if let Some(file) = current_file.as_ref() {
                    if let Some(item) = build_new_pub_item(file, new_line, body) {
                        items.push(item);
                    }
                }
                new_line += 1;
            }
            DiffLine::Deletion(body) if in_hunk => {
                // deletion line — does not advance new-file line counter.
                // A pub declaration on the deletion side marks a candidate
                // relocation source (see the retain below).
                if let Some(item) = build_new_pub_item("", 0, body) {
                    removed.push((item.kind, item.bare_name));
                }
            }
            DiffLine::Context if in_hunk => {
                new_line += 1;
            }
            // Pre-hunk noise (e.g. `diff --git`, `index ...`) — ignore.
            DiffLine::Body(_) | DiffLine::Deletion(_) | DiffLine::Context => {}
        }
    }
    // Relocation awareness: an added pub declaration whose (kind, name) also
    // appears on the diff's deletion side is a MOVE, not a new item — its
    // caller graph is pre-existing reality, not a dead-on-arrival signal.
    // Without this, a Portage brief (brief_classification.md ## TaskShape)
    // moving a spec-anchored zero-caller item structurally cannot pass the
    // gate (brf_work_1906_memory_crate_v1: MeilisearchLessonStore).
    items.retain(|i| {
        !removed
            .iter()
            .any(|(kind, name)| *kind == i.kind && *name == i.bare_name)
    });
    items
}

/// Classified shape of a single unified-diff line.
enum DiffLine<'a> {
    /// `+++ b/<file>` — switches `current_file`.
    FileHeader(String),
    /// `+++ ` (not `+++ b/`) or `--- ` — header, but not a file we track.
    OtherHeader,
    /// `@@ -x,y +N,m @@ ...` — hunk header with parsed new-file start line.
    HunkStart(u32),
    /// `@@ ...` that did not parse a `+N` — leave hunk state unchanged.
    HunkStartMalformed,
    /// `+<body>` — added content line.
    Body(&'a str),
    /// `-<body>` — removed line, carrying its content (relocation detection).
    Deletion(&'a str),
    /// Anything else inside a hunk — context.
    Context,
}

fn classify_diff_line(raw: &str) -> DiffLine<'_> {
    if let Some(rest) = raw.strip_prefix("+++ b/") {
        return DiffLine::FileHeader(rest.to_string());
    }
    if raw.starts_with("+++ ") || raw.starts_with("--- ") {
        return DiffLine::OtherHeader;
    }
    if let Some(rest) = raw.strip_prefix("@@") {
        return match parse_hunk_new_start(rest) {
            Some(line) => DiffLine::HunkStart(line),
            None => DiffLine::HunkStartMalformed,
        };
    }
    if let Some(body) = raw.strip_prefix('+') {
        return DiffLine::Body(body);
    }
    if let Some(body) = raw.strip_prefix('-') {
        return DiffLine::Deletion(body);
    }
    DiffLine::Context
}

/// If `body` is a recognisable `pub` item, package it into a `NewPubItem`
/// tagged with `file` + `line`.
fn build_new_pub_item(file: &str, line: u32, body: &str) -> Option<NewPubItem> {
    let (kind, name) = match_pub_item(body)?;
    Some(NewPubItem {
        kind: kind.to_string(),
        bare_name: name.to_string(),
        fqn: derive_fqn(file, name),
        file: file.to_string(),
        line,
    })
}

fn parse_hunk_new_start(rest: &str) -> Option<u32> {
    let plus_idx = rest.find('+')?;
    let after = &rest[plus_idx + 1..];
    let end = after.find([',', ' ']).unwrap_or(after.len());
    after[..end].parse::<u32>().ok()
}

fn match_pub_item(body: &str) -> Option<(&'static str, &str)> {
    let after_pub = body.trim_start().strip_prefix("pub ")?.trim_start();
    if let Some(hit) = match_pub_keyword_item(after_pub) {
        return Some(hit);
    }
    match_pub_use(after_pub)
}

/// Try to match `pub <kind> <name>` for one of the keyword item kinds.
fn match_pub_keyword_item(after_pub: &str) -> Option<(&'static str, &str)> {
    const KINDS: &[&str] = &[
        "fn", "struct", "enum", "trait", "type", "const", "static", "mod",
    ];
    for kind in KINDS {
        let Some(rest) = after_pub.strip_prefix(kind) else {
            continue;
        };
        if !rest.chars().next()?.is_whitespace() {
            continue;
        }
        let name = extract_leading_ident(rest.trim_start())?;
        // Borrow `kind` as `&'static str` via the slice.
        return Some((*kind, name));
    }
    None
}

/// Try to match `pub use <path>[ as <name>];`, returning the imported name.
fn match_pub_use(after_pub: &str) -> Option<(&'static str, &str)> {
    let rest = after_pub.strip_prefix("use ")?;
    let path = rest.trim_end_matches(';').trim();
    let name_source = if let Some(idx) = path.rfind(" as ") {
        path[idx + 4..].trim()
    } else {
        path.rsplit("::").next()?
    };
    let name = extract_leading_ident(name_source)?;
    Some(("use", name))
}

/// Extract the leading Rust identifier (`[A-Za-z_][A-Za-z0-9_]*`) from `s`,
/// or `None` if the first char is not a valid identifier start.
fn extract_leading_ident(s: &str) -> Option<&str> {
    let name_end = s
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(s.len());
    if name_end == 0 {
        return None;
    }
    let name = &s[..name_end];
    let first = name.chars().next()?;
    if !(first.is_ascii_alphabetic() || first == '_') {
        return None;
    }
    Some(name)
}

/// Derive `<crate_name>::<bare_name>` from a workspace-relative file path
/// matching `crates/<dir>/...`. `<dir>` has hyphens converted to underscores
/// so the FQN matches Rust crate-identifier conventions. For paths that do
/// not match the pattern, return the bare name unchanged.
pub fn derive_fqn(file: &str, bare_name: &str) -> String {
    let parts: Vec<&str> = file.split('/').collect();
    if parts.len() >= 3 && parts[0] == "crates" {
        let crate_name = parts[1].replace('-', "_");
        return format!("{crate_name}::{bare_name}");
    }
    bare_name.to_string()
}

/// Drop reviewer-emitted Blocker findings whose `message`, `requirements`,
/// AND `prohibitions` are ALL empty — the reviewer's prompt promises a
/// structured Blocker, an empty one is a parse failure, not a real defect
/// (#311). Returns the count of dropped findings so the caller can log
/// and decide whether the surviving verdict still has a real Blocker.
pub fn drop_empty_blocker_findings(findings: &mut Vec<ReviewFinding>) -> usize {
    let before = findings.len();
    findings.retain(|f| {
        !matches!(f.severity, Severity::Blocker)
            || !f.message.is_empty()
            || !f.requirements.is_empty()
            || !f.prohibitions.is_empty()
    });
    before - findings.len()
}

/// Drop `Blocker` findings a *subjective* (`Model`-origin) verifier emitted
/// without grounding. A blocker that forces a rework MUST carry both a comment
/// (non-empty `message`) AND a location (`file`) so the coder has a concrete
/// site to act on. A position-less, comment-less model opinion (the
/// `ac-verifier-grok` scar, #1661: `file: None`, empty requirements) is
/// non-actionable — the coder can only no-op it, and the rework loop burns the
/// budget on it.
///
/// `Mechanical`-origin blockers (cargo / clippy / arch-check) are EXEMPT: their
/// `message` is deterministic tool output that already names the site, and they
/// legitimately carry `file: None` (the cargo error text carries the path). The
/// fence targets only the subjective tier where a verifier can hallucinate a
/// rework it cannot point to. Returns the count dropped.
#[must_use]
pub fn drop_ungrounded_model_blockers(findings: &mut Vec<ReviewFinding>) -> usize {
    let before = findings.len();
    findings.retain(|f| {
        if !matches!(f.severity, Severity::Blocker)
            || !matches!(f.origin, FindingOrigin::Model { .. })
        {
            return true; // warns/info, and all mechanical blockers, untouched
        }
        let has_comment = !f.message.trim().is_empty();
        let has_location = f.file.as_deref().is_some_and(|s| !s.trim().is_empty());
        has_comment && has_location
    });
    before - findings.len()
}

/// Format pre-pass findings as a multi-line summary for the reviewer
/// prompt — one line per finding shaped `severity:category:file:line:message`.
/// Returns the literal string `(none)` for an empty slice so the prompt
/// section has a stable shape regardless of pre-pass outcome.
pub fn format_mechanical_findings_summary(findings: &[ReviewFinding]) -> String {
    if findings.is_empty() {
        return "(none)".into();
    }
    findings
        .iter()
        .map(|f| {
            let sev = match f.severity {
                Severity::Blocker => "blocker",
                Severity::Warn => "warn",
            };
            let line = f.line.map(|l| l.to_string()).unwrap_or_default();
            let file = f.file.as_deref().unwrap_or("");
            format!("{sev}:{}:{file}:{line}:{}", f.category, f.message)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// One unapplied verb surfaced by self-review. `applied_form` and
/// `rationale` are optional (empty string ⇒ unset) so legacy coders that
/// emit only a string verb description still parse.
///
/// `spec_ref` carries the citation of the deciding authority for lane-1
/// (grounded self-adjudication). When present and non-null, the divergence is
/// resolved by the named enforced authority and the brief ships without
/// parking. Absent (`None`) means lane-2 (Park) — no citable authority, the
/// captain decides.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct UnappliedVerb {
    pub verb: String,
    #[serde(default)]
    pub applied_form: String,
    #[serde(default)]
    pub rationale: String,
    /// Optional citation of the deciding authority for lane-1 grounded
    /// self-adjudication. Presence determines the lane: `Some(_)` →
    /// `GroundedSelfAdjudication`; `None` → `Park`.
    #[serde(default)]
    pub spec_ref: Option<orchestrator_types::lifecycle::SpecSliceRef>,
}

impl UnappliedVerb {
    pub fn applied_form_or_dash(&self) -> &str {
        if self.applied_form.is_empty() {
            "—"
        } else {
            &self.applied_form
        }
    }
    pub fn rationale_or_dash(&self) -> &str {
        if self.rationale.is_empty() {
            "—"
        } else {
            &self.rationale
        }
    }
}

/// Parsed self-review JSON object (`{all_applied, unapplied}`).
#[derive(Debug, PartialEq, Eq)]
pub struct SelfReviewResult {
    pub all_applied: bool,
    pub unapplied: Vec<UnappliedVerb>,
}

/// Classification of the `unapplied` set surfaced when `all_applied=false`.
/// `Disagreement` when EVERY entry carries both `applied_form` AND `rationale`
/// non-empty — the coder is flagging deliberate divergence from the literal
/// verb wording, so the FSM should park the brief in `AwaitingCaptainDecision`
/// via `BriefEvent::CoderDisagreed`. `BareFailure` when at least one entry is
/// missing applied_form or rationale (current `self_review_unapplied` path —
/// findings + Failed verdict).
#[derive(Debug, PartialEq, Eq)]
pub enum SelfReviewClassification {
    Disagreement(Vec<orchestrator_types::lifecycle::DisagreementSummary>),
    BareFailure,
}

/// Pure classifier for the unapplied-verb set. Caller is responsible for the
/// associated I/O (emit_event / emit_done / emit_finding) so tests can pin
/// the decision without mocking the trace stream.
///
/// Lane assignment: each `DisagreementSummary` receives a `lane` derived from
/// whether the corresponding `UnappliedVerb` carries a `spec_ref`. `Some(_)`
/// → `GroundedSelfAdjudication` (enforced authority decided the tension);
/// `None` → `Park`. The discriminator is the citation, never the coder's
/// judgment — no citable authority means no lane-1 resolution (park).
#[must_use]
pub fn classify_self_review_unapplied(unapplied: &[UnappliedVerb]) -> SelfReviewClassification {
    let all_have_disagreement_fields = unapplied
        .iter()
        .all(|v| !v.applied_form.is_empty() && !v.rationale.is_empty());
    if all_have_disagreement_fields && !unapplied.is_empty() {
        let disagreements = unapplied
            .iter()
            .map(|v| {
                let lane = disagreement_lane_from_spec_ref(v.spec_ref.as_ref());
                orchestrator_types::lifecycle::DisagreementSummary {
                    verb: v.verb.as_str().to_owned(),
                    applied_form: v.applied_form.as_str().to_owned(),
                    rationale: v.rationale.as_str().to_owned(),
                    spec_ref: v.spec_ref.clone(),
                    lane,
                }
            })
            .collect();
        SelfReviewClassification::Disagreement(disagreements)
    } else {
        SelfReviewClassification::BareFailure
    }
}

/// Derive the `DisagreementLane` from the presence of a `spec_ref`. A
/// non-null citation means an enforced authority decided the tension
/// (lane-1 grounded self-adjudication); absence means park (lane-2).
/// Enforcement by construction: the lane IS the citation's presence,
/// so a coder cannot claim lane-1 without providing the spec reference.
fn disagreement_lane_from_spec_ref(
    spec_ref: Option<&orchestrator_types::lifecycle::SpecSliceRef>,
) -> orchestrator_types::lifecycle::DisagreementLane {
    if spec_ref.is_some() {
        orchestrator_types::lifecycle::DisagreementLane::GroundedSelfAdjudication
    } else {
        orchestrator_types::lifecycle::DisagreementLane::Park
    }
}

/// Build the coder↔verifier disagreement set for a **no-op rework**: the coder
/// was handed `findings` to address on a rework iteration but produced zero
/// changes, so it cannot satisfy them — the finding is non-actionable (e.g. a
/// position-less `file: None` cheap-model blocker) or the coder disagrees.
///
/// Without this, the coder no-op short-circuits to `Shipped`; the rejecting
/// verifier then re-runs against the **unchanged** tree, re-emits the same
/// finding, and the rework loop spins until `Failed{BudgetExhausted}` —
/// discarding the prior pass's gate-passing commit. Proven scar: #1668 v1
/// (`ac-verifier-grok rework budget exhausted (attempt=2, max=2)` with
/// `working tree has zero changes` on every rework; gemini + cargo had
/// shipped). Each finding becomes one `DisagreementSummary` so the brief
/// parks at `AwaitingCaptainDecision` for the captain to adjudicate (accept
/// the work / reject), **budget-neutral** (`brief_retry_budget.md ##
/// RetryBudget`, INV-CaptainRework). Empty `findings` ⇒ empty vec (a
/// first-attempt no-op is a legitimate ship, not a disagreement).
#[must_use]
pub fn rework_noop_disagreements(
    findings: &[PriorFinding],
) -> Vec<orchestrator_types::lifecycle::DisagreementSummary> {
    findings
        .iter()
        .map(|f| orchestrator_types::lifecycle::DisagreementSummary {
            verb: f.message.clone(),
            applied_form: "(no change — empty rework)".to_owned(),
            rationale: "the coder produced zero changes in response to this rework finding; \
                        it cannot satisfy a non-actionable finding, and re-verifying the \
                        unchanged tree would loop to budget exhaustion — parked for captain \
                        adjudication"
                .to_owned(),
            spec_ref: None,
            lane: orchestrator_types::lifecycle::DisagreementLane::Park,
        })
        .collect()
}

/// Rework-aware no-op discriminator for the v0 exitpoint.
///
/// Returns `Some(disagreements)` when `findings` is non-empty: the coder
/// produced zero changes against blocker findings and must park for captain
/// adjudication via the existing `CAUSE_REWORK_NOOP_DISAGREED` machinery.
/// Returns `None` when `findings` is empty — a first-attempt no-op is a
/// legitimate ship and the caller emits `done(Shipped)` as before.
///
/// Factored out of both zero-change short-circuit paths so neither helper
/// adds a new branch to `exitpoint_phase` (cognitive-complexity constraint).
#[must_use]
pub fn rework_noop_park_decision(
    findings: &[PriorFinding],
) -> Option<Vec<orchestrator_types::lifecycle::DisagreementSummary>> {
    if findings.is_empty() {
        None
    } else {
        Some(rework_noop_disagreements(findings))
    }
}

/// Build the disagreement set for a rework conflict: each
/// `ReworkEntry::Conflict` in `decision` becomes one `DisagreementSummary`
/// whose `verb` carries the prior finding's message, `applied_form` carries
/// the diagnosed reason, and `rationale` carries the cited boundary and spec
/// clause — everything the captain needs to adjudicate without reading traces.
/// Root-cause entries are silently skipped (they do not conflict).
#[must_use]
pub fn rework_conflict_disagreements(
    decision: &orchestrator_types::ReworkDecision,
    findings: &[PriorFinding],
) -> Vec<orchestrator_types::lifecycle::DisagreementSummary> {
    decision
        .entries
        .iter()
        .filter_map(|entry| match entry {
            orchestrator_types::ReworkEntry::Conflict {
                finding_ordinal,
                reason,
                cited_boundary,
                cited_spec_clause,
            } => {
                let finding_msg = findings
                    .get(*finding_ordinal)
                    .map(|f| f.message.as_str())
                    .unwrap_or("(finding not found)");
                Some(orchestrator_types::lifecycle::DisagreementSummary {
                    verb: finding_msg.to_owned(),
                    applied_form: format!("conflict: {reason}"),
                    rationale: format!(
                        "cited boundary: {cited_boundary} — cited spec clause: {cited_spec_clause}"
                    ),
                    spec_ref: None,
                    lane: orchestrator_types::lifecycle::DisagreementLane::Park,
                })
            }
            orchestrator_types::ReworkEntry::RootCause { .. } => None,
        })
        .collect()
}

/// Rework conflict discriminator for the write-pass early exit.
///
/// Returns `Some(disagreements)` when `decision` carries at least one
/// `Conflict` entry — a mixed or all-conflict decision parks the brief for
/// captain adjudication via `CAUSE_REWORK_CONFLICT_DISAGREED`, budget-neutral,
/// with no write-pass work attempted. Returns `None` when every entry is
/// `RootCause` (proceed to write pass).
///
/// A mixed decision (some root-cause, some conflict) parks: a round that
/// cannot resolve every finding within boundaries has no honest ship path.
#[must_use]
pub fn rework_conflict_park_decision(
    decision: &orchestrator_types::ReworkDecision,
    findings: &[PriorFinding],
) -> Option<Vec<orchestrator_types::lifecycle::DisagreementSummary>> {
    let has_conflict = decision
        .entries
        .iter()
        .any(|e| matches!(e, orchestrator_types::ReworkEntry::Conflict { .. }));
    if has_conflict {
        Some(rework_conflict_disagreements(decision, findings))
    } else {
        None
    }
}

/// Walk `team_context.messages[].payload.findings[]` and collect all
/// `severity == "blocker"` entries. Each `PriorFinding::ordinal` is its
/// 0-based index in the returned vec — the stable correspondence key for
/// `ReworkEntry::finding_ordinal` in the rework papertrail.
pub fn collect_blocker_findings(bundle: &Value) -> Vec<PriorFinding> {
    let messages = bundle
        .pointer("/team_context/messages")
        .and_then(Value::as_array);
    let Some(messages) = messages else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut ordinal: usize = 0;
    for m in messages {
        let findings = m.pointer("/payload/findings").and_then(Value::as_array);
        let Some(findings) = findings else { continue };
        for f in findings {
            if f.get("severity").and_then(Value::as_str) != Some("blocker") {
                continue;
            }
            out.push(PriorFinding {
                message: f
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                prohibitions: string_array_field(f, "prohibitions"),
                requirements: string_array_field(f, "requirements"),
                ordinal,
            });
            ordinal += 1;
        }
    }
    out
}

/// Parse a `spec_ref` object (`{concept_doc, heading}`) from a JSON object.
/// Both fields must be non-empty strings; anything else returns `None`
/// (falls back to the park lane).
fn parse_spec_slice_ref(
    obj: &serde_json::Map<String, Value>,
) -> Option<orchestrator_types::lifecycle::SpecSliceRef> {
    let sr = obj.get("spec_ref").and_then(Value::as_object)?;
    let concept_doc = sr.get("concept_doc").and_then(Value::as_str)?;
    let heading = sr.get("heading").and_then(Value::as_str)?;
    if concept_doc.is_empty() || heading.is_empty() {
        return None;
    }
    Some(orchestrator_types::lifecycle::SpecSliceRef {
        concept_doc: concept_doc.to_string(),
        heading: heading.to_string(),
    })
}

/// Parse a single entry from the `unapplied` JSON array into an
/// [`UnappliedVerb`]. Accepts the object form
/// (`{verb, applied_form, rationale[, spec_ref]}`) and the legacy string form.
fn parse_unapplied_verb_entry(x: &Value) -> Option<UnappliedVerb> {
    if let Some(obj) = x.as_object() {
        let verb = obj.get("verb").and_then(Value::as_str)?.to_string();
        let applied_form = obj
            .get("applied_form")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let rationale = obj
            .get("rationale")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let spec_ref = parse_spec_slice_ref(obj);
        Some(UnappliedVerb {
            verb,
            applied_form,
            rationale,
            spec_ref,
        })
    } else {
        x.as_str().map(|s| UnappliedVerb {
            verb: s.to_string(),
            applied_form: String::new(),
            rationale: String::new(),
            spec_ref: None,
        })
    }
}

/// Parse the self-review claude reply into a [`SelfReviewResult`]. Strips
/// optional code fences and slices between the first `{` and last `}`.
/// Returns `None` when the reply does not contain a parseable JSON object.
pub fn parse_self_review_object(raw: &str) -> Option<SelfReviewResult> {
    let cleaned = strip_fences(raw);
    let sliced = slice_json_object(&cleaned)?;
    let v: Value = serde_json::from_str(sliced).ok()?;
    if !v.is_object() {
        return None;
    }
    let all_applied = v
        .get("all_applied")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let unapplied = v
        .get("unapplied")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(parse_unapplied_verb_entry).collect())
        .unwrap_or_default();
    Some(SelfReviewResult {
        all_applied,
        unapplied,
    })
}

// ---------- fence runner + finding translators (cluster F, folded in S1a.7b.2) ----------

/// Run `ra-query` with the given args and parse stdout as JSON. Returns
/// `Err` with a short reason on spawn / non-zero exit / unparseable JSON.
///
/// Delegates to `ra_query::RaQueryClient::capture`; args[0] is the subcommand
/// string and the remainder are forwarded as positional arguments.
pub fn run_ra_query(args: &[&str]) -> Result<Value, String> {
    use crate::ra_query::{RaQueryClient, RaQueryOutcome, RaQuerySubcommand};
    let (sub, rest) = match args {
        [cmd, rest @ ..] => {
            let sub = match *cmd {
                "callers" => RaQuerySubcommand::Callers,
                "unwraps" => RaQuerySubcommand::Unwraps,
                "complexity" => RaQuerySubcommand::Complexity,
                "clones" => RaQuerySubcommand::Clones,
                "pub-surface" => RaQuerySubcommand::PubSurface,
                "crate-health" => RaQuerySubcommand::CrateHealth,
                other => return Err(format!("unknown ra-query subcommand: {other}")),
            };
            (sub, rest)
        }
        [] => return Err("ra-query: empty args".into()),
    };
    match RaQueryClient::capture(sub, rest) {
        RaQueryOutcome::Ok(v) => Ok(v),
        RaQueryOutcome::BinaryMissing => Err("spawn ra-query: binary not found".into()),
        RaQueryOutcome::ProcessFailed { stderr } => {
            Err(format!("ra-query exit: {}", stderr.trim()))
        }
        RaQueryOutcome::MalformedJson { detail } => Err(format!("parse ra-query json: {detail}")),
    }
}

// ---------- run_fence pipeline (brief Y.3) ----------

/// Emit the substrate-broken `ra_query_unavailable` Blocker finding. Used by
/// [`run_fence`] on any ra-query invocation failure (spawn / non-zero exit /
/// parse error) — one finding per call, discarding any partial findings.
fn fence_fail_closed(reason: &str, detail: &str) -> Vec<ReviewFinding> {
    vec![ReviewFinding {
        file: None,
        line: None,
        severity: Severity::Blocker,
        origin: FindingOrigin::Mechanical {
            tool: "ra-query".into(),
            rule: Some("ra_query_unavailable".into()),
        },
        category: "fence".into(),
        message: format!(
            "ra-query unavailable in reviewer container ({reason}): {detail} — substrate must be repaired before briefs can ship"
        ),
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }]
}

/// Run the deterministic mechanical fence pipeline against the diff between
/// `origin/<base_branch>` and `HEAD` in `workspace`. For each fence row in
/// `FENCE_MATRIX`, selects changed `*.rs` files according to the row's
/// `FenceScope` column, invokes the appropriate ra-query subcommand, and
/// folds the JSON output into [`ReviewFinding`]s with
/// [`FindingOrigin::Mechanical`].
///
/// Fail-closed (Y.5): if `ra-query` is unavailable in the reviewer container
/// or any `run_ra_query` invocation fails (spawn error, non-zero exit, parse
/// error), `run_fence` returns exactly ONE Blocker finding with
/// `rule = Some("ra_query_unavailable")` and discards any partial findings.
/// One Blocker is the substrate-broken signal; further findings would be
/// unreliable. Pre-fence worktree cleanup hiccups after a successful fence
/// pass are best-effort and do NOT override collected findings.
pub fn run_fence(workspace: &Path, base_branch: &str) -> Vec<ReviewFinding> {
    let all_changed = match git_diff::changed_rs_files_via_git(workspace, base_branch) {
        Ok(v) => v,
        Err(e) => return fence_fail_closed("git_diff_failed", &e),
    };

    let mut findings = Vec::new();
    for (kind, _, _, scope) in FENCE_MATRIX {
        if *kind == FenceKind::CallersZero {
            continue;
        }
        match metric_fences_for_scope(&all_changed, *kind, *scope, workspace) {
            Ok(more) => findings.extend(more),
            Err((reason, detail)) => return fence_fail_closed(reason, &detail),
        }
    }

    // Callers fence (Y.4): SrcOnly scope — callers-zero checks non-test sources only.
    let src_only: Vec<String> = all_changed
        .iter()
        .filter(|f| !is_tests_path(f))
        .cloned()
        .collect();
    match run_callers_fence(workspace, base_branch, &src_only) {
        Ok(more) => findings.extend(more),
        Err((reason, detail)) => return fence_fail_closed(reason, &detail),
    }

    findings
}

/// True iff `path` is under a `tests/` directory (top-level or nested).
fn is_tests_path(path: &str) -> bool {
    path.starts_with("tests/") || path.contains("/tests/")
}

/// Run one metric fence row (`kind`) over the files selected by `scope`.
/// Returns all findings on success; returns `(reason, detail)` on any
/// ra-query failure so the caller routes through [`fence_fail_closed`].
fn metric_fences_for_scope(
    all_changed: &[String],
    kind: FenceKind,
    scope: FenceScope,
    workspace: &Path,
) -> Result<Vec<ReviewFinding>, (&'static str, String)> {
    let mut out = Vec::new();
    for f in all_changed {
        if scope == FenceScope::SrcOnly && is_tests_path(f) {
            continue;
        }
        let abs = workspace.join(f);
        if !abs.is_file() {
            continue;
        }
        out.extend(run_metric_fence_for_file(kind, f, &abs)?);
    }
    Ok(out)
}

/// Run a single metric fence (`kind`) for one changed `.rs` file and fold the
/// JSON output into findings. Returns `(reason, detail)` on any ra-query
/// failure so the caller can route through [`fence_fail_closed`].
fn run_metric_fence_for_file(
    kind: FenceKind,
    rel: &str,
    abs: &Path,
) -> Result<Vec<ReviewFinding>, (&'static str, String)> {
    let abs_s = abs.to_string_lossy().into_owned();
    match kind {
        FenceKind::Complexity => {
            let json = run_ra_query(&[
                "complexity",
                &abs_s,
                "--threshold",
                "15",
                "--format",
                "json",
            ])
            .map_err(|e| ("complexity_query_failed", e))?;
            Ok(complexity_to_findings(rel, &json))
        }
        FenceKind::Unwraps => {
            let json = run_ra_query(&["unwraps", &abs_s, "--severity", "low", "--format", "json"])
                .map_err(|e| ("unwraps_query_failed", e))?;
            Ok(unwraps_to_findings(rel, &json))
        }
        FenceKind::CallersZero => Ok(Vec::new()),
    }
}

/// Build the Warn finding emitted when the pre-diff worktree cannot be
/// created (e.g. read-only workspace mount in the reviewer container).
/// The callers fence is skipped; metric fences (complexity, unwraps) still ran.
fn callers_fence_skipped_finding(e: &str) -> ReviewFinding {
    ReviewFinding {
        file: None,
        line: None,
        severity: Severity::Warn,
        origin: FindingOrigin::Mechanical {
            tool: "ra-query".into(),
            rule: Some("callers_fence_skipped".into()),
        },
        category: "fence".into(),
        message: format!(
            "callers fence skipped: pre-diff worktree creation failed (git worktree add: {e}). \
             Likely a read-only workspace mount; complexity/unwraps fences still ran. \
             Restore writability of `.git/worktrees/` in the reviewer container to re-enable \
             the callers-zero check."
        ),
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }
}

/// Run the callers fence for all changed files: create a pre-diff worktree,
/// iterate via [`callers_fence_loop`], and clean up unconditionally.
///
/// On ROFS worktree-creation failure returns `Ok` with a single Warn finding
/// (not a substrate error — the reviewer container mounts the workspace
/// read-only by design). On ra-query failure inside the loop returns `Err`
/// for [`run_fence`] to route through [`fence_fail_closed`].
fn run_callers_fence(
    workspace: &Path,
    base_branch: &str,
    changed: &[String],
) -> Result<Vec<ReviewFinding>, (&'static str, String)> {
    let pre = match create_pre_diff_worktree(workspace, base_branch) {
        Ok(p) => p,
        Err(e) => return Ok(vec![callers_fence_skipped_finding(&e)]),
    };
    let result = callers_fence_loop(workspace, &pre, changed);
    cleanup_pre_diff_worktree(&pre);
    result
}

/// Iterate `changed` through [`run_callers_fence_for_file`]. Separated from
/// [`run_callers_fence`] so cleanup runs unconditionally regardless of `?`
/// propagation.
fn callers_fence_loop(
    workspace: &Path,
    pre: &Path,
    changed: &[String],
) -> Result<Vec<ReviewFinding>, (&'static str, String)> {
    let removed = removed_pub_items(workspace, pre, changed);
    let mut out = Vec::new();
    for f in changed {
        let abs = workspace.join(f);
        if !abs.is_file() {
            continue;
        }
        out.extend(run_callers_fence_for_file(workspace, pre, f, &removed)?);
    }
    Ok(out)
}

/// Collect the (kind, name) pairs of pub items REMOVED by the diff: present
/// in the pre-diff worktree's surface of a changed file, absent from the
/// post-side (including files deleted outright — their post surface is
/// empty). An added item matching a removed pair is a relocation (a MOVE),
/// not a new pub: its caller graph is pre-existing reality, so the
/// dead-on-arrival split-brain signal does not apply (the FENCE_MATRIX
/// CallersZero row's own rationale: "NOT a metric on pre-existing code";
/// brf_work_1906_memory_crate_v1 — a spec-anchored zero-caller placeholder
/// moved by a Portage was flagged as new). Surface failures here degrade
/// toward the empty set — fewer exclusions, never fewer findings — and the
/// per-file classification still surfaces the failure as a meta-finding.
fn removed_pub_items(workspace: &Path, pre: &Path, changed: &[String]) -> Vec<(String, String)> {
    let mut removed = Vec::new();
    for f in changed {
        let (Ok(pre_items), Ok(post_items)) =
            (pub_surface_at(pre, f), pub_surface_at(workspace, f))
        else {
            continue;
        };
        for p in &pre_items {
            if !post_items
                .iter()
                .any(|q| q.name == p.name && q.kind == p.kind)
            {
                removed.push((p.kind.clone(), p.name.clone()));
            }
        }
    }
    removed
}

/// Filter [`run_fence`] output to the findings the coder's pre-commit belt
/// must fail on: real code-quality blockers (complexity, unwraps,
/// callers-zero), excluding the `ra_query_unavailable` substrate
/// signal.
///
/// Tool-absence is not a coder defect: the coder image ships `ra-query`, and a
/// missing or broken tool must degrade open (mirroring the callers gate's
/// `opt-in-via-ra-query-presence` invariant) rather than hard-block the coder.
/// The reviewer is the suspenders — it runs the same [`run_fence`] and, with a
/// rust toolchain in its image, enforces every Blocker (the substrate signal
/// included). Returns borrows so the caller can `emit_finding` each without a
/// clone.
pub fn coder_blocking_fence_findings(findings: &[ReviewFinding]) -> Vec<&ReviewFinding> {
    findings
        .iter()
        .filter(|f| matches!(f.severity, Severity::Blocker))
        .filter(|f| !is_ra_query_unavailable(f))
        .collect()
}

/// True when `f` is the `run_fence` fail-closed marker emitted when `ra-query`
/// itself cannot run (rule `ra_query_unavailable`) — a substrate signal, not a
/// code-quality defect.
fn is_ra_query_unavailable(f: &ReviewFinding) -> bool {
    matches!(
        &f.origin,
        FindingOrigin::Mechanical { rule: Some(r), .. } if r == "ra_query_unavailable"
    )
}

/// Run the per-file callers fence: diff post- vs pre-worktree pub surface,
/// and for each newly-introduced pub item ask ra-query who calls it. Zero
/// callers = Blocker (split-brain candidate); unresolved = Warn. Returns
/// `(reason, detail)` for ra-query / pub-surface failures so the caller
/// can route through `fail_closed`.
fn run_callers_fence_for_file(
    workspace: &Path,
    pre: &Path,
    f: &str,
    removed: &[(String, String)],
) -> Result<Vec<ReviewFinding>, (&'static str, String)> {
    let mut out = Vec::new();
    let post = pub_surface_at(workspace, f);
    let pre_items = pub_surface_at(pre, f);
    let mut new_items = match classify_new_pub_items(f, post, pre_items) {
        Ok(items) => items,
        Err(meta) => {
            let rf = *meta;
            return Err(("pub_surface_unresolved", rf.message));
        }
    };
    // Relocation awareness: an item whose (kind, name) was removed elsewhere
    // in the same diff is a MOVE, not a new pub — see removed_pub_items.
    new_items.retain(|i| {
        !removed
            .iter()
            .any(|(kind, name)| *kind == i.kind && *name == i.name)
    });
    for item in new_items {
        let abs_s = workspace.join(f).to_string_lossy().into_owned();
        let pos = format!("{}:{}:{}", abs_s, item.line, item.col);
        match callers_at(workspace, &pos, item.col) {
            Ok(Some(0)) => out.push(callers_zero_finding(f, &item)),
            Ok(Some(_)) => {}
            Ok(None) => out.push(callers_unresolved_finding(f, &item, &pos)),
            Err(e) => return Err(("callers_query_failed", format!("{pos}: {e}"))),
        }
    }
    Ok(out)
}

/// Decide how to react to a (post, pre) pub-surface pair for one file.
/// On either-side failure, return the meta-finding the caller must emit
/// instead of running difference/callers — v3 regression: pre-side failure
/// must not cascade into N callers_zero false-positives on pre-existing
/// pub items.
fn classify_new_pub_items(
    file: &str,
    post: Result<Vec<PubItem>, String>,
    pre: Result<Vec<PubItem>, String>,
) -> Result<Vec<PubItem>, Box<ReviewFinding>> {
    match (post, pre) {
        (Err(e), _) => Err(Box::new(pub_surface_unresolved_finding(file, "post", &e))),
        (_, Err(e)) => Err(Box::new(pub_surface_unresolved_finding(file, "pre", &e))),
        (Ok(post_items), Ok(pre_items)) => Ok(difference(&post_items, &pre_items)),
    }
}

fn create_pre_diff_worktree(workspace: &Path, base_branch: &str) -> Result<PathBuf, String> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let path =
        std::env::temp_dir().join(format!("agentry-pre-diff-{}-{}", std::process::id(), nanos,));
    let out = Command::new("git")
        .arg("worktree")
        .arg("add")
        .arg("--detach")
        .arg(&path)
        .arg(format!("origin/{base_branch}"))
        .current_dir(workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("spawn git worktree add: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "exit {:?}: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).trim(),
        ));
    }
    Ok(path)
}

fn cleanup_pre_diff_worktree(path: &Path) {
    let _ = Command::new("git")
        .arg("worktree")
        .arg("remove")
        .arg("--force")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn callers_at(workspace: &Path, pos: &str, col: usize) -> Result<Option<usize>, String> {
    if col == 0 {
        return Ok(None);
    }
    let workspace_s = workspace.to_string_lossy().into_owned();
    let json = run_ra_query(&["callers", pos, "-p", &workspace_s, "-f", "json"])?;
    if let Some(arr) = json.get("callers").and_then(Value::as_array) {
        Ok(Some(arr.len()))
    } else {
        Ok(json.as_array().map(|arr| arr.len()))
    }
}

fn difference(post: &[PubItem], pre: &[PubItem]) -> Vec<PubItem> {
    post.iter()
        .filter(|p| {
            !pre.iter()
                .any(|q| q.name == p.name && q.kind == p.kind && q.file == p.file)
        })
        .cloned()
        .collect()
}

fn callers_zero_finding(file: &str, item: &PubItem) -> ReviewFinding {
    ReviewFinding {
        file: Some(file.to_string()),
        line: Some(item.line as u32),
        severity: fence_severity(FenceKind::CallersZero),
        origin: FindingOrigin::Mechanical {
            tool: "ra-query".into(),
            rule: Some("callers_zero".into()),
        },
        category: "fence".into(),
        message: format!(
            "split-brain candidate: new pub item `{}` has zero callers in workspace",
            item.name,
        ),
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }
}

fn pub_surface_unresolved_finding(file: &str, side: &str, detail: &str) -> ReviewFinding {
    ReviewFinding {
        file: Some(file.to_string()),
        line: None,
        severity: Severity::Warn,
        origin: FindingOrigin::Mechanical {
            tool: "ra-query".into(),
            rule: Some("pub_surface_unresolved".into()),
        },
        category: "fence".into(),
        message: format!(
            "callers fence skipped for `{file}`: {side}-diff pub-surface unresolved ({detail}) — please verify integration manually",
        ),
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }
}

fn callers_unresolved_finding(file: &str, item: &PubItem, pos: &str) -> ReviewFinding {
    ReviewFinding {
        file: Some(file.to_string()),
        line: Some(item.line as u32),
        severity: Severity::Warn,
        origin: FindingOrigin::Mechanical {
            tool: "ra-query".into(),
            rule: Some("callers_unresolved".into()),
        },
        category: "fence".into(),
        message: format!(
            "callers query could not resolve `{}` at {pos} — please verify integration manually",
            item.name,
        ),
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }
}

fn fence_severity(kind: FenceKind) -> Severity {
    FENCE_MATRIX
        .iter()
        .find(|(k, _, _, _)| *k == kind)
        .map(|(_, _, s, _)| *s)
        .unwrap_or(Severity::Blocker)
}

fn mechanical_fence_finding(
    file: &str,
    line: Option<u32>,
    rule: &str,
    kind: FenceKind,
    message: String,
) -> ReviewFinding {
    ReviewFinding {
        file: Some(file.to_string()),
        line,
        severity: fence_severity(kind),
        origin: FindingOrigin::Mechanical {
            tool: "ra-query".into(),
            rule: Some(rule.into()),
        },
        category: "fence".into(),
        message,
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }
}

/// Fold a `ra-query complexity --threshold 15 --format json` response into
/// Mechanical findings. The CLI flag does the threshold filtering, so every
/// function present in the output is over-budget.
pub fn complexity_to_findings(file: &str, json: &Value) -> Vec<ReviewFinding> {
    let mut out = Vec::new();
    let functions = match json.get("functions").and_then(Value::as_array) {
        Some(a) => a,
        None => return out,
    };
    for fn_v in functions {
        let name = fn_v.get("name").and_then(Value::as_str).unwrap_or("");
        let line = fn_v.get("line").and_then(Value::as_u64).map(|n| n as u32);
        let cognitive = fn_v.get("cognitive").and_then(Value::as_u64).unwrap_or(0);
        out.push(mechanical_fence_finding(
            file,
            line,
            "complexity",
            FenceKind::Complexity,
            format!("{name}: cognitive complexity {cognitive} exceeds threshold"),
        ));
    }
    out
}

/// Fold a `ra-query unwraps --severity low --format json` response into
/// Mechanical findings. Emits one finding per `unwrap` call site, each
/// carrying the body line (not the function header line). Functions whose
/// `unwraps` array is absent or empty contribute no findings.
///
/// `expect` sites are NOT findings: the fence's enforcement surface is the
/// mechanical reviewer's `clippy --workspace --all-targets -- -D warnings`,
/// whose only unwrap-class lint is `unwrap_used` — `expect_used` is
/// intentionally absent from the workspace lint policy (`.expect("context")`
/// is idiomatic in tests and in panic-with-context code, Cargo.toml
/// `[workspace.lints.clippy]`). A fence blocking a class clippy never
/// enforces is a false-red with no downstream confirmation
/// (INV-reviewer_fence-scope-parity, class dimension).
pub fn unwraps_to_findings(file: &str, json: &Value) -> Vec<ReviewFinding> {
    let mut out = Vec::new();
    let functions = match json.get("functions").and_then(Value::as_array) {
        Some(a) => a,
        None => return out,
    };
    for fn_v in functions {
        let name = fn_v.get("name").and_then(Value::as_str).unwrap_or("?");
        let sites = match fn_v.get("unwraps").and_then(Value::as_array) {
            Some(a) => a,
            None => continue,
        };
        for u in sites {
            let line = u.get("line").and_then(Value::as_u64).map(|n| n as u32);
            let method = u.get("method").and_then(Value::as_str).unwrap_or("unwrap");
            if method == "expect" {
                continue;
            }
            out.push(mechanical_fence_finding(
                file,
                line,
                "unwraps",
                FenceKind::Unwraps,
                format!("{name}: {method} call"),
            ));
        }
    }
    out
}

/// Parse one `ra-query unwraps <file> --format json` response into a list
/// of `Severity::Warn` findings, one per unwrap site. The `file` arg
/// names the source file ra-query was invoked on; the JSON's top-level
/// `file` field is preferred when present (and falls back to `file`).
///
/// Each finding's message is `<file>:<line>:<fqn>` per the brief, with
/// the unwrap method and severity appended in parens for triage. The
/// origin is `Mechanical { tool: "ra-query", rule: Some("unwraps") }`.
///
/// Returns an empty vec on any of: missing `functions` array, missing
/// `unwraps` array per function, or unparseable line numbers — the
/// caller treats absence of findings as "this file is clean".
pub fn parse_unwraps_findings(file: &str, json: &Value) -> Vec<ReviewFinding> {
    let mut out = Vec::new();
    let functions = match json.get("functions").and_then(Value::as_array) {
        Some(a) => a,
        None => return out,
    };
    let json_file = json.get("file").and_then(Value::as_str).unwrap_or(file);
    for fn_v in functions {
        let fn_name = fn_v
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("?")
            .to_string();
        let unwraps = match fn_v.get("unwraps").and_then(Value::as_array) {
            Some(a) => a,
            None => continue,
        };
        for u in unwraps {
            let line_u64 = u.get("line").and_then(Value::as_u64).unwrap_or(0);
            let line: u32 = line_u64.try_into().unwrap_or(u32::MAX);
            let method = u.get("method").and_then(Value::as_str).unwrap_or("unwrap");
            let severity_str = u.get("severity").and_then(Value::as_str).unwrap_or("low");
            let message =
                format!("{json_file}:{line}:{fn_name} ({method}, severity={severity_str})");
            out.push(ReviewFinding {
                file: Some(json_file.to_owned()),
                line: Some(line),
                severity: Severity::Warn,
                origin: FindingOrigin::Mechanical {
                    tool: RA_QUERY_TOOL.into(),
                    rule: Some(UNWRAPS_CATEGORY.into()),
                },
                category: UNWRAPS_CATEGORY.into(),
                message,
                suggested_fix: None,
                prohibitions: Vec::new(),
                requirements: Vec::new(),
            });
        }
    }
    out
}

/// Parse `ra-query callers <pos> --format json` to a single caller count.
/// Mirrors the existing pub-surface stage's `.callers | length` jq
/// expression — a missing or non-array `callers` field reads as zero so
/// "shape we did not recognise" cannot turn into a Blocker downstream.
pub fn parse_callers_count(json: &Value) -> u64 {
    json.get("callers")
        .and_then(Value::as_array)
        .map(|a| a.len() as u64)
        .unwrap_or(0)
}

// ---------- ra-query pre-pass (Phase 2.2 #87, folded in S1a.7b.3) ----------

/// Outcome of [`ra_query_pre_pass`]. Carries Warn-severity informational
/// findings (`unwraps`/`complexity`/`callers`) on success, or a
/// `skipped_reason` when the pre-pass could not run (binary missing,
/// ra-query call failed). Skip is non-blocking — the runner emits a
/// `ra-query pre-pass skipped` event and continues to LLM-only review.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RaQueryPrePass {
    pub findings: Vec<ReviewFinding>,
    pub skipped_reason: Option<String>,
}

/// Pre-pass parser for `ra-query unwraps --severity high --format json`.
/// Mirrors [`unwraps_to_findings`] but emits Warn-severity findings tagged
/// `category = "unwraps"` so the LLM-prompt summary distinguishes them.
pub fn prepass_unwraps_to_findings(file: &str, json: &Value) -> Vec<ReviewFinding> {
    let mut out = unwraps_to_findings(file, json);
    for f in &mut out {
        f.severity = Severity::Warn;
        f.category = "unwraps".into();
    }
    out
}

/// Pre-pass parser for `ra-query complexity --threshold 15 --format json`.
/// Emits Warn-severity findings tagged `category = "complexity"`.
pub fn prepass_complexity_to_findings(file: &str, json: &Value) -> Vec<ReviewFinding> {
    let mut out = complexity_to_findings(file, json);
    for f in &mut out {
        f.severity = Severity::Warn;
        f.category = "complexity".into();
    }
    out
}

/// Pre-pass parser for one `ra-query callers <pos> -f json` response. Emits
/// a single zero-callers Warn finding when the response lists no callers,
/// or an empty vec otherwise. Accepts either `{"callers": [...]}` or a bare
/// JSON array — same shapes the [`run_fence`] callers helper handles.
pub fn prepass_callers_to_findings(
    file: &str,
    item_name: &str,
    line: u32,
    json: &Value,
) -> Vec<ReviewFinding> {
    let count = json
        .get("callers")
        .and_then(Value::as_array)
        .map(|a| a.len())
        .or_else(|| json.as_array().map(|a| a.len()))
        .unwrap_or(0);
    if count != 0 {
        return Vec::new();
    }
    vec![ReviewFinding {
        file: Some(file.to_string()),
        line: Some(line),
        severity: Severity::Warn,
        origin: FindingOrigin::Mechanical {
            tool: "ra-query".into(),
            rule: Some("callers_zero".into()),
        },
        category: "callers".into(),
        message: format!("pub item `{item_name}` has zero callers in workspace"),
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }]
}

/// Run the ra-query pre-pass against `workspace`'s diff vs `base_branch`.
/// For each changed `*.rs` file outside `tests/`, calls `ra-query unwraps`,
/// `ra-query complexity`, and (per pub item from `ra-query pub-surface`)
/// `ra-query callers`, folding the results into Warn-severity findings.
///
/// Skip-friendly (Phase 2.2): missing binary or any ra-query failure
/// returns a [`RaQueryPrePass`] with `skipped_reason` populated and an
/// empty `findings` vec — the caller emits `{"msg":"ra-query pre-pass
/// skipped","reason":"<short>"}` and continues with LLM-only review. This
/// is intentionally distinct from the fail-closed [`run_fence`] which
/// blocks on substrate failure: the pre-pass is informational, the fence
/// is gatekeeping.
pub fn ra_query_pre_pass(workspace: &Path, base_branch: &str) -> RaQueryPrePass {
    if !ra_query_present() {
        return RaQueryPrePass {
            findings: Vec::new(),
            skipped_reason: Some("ra-query binary missing".into()),
        };
    }
    let changed = match prepass_changed_rs_files(workspace, base_branch) {
        Ok(v) => v,
        Err(e) => {
            return RaQueryPrePass {
                findings: Vec::new(),
                skipped_reason: Some(format!("git diff failed: {e}")),
            };
        }
    };
    let workspace_s = workspace.to_string_lossy().into_owned();
    let mut findings = Vec::new();
    for f in &changed {
        let abs = workspace.join(f);
        if !abs.is_file() {
            continue;
        }
        match prepass_file_findings(workspace, &workspace_s, f) {
            Ok(more) => findings.extend(more),
            Err(reason) => {
                return RaQueryPrePass {
                    findings: Vec::new(),
                    skipped_reason: Some(reason),
                };
            }
        }
    }
    RaQueryPrePass {
        findings,
        skipped_reason: None,
    }
}

/// Run the three ra-query pre-pass tools (unwraps, complexity, callers) for
/// a single changed `.rs` file. Returns collected Warn findings on success,
/// or a `skipped_reason` string on any ra-query failure so the caller can
/// emit a skip and continue with LLM-only review.
fn prepass_file_findings(
    workspace: &Path,
    workspace_s: &str,
    f: &str,
) -> Result<Vec<ReviewFinding>, String> {
    let abs = workspace.join(f);
    let abs_s = abs.to_string_lossy().into_owned();
    let mut findings = Vec::new();

    let j = run_ra_query(&["unwraps", &abs_s, "--severity", "high", "--format", "json"])
        .map_err(|e| format!("ra-query unwraps failed: {e}"))?;
    findings.extend(prepass_unwraps_to_findings(f, &j));

    let j = run_ra_query(&[
        "complexity",
        &abs_s,
        "--threshold",
        "15",
        "--format",
        "json",
    ])
    .map_err(|e| format!("ra-query complexity failed: {e}"))?;
    findings.extend(prepass_complexity_to_findings(f, &j));

    let items =
        pub_surface_at(workspace, f).map_err(|e| format!("ra-query pub-surface failed: {e}"))?;
    findings.extend(prepass_callers_findings(workspace_s, f, &abs_s, &items)?);

    Ok(findings)
}

/// Run `ra-query callers` for every pub item in `items` (skipping col==0
/// entries that ra-query cannot resolve). Returns collected Warn findings.
fn prepass_callers_findings(
    workspace_s: &str,
    f: &str,
    abs_s: &str,
    items: &[PubItem],
) -> Result<Vec<ReviewFinding>, String> {
    let mut out = Vec::new();
    for item in items {
        if item.col == 0 {
            continue;
        }
        let pos = format!("{}:{}:{}", abs_s, item.line, item.col);
        let j = run_ra_query(&["callers", &pos, "-p", workspace_s, "-f", "json"])
            .map_err(|e| format!("ra-query callers failed: {e}"))?;
        out.extend(prepass_callers_to_findings(
            f,
            &item.name,
            item.line as u32,
            &j,
        ));
    }
    Ok(out)
}

fn prepass_changed_rs_files(workspace: &Path, base_branch: &str) -> Result<Vec<String>, String> {
    let range = format!("origin/{base_branch}...HEAD");
    let out = Command::new("git")
        .arg("diff")
        .arg("--name-only")
        .arg(&range)
        .current_dir(workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("spawn git diff: {e}"))?;
    if !out.status.success() {
        return Err(format!("git diff exit {:?}", out.status.code()));
    }
    let s = String::from_utf8_lossy(&out.stdout);
    Ok(s.lines()
        .filter(|line| {
            line.ends_with(".rs") && !line.starts_with("tests/") && !line.contains("/tests/")
        })
        .map(|l| l.to_string())
        .collect())
}

// ---------- parse_findings (cluster E neighbour, folded in S1a.7c) ----------

const SALVAGE_BUDGET: usize = 4096;

/// Strip optional code fences, slice between first `[` and last `]`, parse
/// as a JSON array of finding-shape objects. On any failure, salvage the
/// reply as a single `format_deviation` Blocker finding so the rework loop
/// has a concrete handle. Returns the emit-ready findings.
pub fn parse_findings(response: &str, agent_id: &str) -> Vec<ReviewFinding> {
    let cleaned = strip_fences(response);
    let primary = slice_json_array(&cleaned);
    if let Some(s) = primary {
        if let Ok(Value::Array(a)) = serde_json::from_str::<Value>(s) {
            return a
                .into_iter()
                .map(|v| convert_finding(&v, agent_id))
                .collect();
        }
    }
    let fallback = slice_last_json_array(&cleaned);
    if let Some(fb) = fallback {
        if let Ok(Value::Array(a)) = serde_json::from_str::<Value>(fb) {
            emit_event(serde_json::json!({
                "msg": "reviewer parser: salvaged trailing JSON array after first-pass slice failed",
                "primary_bytes": primary.map(|p| p.len()).unwrap_or(0),
                "fallback_bytes": fallback.unwrap_or("").len(),
            }));
            return a
                .into_iter()
                .map(|v| convert_finding(&v, agent_id))
                .collect();
        }
    }
    vec![salvage_format_deviation(&cleaned, agent_id)]
}

fn salvage_format_deviation(raw: &str, agent_id: &str) -> ReviewFinding {
    let head = head_bytes(raw, SALVAGE_BUDGET);
    emit_event(serde_json::json!({
        "msg": "reviewer prose-reply salvaged as format_deviation",
        "bytes": head.len(),
    }));
    // PORT NOTE: bash emitted severity:"error" here (not in the Severity
    // enum). Daemon-side deserialization rejected it, leaving the rework
    // loop without a blocker handle. The Rust port emits Blocker — same
    // intent (rework needed because the review couldn't be parsed) but
    // serializes correctly.
    ReviewFinding {
        file: None,
        line: None,
        severity: Severity::Blocker,
        origin: FindingOrigin::Model {
            reviewer_agent_id: agent_id.to_string(),
        },
        category: "format_deviation".into(),
        message: head,
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }
}

fn convert_finding(v: &Value, agent_id: &str) -> ReviewFinding {
    let severity = parse_severity(v.get("severity").and_then(Value::as_str));
    let category = v
        .get("category")
        .and_then(Value::as_str)
        .unwrap_or("other")
        .to_string();
    let message = v
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let prohibitions = string_array_field(v, "prohibitions");
    let requirements = string_array_field(v, "requirements");
    ReviewFinding {
        file: None,
        line: None,
        severity,
        origin: FindingOrigin::Model {
            reviewer_agent_id: agent_id.to_string(),
        },
        category,
        message,
        suggested_fix: None,
        prohibitions,
        requirements,
    }
}

// ---------- coder-binary helpers (cluster G, folded in S1a.7c) ----------

/// Bash regex `-v[1-9][0-9]*$` — true for `agentry-self-host-v1`,
/// `agentry-self-host-v12`, etc. False for v0 (the v0 topology runs the
/// local commit/push exitpoint path).
pub fn is_v1_plus_topology(name: &str) -> bool {
    let bytes = name.as_bytes();
    if bytes.len() < 3 {
        return false;
    }
    let mut digit_start = bytes.len();
    while digit_start > 0 && bytes[digit_start - 1].is_ascii_digit() {
        digit_start -= 1;
    }
    if digit_start == bytes.len() {
        return false;
    }
    if digit_start < 2 || bytes[digit_start - 1] != b'v' || bytes[digit_start - 2] != b'-' {
        return false;
    }
    let digits = &bytes[digit_start..];
    let first = digits[0];
    (b'1'..=b'9').contains(&first) && digits[1..].iter().all(|b| b.is_ascii_digit())
}

/// Bash: `grep -qE '^(### [0-9]+\. |CREATE |UPDATE |REPLACE |DELETE |MOVE )'`.
/// True when the issue body contains explicit verb syntax somewhere on a
/// line — bare `CREATE foo`, `### 12. UPDATE foo`, etc.
pub fn body_has_verb_syntax(body: &str) -> bool {
    body.lines().any(line_starts_with_verb)
}

fn line_starts_with_verb(line: &str) -> bool {
    line_starts_with_bare_verb(line) || line_starts_with_numbered_heading(line)
}

/// True when `line` starts with one of the five bare verb tokens.
fn line_starts_with_bare_verb(line: &str) -> bool {
    line.starts_with("CREATE ")
        || line.starts_with("UPDATE ")
        || line.starts_with("REPLACE ")
        || line.starts_with("DELETE ")
        || line.starts_with("MOVE ")
}

/// True when `line` matches `### <N>. ` where `<N>` is one or more ASCII digits.
fn line_starts_with_numbered_heading(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("### ") else {
        return false;
    };
    let Some(dot_pos) = rest.find(". ") else {
        return false;
    };
    dot_pos > 0 && rest[..dot_pos].bytes().all(|b| b.is_ascii_digit())
}

// ---------- preflight-criterion helpers (cluster G, folded in S1a.7c) ----------

/// Tool name embedded in `FindingOrigin::Mechanical` for every
/// preflight-criterion smell finding. Matches the bash heredoc's
/// `emit_finding warn preflight-criterion criterion-quality "..."` call
/// site verbatim so the daemon-side projector / dashboard attribution
/// does not drift.
pub const PREFLIGHT_TOOL: &str = "preflight-criterion";

/// Category embedded in every preflight-criterion smell finding.
/// Matches the bash heredoc.
pub const PREFLIGHT_CATEGORY: &str = "criterion-quality";

/// Smell 1 — `expected == "0"`, baseline numeric > 100, cmd contains
/// `wc -l`. The criterion looks like a count-zero filter but the
/// baseline is huge: the filter is almost certainly too broad and will
/// surface false positives.
pub fn smell_huge_baseline_zero_expected(
    cmd: &str,
    baseline: &str,
    expected: &str,
) -> Option<ReviewFinding> {
    if expected != "0" {
        return None;
    }
    if !is_ascii_digits(expected) || !is_ascii_digits(baseline) {
        return None;
    }
    let baseline_n: u64 = baseline.parse().ok()?;
    if baseline_n <= 100 {
        return None;
    }
    if !cmd.contains("wc -l") {
        return None;
    }
    Some(preflight_warn_finding(format!(
        "criterion baseline ({baseline}) is far from expected ({expected}) — likely false positives if filter is naive"
    )))
}

/// Smell 2 — cmd contains the literal `grep -v 'mod tests'` filter.
/// Canonical broken pattern from #51: the filter strips lines that
/// literally contain `mod tests` but does not exclude `#[cfg(test)]`
/// scopes, so test code still leaks past the count.
pub fn smell_grep_v_mod_tests(cmd: &str) -> Option<ReviewFinding> {
    if !cmd.contains("grep -v 'mod tests'") {
        return None;
    }
    Some(preflight_warn_finding(
        "grep -v 'mod tests' filters lines containing literal text but not #[cfg(test)] scopes; use a Rust-aware tool like ra-query or cfdb instead".to_string(),
    ))
}

/// Smell 3 — cmd contains `wc -l` AND does NOT contain `#[cfg(test)]`.
/// Counting lines without an explicit test-scope exclusion likely
/// includes test code in the baseline.
pub fn smell_wc_l_without_cfg_test(cmd: &str) -> Option<ReviewFinding> {
    if !cmd.contains("wc -l") {
        return None;
    }
    if cmd.contains("#[cfg(test)]") {
        return None;
    }
    Some(preflight_warn_finding(
        "counting via wc -l without test-scope exclusion may include test code".to_string(),
    ))
}

/// `DoneReason.cause` discriminant emitted by preflight-criterion-runner
/// when one of the blocking smell heuristics (smell-1 or smell-2) fires.
pub const PREFLIGHT_SMELL_CAUSE: &str = "preflight_smell";

/// Returns the first blocking preflight-criterion smell finding for the
/// given criterion, or `None` if neither smell-1 nor smell-2 fires. The
/// runner emits the returned finding (Warn severity, operator-visible
/// trace) and then `done failed` with cause [`PREFLIGHT_SMELL_CAUSE`].
///
/// Order is deliberate and contractual: smell-1 (huge baseline + zero
/// expected) is checked before smell-2 (canonical `grep -v 'mod tests'`)
/// so a criterion that trips both surfaces the more specific
/// false-positive signal first. Smell-3 (`wc -l` without `#[cfg(test)]`)
/// is excluded — it stays advisory and the runner handles it separately
/// after the blocking-smell short-circuit.
pub fn first_blocking_preflight_smell(
    cmd: &str,
    baseline: &str,
    expected: &str,
) -> Option<ReviewFinding> {
    smell_huge_baseline_zero_expected(cmd, baseline, expected)
        .or_else(|| smell_grep_v_mod_tests(cmd))
}

fn preflight_warn_finding(message: String) -> ReviewFinding {
    ReviewFinding {
        file: None,
        line: None,
        severity: Severity::Warn,
        origin: FindingOrigin::Mechanical {
            tool: PREFLIGHT_TOOL.into(),
            rule: None,
        },
        category: PREFLIGHT_CATEGORY.into(),
        message,
        suggested_fix: None,
        prohibitions: Vec::new(),
        requirements: Vec::new(),
    }
}

fn is_ascii_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

// ---------- god_fn_rule (cluster G, folded in S1a.7c) ----------

pub const MAX_LOC: u32 = 100;
pub const MAX_CYCLOMATIC: u32 = 15;
pub const MAX_PARAMS: u32 = 5;

/// STUB — real impl in Slice B #954
pub fn check_god_fn(_workspace_root: &Path) -> Vec<ReviewFinding> {
    Vec::new()
}

// ---------- divergence-identity backstop (#1737 R2b) ----------

/// Build the disagreement set for the **divergence-identity backstop**: each
/// `ReworkEntry::RootCause` in `current` whose `divergence` string is
/// identical to the matching entry (by `finding_ordinal`) in `prior` produces
/// one `DisagreementSummary`. An identical divergence means round N+1 would
/// repeat round N's failure with the same declared approach — a mechanical
/// identity signal (artifact diff on the wire, never a model judgment).
///
/// Both rounds' entries are serialised into the `rationale` field so the
/// captain can adjudicate from the payload without reading traces. Entries
/// with no matching prior ordinal, entries where either side is `Conflict`,
/// and entries where divergence strings differ are silently skipped — they
/// are not identity failures.
#[must_use]
pub fn rework_divergence_identity_disagreements(
    current: &orchestrator_types::ReworkDecision,
    prior: &orchestrator_types::ReworkDecision,
    findings: &[PriorFinding],
) -> Vec<orchestrator_types::lifecycle::DisagreementSummary> {
    current
        .entries
        .iter()
        .filter_map(|current_entry| {
            let orchestrator_types::ReworkEntry::RootCause {
                finding_ordinal,
                divergence,
                ..
            } = current_entry
            else {
                return None;
            };
            let prior_entry = prior
                .entries
                .iter()
                .find(|e| e.finding_ordinal() == *finding_ordinal)?;
            let orchestrator_types::ReworkEntry::RootCause {
                divergence: prior_divergence,
                ..
            } = prior_entry
            else {
                return None;
            };
            if divergence != prior_divergence {
                return None;
            }
            let finding_msg = findings
                .get(*finding_ordinal)
                .map(|f| f.message.as_str())
                .unwrap_or("(finding not found)");
            let prior_json =
                serde_json::to_string(prior_entry).unwrap_or_else(|_| "{}".to_string());
            let current_json =
                serde_json::to_string(current_entry).unwrap_or_else(|_| "{}".to_string());
            Some(orchestrator_types::lifecycle::DisagreementSummary {
                verb: finding_msg.to_owned(),
                applied_form: format!(
                    "divergence identity: same declared approach as prior round: '{divergence}'"
                ),
                rationale: format!(
                    "prior round entry: {prior_json}\ncurrent round entry: {current_json}"
                ),
                spec_ref: None,
                lane: orchestrator_types::lifecycle::DisagreementLane::Park,
            })
        })
        .collect()
}

/// Divergence-identity park discriminator for the write-pass early exit.
///
/// Returns `Some(disagreements)` when `current` contains one or more
/// `RootCause` entries whose `divergence` is identical to the matching entry
/// in `prior` — a mechanical signal that the same finding survived a full
/// rework round with an unchanged declared approach. Parks via
/// `CAUSE_REWORK_CONFLICT_DISAGREED`, budget-neutral, carrying both rounds'
/// entries in the payload for captain adjudication. Returns `None` when all
/// divergence strings differ (genuinely different approaches) or when no
/// prior–current ordinal match exists.
#[must_use]
pub fn rework_divergence_identity_park_decision(
    current: &orchestrator_types::ReworkDecision,
    prior: &orchestrator_types::ReworkDecision,
    findings: &[PriorFinding],
) -> Option<Vec<orchestrator_types::lifecycle::DisagreementSummary>> {
    let disagreements = rework_divergence_identity_disagreements(current, prior, findings);
    if disagreements.is_empty() {
        None
    } else {
        Some(disagreements)
    }
}
