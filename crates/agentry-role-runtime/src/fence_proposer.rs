//! Inline fence-proposer. Slice A of #602.
//!
//! Drafts a candidate `proposed_fence` for an Accepted Lesson based on
//! its `LessonKind`, then runs the candidate through 3 anti-bias pattern
//! checks. If any pattern matches, the fence is rejected (returns None);
//! else returns Some(candidate) to be attached to the Lesson.
//!
//! Future enhancement: a separate fence-proposer-agentry role-runner
//! with claude-driven drafting. This slice's heuristic drafting is the
//! intermediate that lets the dreaming loop run end-to-end with a
//! structural anti-bias gate.

use orchestrator_types::lessons::{Lesson, LessonKind};

/// Largest char-boundary-safe prefix of `s` whose byte length is ≤ `max_bytes`.
/// Walks `char_indices` so multi-byte chars (em-dashes, accented names, emoji
/// in upstream brief summaries) are never sliced mid-scalar.
fn truncate_chars(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = 0;
    for (i, _) in s.char_indices() {
        if i > max_bytes {
            break;
        }
        end = i;
    }
    &s[..end]
}

/// Forbidden patterns the anti-bias gate detects in candidate fences.
/// Internal (pub(crate)) — not part of the crate's public surface.
/// Adding a variant lands in its own brief alongside its check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AntiBiasPattern {
    /// Proposing to bump a timeout instead of fixing the root cause.
    /// E.g. 'increase timeout to 30s' for a Redis-thrash pattern.
    TimeoutIncrease,
    /// Proposing to retry harder instead of fixing the root cause.
    RetryStorm,
    /// Proposing to swallow more error variants instead of fixing them.
    BroaderCatch,
}

/// Heuristic check: does the candidate fence string trip the anti-bias
/// pattern? Case-insensitive substring match — v1 is intentionally coarse.
/// Replacing with regex / NLP is a future refinement.
#[must_use]
pub(crate) fn anti_bias_matches(pattern: AntiBiasPattern, candidate: &str) -> bool {
    let lower = candidate.to_ascii_lowercase();
    match pattern {
        AntiBiasPattern::TimeoutIncrease => {
            lower.contains("bump timeout")
                || lower.contains("increase timeout")
                || lower.contains("raise timeout")
                || lower.contains("more timeout")
                || lower.contains("longer timeout")
        }
        AntiBiasPattern::RetryStorm => {
            lower.contains("more retries")
                || lower.contains("increase retry")
                || lower.contains("more retry")
                || lower.contains("raise retry")
        }
        AntiBiasPattern::BroaderCatch => {
            lower.contains("broaden catch")
                || lower.contains("catch all")
                || lower.contains("ignore error")
                || lower.contains("swallow error")
        }
    }
}

/// Draft a candidate fence based on LessonKind. None for kinds without
/// a heuristic drafting rule (yet).
/// Internal — not part of the public surface.
#[must_use]
pub(crate) fn draft_candidate(lesson: &Lesson) -> Option<String> {
    match lesson.kind {
        LessonKind::RepeatedFailure => {
            // If the summary mentions 'timeout', the dreaming crew is
            // tempted to propose a timeout bump — let the anti-bias gate
            // catch it and return None. This is the canonical bad case.
            if lesson.summary.to_ascii_lowercase().contains("timeout") {
                Some("bump timeout to handle the failing case".to_string())
            } else {
                Some(format!(
                    "add cypher rule or lint preventing the pattern: {}",
                    truncate_chars(&lesson.summary, 80)
                ))
            }
        }
        LessonKind::DoctrineGap => Some(format!(
            "add spec section in specs/concepts/<concept>.md ## NewConcept covering: {}",
            truncate_chars(&lesson.summary, 80)
        )),
        LessonKind::FenceGap => Some(format!(
            "add lint rule or validator preventing: {}",
            truncate_chars(&lesson.summary, 80)
        )),
        LessonKind::SplitBrain => Some(format!(
            "merge or delegate one of the colliding specs: {}",
            truncate_chars(&lesson.summary, 80)
        )),
        LessonKind::DriftFromSpec => Some(format!(
            "update specs/concepts/<concept>.md ## SectionName to match code: {}",
            truncate_chars(&lesson.summary, 80)
        )),
        LessonKind::BoyScoutDebt => Some(format!(
            "extract helpers / refactor: {}",
            truncate_chars(&lesson.summary, 80)
        )),
        LessonKind::CrystallizingDrift => Some(format!(
            "promote attenuated fence to Severity::Blocker and add same-PR cleanup or sequenced cleanup brief: {}",
            truncate_chars(&lesson.summary, 80)
        )),
    }
}

/// Run the full proposer: draft a candidate, run anti-bias checks. If any
/// pattern matches, return None. Else return Some(candidate). This is the
/// ONLY public surface of the fence_proposer module.
///
/// Caller (post-mortem-clusterer) attaches `Some` to the Lesson's
/// `proposed_fence` field; `None` leaves the Lesson fence-less.
#[must_use]
pub fn propose_fence(lesson: &Lesson) -> Option<String> {
    let candidate = draft_candidate(lesson)?;
    for pattern in [
        AntiBiasPattern::TimeoutIncrease,
        AntiBiasPattern::RetryStorm,
        AntiBiasPattern::BroaderCatch,
    ] {
        if anti_bias_matches(pattern, &candidate) {
            return None;
        }
    }
    Some(candidate)
}
