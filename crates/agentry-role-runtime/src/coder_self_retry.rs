/// Bounded in-runner self-retry on acceptance or self-review failure.
/// Derives from `agent_contract.md ## CoderSelfRetry`. Value 2 is the
/// doctrine default — acceptance and self-review each get up to 2 fix
/// attempts before the exitpoint emits `done failed`.
pub struct CoderSelfRetry {
    pub max_attempts: u32,
}

/// IO adapter injected into `CoderSelfRetry` retry methods.
///
/// Generic bound (`T: CoderIo`) rather than `dyn CoderIo` so static dispatch
/// keeps the retry hot path inlinable and avoids object-safety issues if any
/// IO method becomes async.
///
/// NOTE on `stream_claude` return type: the brief spec sketched
/// `-> anyhow::Result<()>`, but the retry loop needs the reply text for the
/// self-review parse step. `Option<String>` is used instead — `Some(reply)`
/// on success, `None` for any soft-fail (ClaudeFailed or TranscriptEmpty).
/// The `IoImpl` adapter in `coder_claude_runner` emits a warn event before
/// returning `None`.
pub trait CoderIo {
    /// Run the acceptance command. Returns `Ok(())` on pass, `Err(stderr)` on fail.
    fn run_acceptance(&mut self, cmd: &str) -> Result<(), Vec<u8>>;
    /// Stage all working-tree changes (`git add -A` equivalent).
    fn stage_all(&mut self) -> std::io::Result<()>;
    /// Diff the staged index against the merge-base with `origin/<base_branch>`.
    fn diff_staged_against_base(&mut self, base_branch: &str) -> String;
    /// Stream a claude prompt. Returns `Some(reply)` on success, `None` on soft-fail.
    fn stream_claude(&mut self, brief_id: &str, tag: &str, prompt: &str) -> Option<String>;
    /// Diff working tree against HEAD for acceptance retry prompt context.
    fn diff_working_tree_head(&mut self) -> String;
    /// Commit staged disagreement work. Delegates to `commit_disagreement_work`
    /// with the workspace path baked by the concrete adapter.
    fn commit_disagreement(
        &mut self,
        brief_id: &str,
        issue_title: &str,
    ) -> Result<CommitDisagreementOutcome, String>;
    /// Push the current branch to origin after a disagreement commit.
    /// Delegates to `push_disagreement_branch` with the workspace path
    /// baked by the concrete adapter.
    fn push_disagreement(&mut self, brief_id: &str) -> Result<(), String>;
}

const ACCEPTANCE_ERR_TAIL: usize = 50;

/// Extra retries granted when an acceptance failure is dominated by
/// cosmetic-class clippy lints (pedantic/nursery/doc-markdown/lifetime
/// elision/etc). Capped to bound wall-clock runtime — see
/// `specs/concepts/agent_contract.md ## CoderSelfRetry` cosmetic-bonus
/// section. Adds to `DEFAULT_MAX_ATTEMPTS` only when
/// [`is_cosmetic_lint_dominated`] returns `true` for the failure output
/// AND `self.max_attempts > 0` (a zero-retry config opts out of the
/// bonus entirely — zero means zero).
pub const COSMETIC_LINT_BONUS: u32 = 3;

// Compile-time bounds on COSMETIC_LINT_BONUS. Lives in src/ (not in the
// test file) so the guard fires on `cargo build --lib`, `cargo check`,
// and any consumer compile — not only when this crate's tests are built.
const _: () = assert!(
    COSMETIC_LINT_BONUS >= 1,
    "COSMETIC_LINT_BONUS must be at least 1 to actually help",
);
const _: () = assert!(
    COSMETIC_LINT_BONUS <= 8,
    "COSMETIC_LINT_BONUS must stay capped (<=8) to bound runtime",
);

/// Cosmetic-class clippy lint names. A failure whose error output is
/// dominated by these is granted [`COSMETIC_LINT_BONUS`] extra retries
/// on top of [`CoderSelfRetry::DEFAULT_MAX_ATTEMPTS`]. These are
/// polish-only lints — pedantic/nursery groups, doc-markdown, lifetime
/// elision, redundant-closure, manual-contains, single-match-else — that
/// the coder typically fixes incrementally and can churn on across the
/// default 2-attempt budget without converging.
const COSMETIC_LINT_NAMES: &[&str] = &[
    "clippy::pedantic",
    "clippy::nursery",
    "clippy::doc_markdown",
    "clippy::needless_lifetimes",
    "clippy::manual_contains",
    "clippy::single_match_else",
    "clippy::redundant_closure_for_method_calls",
    "clippy::missing_errors_doc",
    "clippy::missing_panics_doc",
    "clippy::must_use_candidate",
    "clippy::module_name_repetitions",
    "clippy::cast_possible_truncation",
    "clippy::cast_sign_loss",
    "clippy::cast_lossless",
    "clippy::semicolon_if_nothing_returned",
];

/// Return `true` when the acceptance failure output is dominated by
/// cosmetic-class clippy lints (see [`COSMETIC_LINT_NAMES`]). Dominance
/// rule: at least one cosmetic lint name appears in `output`, AND no
/// `error[E####]` compile error appears (compile errors are never
/// cosmetic). Empty input is not cosmetic-dominated.
pub fn is_cosmetic_lint_dominated(output: &str) -> bool {
    if output.is_empty() {
        return false;
    }
    if output.contains("error[E") {
        return false;
    }
    COSMETIC_LINT_NAMES.iter().any(|name| output.contains(name))
}

use crate::bundle::BriefContext;
use crate::git_diff::CommitDisagreementOutcome;
use crate::parse_util::tail_lines;
use crate::precommit_gate::{
    classify_self_review_unapplied, parse_self_review_object, SelfReviewClassification,
    SelfReviewResult, UnappliedVerb,
};
use crate::prompt::{build_self_review_prompt, VERB_FIDELITY_EQUILIBRIUM_FRAME};
use crate::trace::{emit_done, emit_event, emit_finding, mech_finding};
use orchestrator_types::lifecycle::{DisagreementLane, DisagreementSummary};
use orchestrator_types::{DoneReason, EventVerdict, FindingOrigin, ReviewFinding, Severity};
use serde_json::json;

impl CoderSelfRetry {
    pub const DEFAULT_MAX_ATTEMPTS: u32 = 2;
    pub const DEFAULT: Self = Self {
        max_attempts: Self::DEFAULT_MAX_ATTEMPTS,
    };

    /// Step 2: acceptance self-check with bounded retries per
    /// `specs/concepts/agent_contract.md ## CoderSelfRetry`.
    ///
    /// Returns `Ok(())` once acceptance passes; `Err(())` after the terminal
    /// `done failed` was emitted on retry exhaustion.
    #[allow(clippy::result_unit_err)]
    pub fn run_acceptance<T: CoderIo>(&self, ctx: &BriefContext, io: &mut T) -> Result<(), ()> {
        let mut ac_retries = 0u32;
        let mut effective_max = self.max_attempts;
        loop {
            match io.run_acceptance(&ctx.acceptance) {
                Ok(()) => {
                    emit_event(json!({"msg": "acceptance passed (self-check)"}));
                    return Ok(());
                }
                Err(err) => {
                    let detail = tail_lines(&err, ACCEPTANCE_ERR_TAIL);
                    emit_event(json!({
                        "error": "acceptance failed (self-check)",
                        "detail": detail,
                    }));
                    emit_finding(&mech_finding("cargo", "acceptance", &detail));

                    // Tier-aware retry budget: a cosmetic-class clippy storm
                    // (pedantic/nursery/doc-markdown/etc.) is the failure
                    // shape that exhausted the default budget on graph-specs-rust
                    // brf_work_gsr_102 v1/v2/v3 — grant capped bonus retries
                    // once we have evidence of the shape. The bonus is sticky
                    // (latched once observed) so a coder that partially fixes
                    // and re-trips cosmetic lints stays on the extended budget.
                    //
                    // A `self.max_attempts == 0` caller has opted out of all
                    // retries — the bonus MUST NOT silently grant 3 free
                    // attempts. Zero means zero.
                    if self.max_attempts > 0
                        && effective_max == self.max_attempts
                        && is_cosmetic_lint_dominated(&detail)
                    {
                        effective_max = self.max_attempts.saturating_add(COSMETIC_LINT_BONUS);
                        emit_event(json!({
                            "msg": "cosmetic-lint dominated failure: granting bonus retries",
                            "bonus": COSMETIC_LINT_BONUS,
                            "new_max": effective_max,
                        }));
                    }

                    if ac_retries >= effective_max {
                        emit_done(
                            EventVerdict::Failed,
                            Some(DoneReason {
                                cause: "acceptance_failed_after_retries".into(),
                                exit_code: None,
                                disagreements: Vec::new(),
                            }),
                        );
                        return Err(());
                    }

                    ac_retries += 1;
                    emit_event(json!({
                        "msg": "acceptance self-retry",
                        "attempt": ac_retries,
                        "max": effective_max,
                    }));

                    let wt_diff = io.diff_working_tree_head();
                    let retry_prompt = build_acceptance_retry_prompt(&detail, &wt_diff);
                    let stream_tag = format!(".coder-retry-ac-{ac_retries}");
                    let _ = io.stream_claude(&ctx.brief_id, &stream_tag, &retry_prompt);
                }
            }
        }
    }

    /// Step 4: self-review (verb completeness) soft-fail per
    /// `specs/concepts/agent_contract.md ## CoderSelfRetry`.
    ///
    /// Returns `Ok(())` when all verbs are applied or the call soft-fails.
    /// Returns `Err(())` after the terminal `done failed` was emitted (either
    /// `self_review_unapplied_after_retries` or `self_review_disagreed`).
    #[allow(clippy::result_unit_err)]
    pub fn run_self_review<T: CoderIo>(
        &self,
        ctx: &BriefContext,
        staged_diff: &str,
        io: &mut T,
    ) -> Result<(), ()> {
        let max_retries = self.max_attempts;
        let mut sr_retry = 0u32;
        let mut current_diff = staged_diff.to_string();

        loop {
            emit_event(json!({"msg": "running self-review (verb completeness)"}));
            let prompt = build_self_review_prompt(&ctx.issue_body, &current_diff);
            let Some(reply) = io.stream_claude(&ctx.brief_id, ".self-review", &prompt) else {
                return Ok(());
            };
            let Some(parsed) = parse_self_review_reply(&reply) else {
                return Ok(());
            };
            if parsed.all_applied {
                emit_event(json!({"msg": "self-review: all verbs applied"}));
                return Ok(());
            }

            match classify_self_review_unapplied(&parsed.unapplied) {
                SelfReviewClassification::Disagreement(disagreements) => {
                    handle_self_review_disagreement(ctx, disagreements, io);
                    return Err(());
                }
                SelfReviewClassification::BareFailure => {
                    emit_unapplied_verb_findings(&parsed.unapplied);
                    emit_event(json!({"error": "self-review found unapplied verbs"}));

                    if sr_retry >= max_retries {
                        emit_done(
                            EventVerdict::Failed,
                            Some(DoneReason {
                                cause: "self_review_unapplied_after_retries".into(),
                                exit_code: None,
                                disagreements: Vec::new(),
                            }),
                        );
                        return Err(());
                    }

                    sr_retry += 1;
                    current_diff = self_review_retry_round(
                        ctx,
                        &parsed.unapplied,
                        &current_diff,
                        sr_retry,
                        max_retries,
                        io,
                    );
                }
            }
        }
    }
}

/// Commit staged work and emit the appropriate terminal `Done` event for
/// a self-review disagreement, routing through ONE of two lanes:
///
/// - **Lane-1 (all `GroundedSelfAdjudication`)**: every divergence is
///   decided by an enforced authority (each record carries a non-null
///   `spec_ref`). Emits `done shipped` with cause
///   `self_review_lane_1` carrying the records so the reviewer can
///   verify post-hoc that each citation adjudicates the tension (#1741b).
///   The brief proceeds without captain park.
/// - **Lane-2 (any `Park` record)**: at least one divergence has no
///   citable authority. Emits `done failed` with cause
///   `self_review_disagreed` — existing park semantics preserved
///   byte-for-byte (`BriefEvent::CoderDisagreed →
///   OperatorDecision`).
///
/// The host (`run_self_review`) is unchanged — the lane decision lives
/// entirely here, as a delegation from the `Disagreement` arm.
fn handle_self_review_disagreement<T: CoderIo>(
    ctx: &BriefContext,
    disagreements: Vec<DisagreementSummary>,
    io: &mut T,
) {
    let all_lane_1 = disagreements
        .iter()
        .all(|d| d.lane == DisagreementLane::GroundedSelfAdjudication);

    if all_lane_1 {
        emit_event(json!({
            "msg": "self-review: all divergences grounded by enforced authority (lane-1), shipping with resolution records",
            "disagreement_count": disagreements.len(),
        }));
    } else {
        emit_event(json!({
            "msg": "self-review: deliberate disagreement, parking for captain decision",
            "disagreement_count": disagreements.len(),
        }));
    }

    match io.commit_disagreement(&ctx.brief_id, &ctx.issue_title) {
        Ok(CommitDisagreementOutcome::Committed(sha)) => {
            emit_event(json!({
                "msg": "committed staged work pre-disagreement-emit",
                "branch": ctx.branch,
                "sha": sha,
            }));
            match io.push_disagreement(&ctx.brief_id) {
                Ok(()) => {
                    emit_event(json!({
                        "msg": "pushed disagreement branch to origin",
                        "branch": ctx.branch,
                    }));
                }
                Err(detail) => {
                    emit_event(json!({
                        "warn": "push_disagreement_branch failed; local commit at sha is preserved but unpushed",
                        "detail": detail,
                        "sha": sha,
                    }));
                }
            }
        }
        Ok(CommitDisagreementOutcome::NothingStaged) => {
            emit_event(json!({
                "msg": "no staged work to commit pre-disagreement-emit; skipping",
                "branch": ctx.branch,
            }));
        }
        Err(detail) => {
            emit_event(json!({
                "warn": "pre-disagreement commit failed; captain accept will see empty diff",
                "detail": detail,
            }));
        }
    }

    if all_lane_1 {
        emit_done(
            EventVerdict::Shipped,
            Some(DoneReason {
                cause: orchestrator_types::CAUSE_SELF_REVIEW_LANE_1.into(),
                exit_code: None,
                disagreements,
            }),
        );
    } else {
        emit_done(
            EventVerdict::Failed,
            Some(DoneReason {
                cause: orchestrator_types::CAUSE_SELF_REVIEW_DISAGREED.into(),
                exit_code: None,
                disagreements,
            }),
        );
    }
}

/// Emit one blocker finding per unapplied verb (completeness category,
/// origin `coder-self-review`).
fn emit_unapplied_verb_findings(unapplied: &[UnappliedVerb]) {
    for v in unapplied {
        emit_finding(&ReviewFinding {
            file: None,
            line: None,
            severity: Severity::Blocker,
            origin: FindingOrigin::Model {
                reviewer_agent_id: "coder-self-review".into(),
            },
            category: "completeness".into(),
            message: format!(
                "unapplied verb: {} (coder did: {}, rationale: {})",
                v.verb,
                v.applied_form_or_dash(),
                v.rationale_or_dash()
            ),
            suggested_fix: None,
            prohibitions: Vec::new(),
            requirements: Vec::new(),
        });
    }
}

/// Dispatch one self-review retry round: emit the attempt event, build
/// and stream the retry prompt, re-stage, and return the refreshed
/// staged-vs-base diff for the next iteration.
fn self_review_retry_round<T: CoderIo>(
    ctx: &BriefContext,
    unapplied: &[UnappliedVerb],
    current_diff: &str,
    attempt: u32,
    max_retries: u32,
    io: &mut T,
) -> String {
    emit_event(json!({
        "msg": "self-review unapplied; attempting self-retry",
        "attempt": attempt,
        "max": max_retries,
    }));

    let unapplied_summary = unapplied
        .iter()
        .map(|v| format!("  - {}", v.verb))
        .collect::<Vec<_>>()
        .join("\n");
    let retry_prompt = build_self_review_retry_prompt(&unapplied_summary, current_diff);
    let stream_tag = format!(".coder-retry-sr-{attempt}");
    let _ = io.stream_claude(&ctx.brief_id, &stream_tag, &retry_prompt);

    let _ = io.stage_all();
    io.diff_staged_against_base(&ctx.base_branch)
}

/// Parse a self-review claude reply into a structured result. Returns `None`
/// when the reply has no parseable JSON — caller degrades to "proceed to
/// commit" (soft-fail).
fn parse_self_review_reply(reply: &str) -> Option<SelfReviewResult> {
    if let Some(p) = parse_self_review_object(reply) {
        return Some(p);
    }
    if reply.contains('{') && reply.contains('}') {
        emit_event(json!({"warn": "self-review response not a JSON object; proceeding"}));
    } else {
        emit_event(json!({"warn": "self-review response missing JSON braces; proceeding"}));
    }
    None
}

/// Build the acceptance retry prompt sent to claude after a failed acceptance
/// run. Pure — no IO.
pub(crate) fn build_acceptance_retry_prompt(failure_detail: &str, current_diff: &str) -> String {
    format!(
        "The acceptance command failed. Fix the issues described below, then stop.\n\
         Operate only inside /workspace. Do not revert correct changes.\n\
         \n\
         ACCEPTANCE FAILURE OUTPUT:\n\
         {failure_detail}\n\
         \n\
         CURRENT DIFF (what was changed before the gate ran):\n\
         {current_diff}\n\
         \n\
         Fix the failing checks so the acceptance command passes.\n"
    )
}

/// Build the self-review retry prompt sent to claude after unapplied verbs
/// were detected. Pure — no IO.
pub(crate) fn build_self_review_retry_prompt(unapplied_summary: &str, staged_diff: &str) -> String {
    let mut s = format!(
        "The self-review check found unapplied verbs. Apply each genuinely-missed verb now.\n\
         Operate only inside /workspace. Do not revert already-applied changes.\n\
         \n\
         UNAPPLIED VERBS:\n\
         {unapplied_summary}\n\
         \n\
         CURRENT STAGED DIFF (what has been applied so far):\n\
         {staged_diff}\n\
         \n"
    );
    s.push_str(VERB_FIDELITY_EQUILIBRIUM_FRAME);
    s.push('\n');
    s
}
