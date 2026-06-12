//! Self-review / rework classification family — relocated byte-for-byte from
//! `precommit_gate.rs` (#1949 P1, Regime-A mechanical relocation). Public
//! items keep their canonical `precommit_gate::*` paths via `pub use` shims
//! in `precommit_gate.rs`.

use serde_json::Value;

use crate::bundle::{string_array_field, PriorFinding};
use crate::parse_util::{slice_json_object, strip_fences};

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
