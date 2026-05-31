//! LessonCouncil — 3-lens heuristic deliberation gate for Provisional
//! Lessons. Slice B of #601 (Slice A delivered the data model + dummy
//! always-accept council inline). Each lens is a pure function: it
//! takes a `&Lesson` and returns `LensVote`. The council deliberates
//! with unanimity: 3-of-3 Accept → `LessonStatus::Accepted`; any single
//! Reject → `LessonStatus::Rejected { rationale }` with the dissenting
//! lens's rationale.
//!
//! Future enhancement (per CLAUDE.md §2b): replace each heuristic lens
//! with a claude-driven lens via TeamCreate. The council API stays the
//! same; only the lens bodies change.

use orchestrator_types::lesson_status::LessonStatus;
use orchestrator_types::lessons::Lesson;

/// One lens's verdict. The rationale is required for Reject so the
/// council can surface the dissenting lens's reason in the Lesson's
/// `LessonStatus::Rejected { rationale }` variant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LensVote {
    Accept,
    Reject { rationale: String },
}

/// Root-cause-analyst lens: verifies the evidence trail matches the
/// Lesson's claim. Heuristic v1: Accept if `evidence` is non-empty
/// (the lesson cites at least one brief); Reject if empty (a lesson
/// without evidence is opinion, not learning — per lessons.md). The
/// Lesson constructor should reject empty evidence at construction
/// time, but the lens is the defense-in-depth check.
#[must_use]
pub(crate) fn root_cause_analyst(lesson: &Lesson) -> LensVote {
    if lesson.evidence.is_empty() {
        LensVote::Reject {
            rationale: "empty evidence — Lesson cites no briefs".into(),
        }
    } else {
        LensVote::Accept
    }
}

/// Anti-bias-auditor lens: re-runs anti-bias check against `proposed_fence`.
/// Heuristic v1: Reject if `proposed_fence` is Some and contains "baseline"
/// (case-insensitive) — agentry doctrine forbids baseline files / metric
/// ratchets / allowlists per `feedback_no_tech_debt_for_speed`. Accept
/// otherwise.
#[must_use]
pub(crate) fn anti_bias_auditor(lesson: &Lesson) -> LensVote {
    if let Some(fence) = &lesson.proposed_fence {
        let lower = fence.to_ascii_lowercase();
        if lower.contains("baseline") || lower.contains("allowlist") || lower.contains("ratchet") {
            return LensVote::Reject {
                rationale: format!(
                    "proposed_fence mentions forbidden anti-pattern: {}",
                    &fence[..fence.len().min(80)]
                ),
            };
        }
    }
    LensVote::Accept
}

/// Fence-effectiveness-reviewer lens: verifies the proposed fence is
/// structurally enforceable, not prose-only. Heuristic v1: when
/// `proposed_fence` is Some, require it to contain at least one of the
/// structural-fence keywords: `cypher`, `rule`, `validator`, `lint`, or
/// `spec`. Absent proposed_fence is Accept (no claim to vet — the
/// dreaming crew may not yet have a fence proposal for some patterns).
#[must_use]
pub(crate) fn fence_effectiveness_reviewer(lesson: &Lesson) -> LensVote {
    if let Some(fence) = &lesson.proposed_fence {
        let lower = fence.to_ascii_lowercase();
        let structural = ["cypher", "rule", "validator", "lint", "spec"];
        if !structural.iter().any(|kw| lower.contains(kw)) {
            return LensVote::Reject {
                rationale: format!(
                    "proposed_fence lacks structural keyword (cypher/rule/validator/lint/spec): {}",
                    &fence[..fence.len().min(80)]
                ),
            };
        }
    }
    LensVote::Accept
}

/// Council deliberation. Calls each lens, applies unanimity rule.
/// 3-of-3 Accept → Accepted. Any Reject → Rejected with the FIRST
/// dissenting lens's rationale (deterministic ordering: root_cause,
/// anti_bias, fence_effectiveness — first to dissent wins).
///
/// This is the ONLY public surface of the lesson_council module. The
/// individual lens functions and `LensVote` enum are `pub(crate)` —
/// internal helpers. Peer tests exercise lens behavior through
/// `deliberate`'s `LessonStatus` output, not by calling lens fns directly.
#[must_use]
pub fn deliberate(lesson: &Lesson) -> LessonStatus {
    let votes = [
        root_cause_analyst(lesson),
        anti_bias_auditor(lesson),
        fence_effectiveness_reviewer(lesson),
    ];
    for vote in votes {
        if let LensVote::Reject { rationale } = vote {
            return LessonStatus::Rejected { rationale };
        }
    }
    LessonStatus::Accepted
}
