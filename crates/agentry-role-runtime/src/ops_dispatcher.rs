//! ops-dispatcher — idle gate check, SETNX autoloader lock claim, and
//! backlog selection (#692 Slice A + #948 Slice B).
//!
//! Slice A: re-verify fleet idle state, then attempt
//! `SET agentry:autoloader:in_flight NX EX <ttl>`.
//! Slice B: pure eligibility filtering + scoring to pick exactly one forge
//! open issue from the backlog. Brief authoring and dispatch are Slice C.
//!
//! The backlog-selection core (`select_backlog_issue`) is pure and
//! side-effect-free so the peer `tests/` target can drive it without live
//! I/O.
//!
//! Per `specs/concepts/dreaming.md ### OpsDispatcher`.

use orchestrator_infra::redis_io;
use orchestrator_types::lifecycle::{BriefState, BriefStateRecord};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use std::collections::HashSet;

/// Redis key for the single-session autoloader lock.
/// Per `specs/concepts/dreaming.md ## OpsDispatcher`: one ops-dispatcher
/// session may be active at a time; TTL is `idle_seconds * 2` (min 120s).
pub const AUTOLOADER_LOCK_KEY: &str = "agentry:autoloader:in_flight";

const BRIEF_STATE_KEY_PATTERN: &str = "agentry:brief:*:state";
const SCAN_COUNT: usize = 100;
const MIN_LOCK_TTL_SECONDS: u64 = 120;

/// Scan `agentry:brief:*:state` records and return `true` when at least one
/// brief is in `Submitted` or `Walking` state.
///
/// Per `specs/concepts/dreaming.md ## OpsDispatcher` — idle gate: if any brief
/// has transitioned to `Walking` since the trigger was emitted, the runner exits
/// without dispatching.
///
/// Graceful degradation: Redis or parse errors on individual state keys are
/// silently skipped (the key may have expired between SCAN and GET); a SCAN
/// failure propagates as `Err` so the caller can surface it as a trace event.
pub async fn check_any_in_flight(conn: &mut ConnectionManager) -> Result<bool, String> {
    let keys = redis_io::scan_match(conn, BRIEF_STATE_KEY_PATTERN, SCAN_COUNT)
        .await
        .map_err(|e| format!("scan_match brief:*:state failed: {e}"))?;

    for key in keys {
        let raw: Option<String> = match conn.get(&key).await {
            Ok(v) => v,
            Err(_) => continue,
        };
        let Some(raw) = raw else { continue };
        let Ok(record) = serde_json::from_str::<BriefStateRecord>(&raw) else {
            continue;
        };
        if matches!(
            record.state,
            BriefState::Submitted | BriefState::Walking { .. }
        ) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Attempt `SET agentry:autoloader:in_flight NX EX <ttl>`.
///
/// Returns `Ok(true)` when the lock was claimed (this session is now the sole
/// active ops-dispatcher), `Ok(false)` when the key already exists (a concurrent
/// session holds the lock).
///
/// TTL is `idle_seconds_observed * 2` clamped to a minimum of 120 s so the lock
/// outlives the expected session wall-time without requiring an explicit release.
/// Per `specs/concepts/dreaming.md ## OpsDispatcher`.
pub async fn try_claim_autoloader_lock(
    conn: &mut ConnectionManager,
    idle_seconds_observed: u64,
) -> Result<bool, String> {
    let ttl_secs = (idle_seconds_observed.saturating_mul(2)).max(MIN_LOCK_TTL_SECONDS);
    redis_io::set_nx_ex(conn, AUTOLOADER_LOCK_KEY, "1", ttl_secs)
        .await
        .map_err(|e| format!("SET NX EX {AUTOLOADER_LOCK_KEY} failed: {e}"))
}

// =============================================================================
// Backlog selection — pure, unit-testable core (#948 Slice B)
// =============================================================================

/// A single open forge issue surfaced by the ops-dispatcher for backlog
/// selection.
///
/// All fields are pre-populated from the forge open-issue list by the I/O
/// layer before `select_backlog_issue` is called; the selection function
/// itself does no I/O. Per `specs/concepts/dreaming.md ## ForgeIssue`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgeIssue {
    /// Forge issue number (machine anchor).
    pub number: u64,
    /// Issue title, e.g. `"fix: reaper misclassifies idle window"`.
    /// Used for priority-tier detection (`fix:` / `feat:` / `fence:`).
    pub title: String,
    /// Label names attached to the issue on the forge.
    /// Used to detect the `blocked` label.
    pub labels: Vec<String>,
    /// Issue body text. Parsed for `blocked by #N` dependency references.
    pub body: String,
    /// Captain-estimated lines of change. Used as the secondary sort key
    /// (smallest first). `None` means unknown; treated as `u32::MAX` when
    /// comparing.
    pub estimated_loc: Option<u32>,
}

/// Priority tier derived from the issue title prefix.
/// Lower value = higher priority.
fn title_priority(title: &str) -> u8 {
    if title.starts_with("fix:") {
        0
    } else if title.starts_with("feat:") {
        1
    } else if title.starts_with("fence:") {
        2
    } else {
        3
    }
}

/// Parse every `blocked by #N` reference from `body` and return the issue
/// numbers. Case-insensitive; accepts optional colon and surrounding
/// whitespace between "blocked by" and "#N".
///
/// Promoted to `pub` for reuse by `mission_gatherer::derive_candidate_fields`
/// — the canonical blocked-by resolver; do NOT duplicate this parser.
pub fn parse_blocked_by_numbers(body: &str) -> Vec<u64> {
    let mut result = Vec::new();
    let lower = body.to_ascii_lowercase();
    let needle = "blocked by";
    let mut search_start = 0usize;
    while let Some(rel) = lower[search_start..].find(needle) {
        let abs = search_start + rel;
        let after = &body[abs + needle.len()..];
        let after = after.trim_start_matches(|c: char| c.is_whitespace() || c == ':');
        if let Some(n) = parse_blocked_issue_number(after) {
            result.push(n);
        }
        search_start = abs + 1;
    }
    result
}

/// Parse a blocked-by issue number from the text fragment immediately after
/// "blocked by". `after` must start with `#` followed by ASCII digits;
/// returns `None` otherwise or when the digit sequence is empty.
fn parse_blocked_issue_number(after: &str) -> Option<u64> {
    let after_hash = after.strip_prefix('#')?;
    let end = after_hash
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(after_hash.len());
    if after_hash[..end].is_empty() {
        return None;
    }
    after_hash[..end].parse::<u64>().ok()
}

/// Return `true` when `issue` is eligible for dispatch.
///
/// Eligibility requires ALL of the following (per
/// `specs/concepts/dreaming.md ### OpsDispatcher — Backlog selection`):
/// 1. Not labelled `blocked` (case-insensitive label name comparison).
/// 2. Zero unmet `blocked by` dependencies — every `blocked by #N` ref in
///    the body must have N absent from `open_numbers` (i.e. N is closed).
/// 3. No brief already dispatched for this issue number
///    (`issue.number` not in `dispatched_numbers`).
fn is_eligible(
    issue: &ForgeIssue,
    open_numbers: &HashSet<u64>,
    dispatched_numbers: &HashSet<u64>,
) -> bool {
    if issue
        .labels
        .iter()
        .any(|l| l.eq_ignore_ascii_case("blocked"))
    {
        return false;
    }
    for dep in parse_blocked_by_numbers(&issue.body) {
        if open_numbers.contains(&dep) {
            return false;
        }
    }
    !dispatched_numbers.contains(&issue.number)
}

/// Select exactly one issue from the backlog to dispatch a brief for.
///
/// `issues` must contain only OPEN issues (the caller pre-filters by state).
/// `dispatched_issue_numbers` is the set of forge issue numbers for which a
/// brief has already been submitted (cross-checked against the
/// `agentry:briefs` stream by the caller).
///
/// Returns `None` when no eligible issue exists (clean "no eligible open
/// issues; idle" outcome).
///
/// Scoring (per `specs/concepts/dreaming.md ### OpsDispatcher`):
/// - Primary: defect (`fix:`) → 0 < feature (`feat:`) → 1 < fence
///   (`fence:`) → 2 < other → 3 (lower wins).
/// - Secondary: `estimated_loc` ascending (`None` treated as `u32::MAX`).
/// - Tiebreaker: `issue.number` ascending (stable, deterministic).
pub fn select_backlog_issue<'a>(
    issues: &'a [ForgeIssue],
    dispatched_issue_numbers: &HashSet<u64>,
) -> Option<&'a ForgeIssue> {
    let open_numbers: HashSet<u64> = issues.iter().map(|i| i.number).collect();
    let mut eligible: Vec<&ForgeIssue> = issues
        .iter()
        .filter(|i| is_eligible(i, &open_numbers, dispatched_issue_numbers))
        .collect();
    eligible.sort_by_key(|i| {
        (
            title_priority(&i.title),
            i.estimated_loc.unwrap_or(u32::MAX),
            i.number,
        )
    });
    eligible.into_iter().next()
}
