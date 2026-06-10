//! Mission snapshot gatherer — wake observation for the Captain mission loop.
//! Per `specs/concepts/mission.md`.
//!
//! Implements the deterministic read half of the wake (ORIENT/SELECT): loads
//! `MissionIntent` from `.agentry/mission.toml`, gathers offensive candidates
//! via the forge API, reads in-flight brief IDs from Redis, and composes the
//! pure `orient` + `select` fold. All I/O dependencies arrive as parameters so
//! the `mission-wake-runner` binary wires them from the environment and the
//! peer `tests/` crate injects fixtures.

use crate::ops_dispatcher::parse_blocked_by_numbers;
use orchestrator_infra::redis_io;
use orchestrator_types::mission::select;
use orchestrator_types::{orient, BriefId, MissionIntent, MissionState, OffensiveCandidate};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use serde_json::Value;
use std::collections::HashSet;
use std::path::Path;
use std::process::{Command, Stdio};

/// Maximum number of forge issue pages fetched per wake.
///
/// At [`FORGE_PAGE_LIMIT`] issues per page this bounds intake at
/// `MAX_FORGE_PAGES × FORGE_PAGE_LIMIT` open issues. A forge returning
/// perpetually non-empty pages MUST NOT stall the wake: when this ceiling
/// is reached the gatherer returns the collected issues with truncation
/// recorded in the result. Raise the ceiling for repos with more than
/// `MAX_FORGE_PAGES × FORGE_PAGE_LIMIT` open issues when the mission set
/// grows; the constant is the knob, not a magic literal.
///
/// Consumed by `fetch_open_issues_sync` (via `gather_offensive_candidates`),
/// which is called by the `mission-wake-runner` binary.
pub const MAX_FORGE_PAGES: u32 = 10;

/// Gitea issue page size used in list queries. Gitea's max is 50.
const FORGE_PAGE_LIMIT: u32 = 50;

/// Load `MissionIntent` from `<workspace_root>/.agentry/mission.toml`.
///
/// Returns `Ok(None)` when the artifact is absent — a repo without
/// `.agentry/mission.toml` has no standing mission and the wake is a clean
/// no-op (per `specs/concepts/mission.md ## MissionIntent` L2 artifact binding
/// paragraph).
///
/// Consumed by the `mission-wake-runner` binary and the peer `tests/` crate.
pub fn load_mission_intent(workspace_root: &Path) -> Result<Option<MissionIntent>, String> {
    let path = workspace_root.join(".agentry").join("mission.toml");
    if !path.exists() {
        return Ok(None);
    }
    let text =
        std::fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let intent: MissionIntent =
        toml::from_str(&text).map_err(|e| format!("parse {}: {e}", path.display()))?;
    Ok(Some(intent))
}

/// Derive `dep_ready` and `unblock_count` for one objective issue.
///
/// `issue_number` is the objective's forge issue number.
/// `all_open_issues` is the caller-gathered slice of all currently-open forge
/// issues as `(issue_number, body)` pairs.
///
/// Returns `None` when `issue_number` is not present in `all_open_issues`
/// (the issue is closed and is therefore not an offensive candidate).
///
/// `dep_ready = true` iff none of the objective issue's own `blocked by #N`
/// references name an open issue (all its dependencies are satisfied).
/// `unblock_count` is the count of other open issues whose body contains
/// `blocked by #<issue_number>` — how many resolving this issue would unblock.
///
/// Uses `parse_blocked_by_numbers` from `ops_dispatcher` — the canonical
/// blocked-by resolver for the body-text convention; no second parser is
/// written here (per brief constraint).
///
/// Consumed by the `mission-wake-runner` binary (via
/// `gather_offensive_candidates`) and the peer `tests/` crate.
pub fn derive_candidate_fields(
    issue_number: u64,
    all_open_issues: &[(u64, &str)],
) -> Option<(bool, u32)> {
    let open_numbers: HashSet<u64> = all_open_issues.iter().map(|(n, _)| *n).collect();

    let self_body = all_open_issues
        .iter()
        .find(|(n, _)| *n == issue_number)
        .map(|(_, body)| *body)?;

    let blocked_by = parse_blocked_by_numbers(self_body);
    let dep_ready = !blocked_by.iter().any(|dep| open_numbers.contains(dep));

    let unblock_count = all_open_issues
        .iter()
        .filter(|(n, _)| *n != issue_number)
        .filter(|(_, body)| parse_blocked_by_numbers(body).contains(&issue_number))
        .count() as u32;

    Some((dep_ready, unblock_count))
}

/// Gather offensive candidates for all objectives in `intent`.
///
/// Fetches all currently-open issues from the forge (up to
/// [`MAX_FORGE_PAGES`] pages via the raw `api/v1` runner pattern), then
/// derives `dep_ready` and `unblock_count` per
/// `specs/concepts/mission.md ## OffensiveCandidate`. Objectives whose forge
/// issue is closed are excluded. `blast_radius` is hard-set to `0` in v0 —
/// the cfdb cluster resolver is gated to B6 and blast_radius is not a
/// component of the v0 Tier-1 SELECT key (per
/// `specs/concepts/mission.md ## MissionTier`).
///
/// Returns `(candidates, was_truncated)`. `was_truncated = true` means the
/// forge had more open issues than the [`MAX_FORGE_PAGES`] ceiling; the
/// returned candidates are derived from the collected subset.
///
/// Gitea's issue-dependencies API is unpopulated on this forge and MUST NOT
/// be used; body-text `blocked by` parsing is the canonical source.
///
/// Consumed by the `mission-wake-runner` binary.
pub fn gather_offensive_candidates(
    intent: &MissionIntent,
    forge_base_url: &str,
    token: &str,
) -> (Vec<OffensiveCandidate>, bool) {
    let owner = intent.target_repo.owner();
    let repo = intent.target_repo.repo();
    let (raw_issues, truncated) = fetch_open_issues_sync(forge_base_url, owner, repo, token);

    let open_issues: Vec<(u64, &str)> = raw_issues
        .iter()
        .map(|(n, body)| (*n, body.as_str()))
        .collect();

    let candidates = intent
        .objectives
        .iter()
        .filter_map(|obj| {
            derive_candidate_fields(obj.issue_number, &open_issues).map(
                |(dep_ready, unblock_count)| OffensiveCandidate {
                    issue_ref: obj.issue_number,
                    dep_ready,
                    blast_radius: 0,
                    unblock_count,
                },
            )
        })
        .collect();

    (candidates, truncated)
}

/// Read the brief IDs currently in flight for this target repo from
/// `agentry:repo:{slug}:inflight`.
///
/// Per `specs/concepts/mission.md ## MissionState` — the per-repo inflight
/// index is maintained by the daemon (sadd-on-spawn / srem-on-terminal).
/// An empty set is a valid no-in-flight state, not an error.
///
/// Consumed by the `mission-wake-runner` binary.
pub async fn read_in_flight_brief_ids(
    conn: &mut ConnectionManager,
    repo_slug: &str,
) -> Result<Vec<BriefId>, String> {
    let key = format!("agentry:repo:{repo_slug}:inflight");
    let members: Vec<String> = conn
        .smembers(&key)
        .await
        .map_err(|e| format!("SMEMBERS {key}: {e}"))?;
    Ok(members.into_iter().map(BriefId).collect())
}

/// Resolve the forge issue numbers currently being advanced by in-flight briefs.
///
/// For each brief ID in `brief_ids`, reads `agentry:brief:{id}:body` and
/// extracts `payload.issue_number` (the provenance join key, per
/// `specs/concepts/mission.md ## Provenance` — a join over what briefs
/// already record). Missing or unreadable brief bodies are silently skipped.
///
/// Consumed by the `mission-wake-runner` binary.
pub async fn resolve_active_issue_numbers(
    conn: &mut ConnectionManager,
    brief_ids: &[BriefId],
) -> Vec<u64> {
    let mut active = Vec::new();
    for id in brief_ids {
        let brief = match redis_io::fetch_brief_body(conn, &id.0).await {
            Ok(b) => b,
            Err(_) => continue,
        };
        if let Some(n) = brief.payload.get("issue_number").and_then(|v| v.as_u64()) {
            active.push(n);
        }
    }
    active
}

/// Pure wake assembly: compose `orient` and `select` from a pre-gathered snapshot.
///
/// Returns the chosen candidate + rationale (if any) and the full
/// `MissionState`. All I/O has already happened; this function has no side
/// effects and is testable without Redis or forge access.
///
/// `active_issue_numbers` — issue numbers with at least one in-flight brief
/// advancing them; supplied by the caller from
/// `resolve_active_issue_numbers`.
/// `abandoned_issue_numbers` and `escalated_issue_numbers` are empty in v0 —
/// no must-decide-human surface and no descope signal are wired yet; this is
/// an honest empty input, not a guessed derivation. The fold then yields only
/// Pending / Active / Blocked states, which is the truthful v0 state space.
///
/// Consumed by the `mission-wake-runner` binary and the peer `tests/` crate.
pub fn assemble_from_snapshot(
    intent: &MissionIntent,
    candidates: Vec<OffensiveCandidate>,
    in_flight_brief_ids: Vec<BriefId>,
    active_issue_numbers: Vec<u64>,
) -> (Option<(OffensiveCandidate, String)>, MissionState) {
    let state = orient(
        intent,
        candidates,
        in_flight_brief_ids,
        &active_issue_numbers,
        &[],
        &[],
    );
    let chosen = select(intent, &state);
    (chosen, state)
}

/// Fetch the body text of a single forge issue by number.
///
/// Returns the issue body string, or an error if the forge request fails or
/// the response does not contain a `body` field. Empty body is returned as an
/// empty string (not an error) — some issues have no description.
///
/// Consumed by the `mission-wake-runner` binary to provide the FRAME session
/// with the chosen objective's full issue text.
pub fn fetch_single_issue_body(
    forge_base_url: &str,
    owner: &str,
    repo: &str,
    issue_number: u64,
    token: &str,
) -> Result<String, String> {
    let url = format!("{forge_base_url}/api/v1/repos/{owner}/{repo}/issues/{issue_number}");
    let response = http_get_json_forge(&url, token)?;
    let body = response
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    Ok(body)
}

// =============================================================================
// Private forge HTTP helpers
// =============================================================================

/// Decode a single issue JSON object into `(number, body)`.
///
/// Returns `None` when the entry has no valid positive `number` field.
fn parse_issue_entry(issue: &Value) -> Option<(u64, String)> {
    let number = issue.get("number").and_then(Value::as_u64)?;
    if number == 0 {
        return None;
    }
    let body = issue
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    Some((number, body))
}

/// Fetch and decode one page of open issues.
///
/// Returns `None` when the request fails or the page is empty. The bool in
/// `Some((items, full))` is `true` when the page reached the page-size
/// limit — meaning more pages may follow.
fn fetch_issue_page(
    forge_base_url: &str,
    owner: &str,
    repo: &str,
    token: &str,
    page: u32,
) -> Option<(Vec<(u64, String)>, bool)> {
    let url = format!(
        "{forge_base_url}/api/v1/repos/{owner}/{repo}/issues\
         ?state=open&type=issues&page={page}&limit={FORGE_PAGE_LIMIT}"
    );
    let batch = http_get_json_forge(&url, token).ok()?;
    let arr = batch.as_array()?;
    if arr.is_empty() {
        return None;
    }
    let full = arr.len() as u32 >= FORGE_PAGE_LIMIT;
    let items = arr.iter().filter_map(parse_issue_entry).collect();
    Some((items, full))
}

/// Fetch all open forge issues up to [`MAX_FORGE_PAGES`] pages.
///
/// Returns `(issues_as_(number,body), was_truncated)`. The caller receives
/// every `(issue_number, body)` pair collected before the ceiling was reached.
/// `was_truncated = true` when the page loop hit [`MAX_FORGE_PAGES`] and the
/// last page was still full — more issues may exist beyond the ceiling.
fn fetch_open_issues_sync(
    forge_base_url: &str,
    owner: &str,
    repo: &str,
    token: &str,
) -> (Vec<(u64, String)>, bool) {
    let mut all_issues: Vec<(u64, String)> = Vec::new();
    let mut truncated = false;

    for page in 1..=MAX_FORGE_PAGES {
        let (items, full) = match fetch_issue_page(forge_base_url, owner, repo, token, page) {
            Some(r) => r,
            None => break,
        };
        all_issues.extend(items);
        if !full {
            break;
        }
        if page == MAX_FORGE_PAGES {
            truncated = true;
        }
    }

    (all_issues, truncated)
}

/// GET JSON from the forge with `Authorization: token` auth.
///
/// Same `curl` mechanism as `ci_watcher_runner` and the raw `api/v1` runner
/// pattern: spawns `curl -sS -k -H "Authorization: token <T>" <URL>` and
/// parses stdout as JSON. Returns the spawn/non-zero-exit/parse error on `Err`.
fn http_get_json_forge(url: &str, token: &str) -> Result<Value, String> {
    let auth = format!("Authorization: token {token}");
    let out = Command::new("curl")
        .args([
            "-sS",
            "--connect-timeout",
            "10",
            "--max-time",
            "30",
            "-k",
            "-H",
            &auth,
            url,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("spawn curl: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "curl exit {:?}: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).trim(),
        ));
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("parse json: {e}"))
}
