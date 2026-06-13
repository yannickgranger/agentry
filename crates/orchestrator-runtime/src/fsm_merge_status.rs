//! Forge commit-status publisher driven by FSM transitions, plus the
//! boot-spawned shipped-PR merge sweep.
//!
//! The rail that makes "FSM failed + PR merged" structurally impossible.
//! Branch protection on `develop` requires the [`BRIEF_FSM_SHIPPED_CONTEXT`]
//! status; the daemon is the sole publisher; two deliberately separate
//! thin forge-writes handle the merge endpoint, each in its own bounded
//! context:
//!
//! - `ci_watcher_runner` (role-runner crate) — merges while the
//!   ci-watcher leg is alive and the brief is still Walking.
//! - [`run_shipped_pr_merge_sweep`] (this module, daemon side) — merges
//!   open `auto/*` PRs for briefs that reached terminal Shipped state
//!   AFTER the ci-watcher leg exited (#1956 D2). The two callers are
//!   NOT unified into a shared helper because they live in different
//!   crates (the daemon does not depend on the role-runner crate).
//!   Both are allowlisted in
//!   `.cfdb/queries/arch-ban-role-merge-not-ci-watcher.cypher`.
//!
//! Publication semantics, keyed on `BriefState`:
//!
//! - `Walking { node_id == CI_WATCHER_NODE_NAME, .. }` → `success`.
//!   All prior gates (shipper PR creation, reviewer verdicts, CI green
//!   per ci-watcher's own poll) cleared by definition of the FSM
//!   reaching this node. ci-watcher's subsequent merge call clears its
//!   own status-check requirement.
//! - `Failed { .. }` for an ordinary brief → `failure`. ci-watcher's
//!   merge call is blocked by branch protection; operator UI button greys
//!   out.
//! - `Failed { .. }` for a chained child (`parent_brief` set) → silent
//!   skip. A child's terminal failure is an event about the child's work
//!   only; the parent's earned success on the same head stands (#1852).
//! - All other states → silent skip (Gitea treats absent context as
//!   pending; that's the correct rail-closed default).
//!
//! Per-call I/O is best-effort: any Redis miss, parse error, missing
//! PR number, or forge HTTP failure logs at warn/debug and returns. The
//! status rail MUST NEVER block the FSM driver — a stale status defaults
//! the merge endpoint to a denial, which is the safe outcome.

use orchestrator_infra::config::{ForgeConfig, RedisConfig};
use orchestrator_infra::redis_io;
use orchestrator_types::lifecycle::{BriefState, BriefStateRecord};
use orchestrator_types::{BriefId, Event, EventKind};
use redis::aio::ConnectionManager;
use redis::AsyncCommands;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

/// Gitea commit-status context name. Branch protection on `develop`
/// requires this context in `status_check_contexts`. The daemon's
/// boot-time assertion (Slice C) PATCHes the protection idempotently
/// to include it; the publisher below POSTs to it on every transition.
///
/// The literal is referenced from both this module and the
/// branch-protection bootstrap — keeping it `pub const` here makes the
/// branch-protection caller anchor on the same source.
pub const BRIEF_FSM_SHIPPED_CONTEXT: &str = "brief-fsm-shipped";

/// Node-id of the ci-watcher role across both production topologies
/// (`agentry-self-host-v0`, `doc-self-host-v0`). Anchored on
/// `seed/roles/ci-watcher-agentry-v1.json` `name` field. When the FSM
/// transitions INTO this node, every upstream gate has passed and the
/// rail opens.
pub const CI_WATCHER_NODE_NAME: &str = "ci-watcher-agentry";

/// HTTP timeout for forge calls made by the publisher. Matches the
/// dashboard's `pr_landed_externally` budget (`views.rs:601`) — the
/// publisher must never block the FSM driver loop on a slow forge.
const FORGE_HTTP_TIMEOUT_SECONDS: u64 = 5;

/// Publish a `brief-fsm-shipped` commit status to the forge based on
/// `state`. Called from `lifecycle_driver::projector_task` after every
/// successful `write_state_record`. Best-effort: any failure is
/// swallowed with a tracing entry.
///
/// `forge` is `Option` so test harnesses that spawn projector_task
/// without a Config can pass `None` and exercise the FSM loop without
/// a forge HTTP dependency. Production callers (daemon.rs:544,
/// daemon_resume.rs:313) pass `Some(Arc::new(cfg.forge.clone()))`.
#[tracing::instrument(skip_all, fields(brief = %brief_id.0))]
pub async fn publish_fsm_status(
    conn: &mut ConnectionManager,
    brief_id: &BriefId,
    state: &BriefState,
    forge: Option<&Arc<ForgeConfig>>,
) {
    let Some(status) = status_from_state(state) else {
        return;
    };
    // Chained-child failure guard (#1852): a brief whose parent_brief is set
    // resolves its pr_number to the parent's PR — publishing failure here
    // would clobber the parent's earned success on the same head. A child's
    // terminal failure is about the child's work, not the parent's diff.
    // Fail open: if the body is unreadable, treat as an ordinary brief and
    // publish normally so failure publication for ordinary briefs is preserved.
    if status == "failure" && is_chained_child(conn, brief_id).await {
        tracing::debug!(
            brief = %brief_id.0,
            "publish_fsm_status: chained child brief Failed; not clobbering parent's rail status"
        );
        return;
    }
    let Some(forge) = forge else {
        tracing::debug!("publish_fsm_status: forge config absent (test harness?), skipping");
        return;
    };
    let Some(host) = forge.default_host.as_deref() else {
        tracing::debug!("publish_fsm_status: forge.default_host unset, skipping");
        return;
    };
    let token = match std::env::var("GITEA_TOKEN") {
        Ok(t) if !t.is_empty() => t,
        _ => {
            // Escalated to error per adversarial-review F2: a silent warn here
            // means an operator who deploys without GITEA_TOKEN sees briefs
            // processed normally with the rail silently absent — the daemon
            // looks healthy but is broken on the one invariant this module
            // owns. Error-level surfaces it in default-filtered logs.
            tracing::error!(
                "publish_fsm_status: GITEA_TOKEN unset; rail is BLIND for this transition — set GITEA_TOKEN to restore branch-protection enforcement"
            );
            return;
        }
    };
    let Some(target_repo) = read_target_repo(conn, brief_id).await else {
        tracing::debug!("publish_fsm_status: brief body has no target_repo, skipping");
        return;
    };
    let Some(pr_number) =
        pr_number_from_state(state).or(read_pr_number_from_body(conn, brief_id).await)
    else {
        tracing::debug!("publish_fsm_status: no PR number known for brief, skipping");
        return;
    };
    let client = match build_forge_client(forge.tls_insecure) {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!(error=%e, "publish_fsm_status: reqwest client build failed");
            return;
        }
    };
    let Some(head_sha) =
        resolve_head_sha(state, &client, host, &token, &target_repo, pr_number).await
    else {
        tracing::warn!(pr = pr_number, repo = %target_repo, "publish_fsm_status: head SHA unresolvable; rail is BLIND for this transition");
        return;
    };
    post_status(
        &client,
        host,
        &token,
        &target_repo,
        &head_sha,
        status,
        brief_id,
    )
    .await;
}

/// Map FSM state to the status string we publish to Gitea. Returns
/// `None` for states where the rail intentionally stays silent (Gitea
/// treats absent context as `pending` = denied, which is safe).
fn status_from_state(state: &BriefState) -> Option<&'static str> {
    match state {
        BriefState::Walking { node_id, .. } if node_id.0 == CI_WATCHER_NODE_NAME => Some("success"),
        BriefState::Failed { .. } => Some("failure"),
        _ => None,
    }
}

/// Extract PR number from `Walking { run_data: PrTracking { .. }, .. }`.
fn pr_number_from_state(state: &BriefState) -> Option<u32> {
    match state {
        BriefState::Walking { run_data, .. } => run_data.pr_number(),
        _ => None,
    }
}

/// Return `true` when the brief body in Redis carries a non-null
/// `parent_brief` field, identifying this brief as a chained child.
///
/// Fails open on any Redis error, missing key, or parse failure: an
/// unreadable body is treated as an ordinary brief so failure publication
/// is preserved and the parent's status is never spuriously suppressed.
async fn is_chained_child(conn: &mut ConnectionManager, brief_id: &BriefId) -> bool {
    let key = brief_id.key_body();
    let raw: Option<String> = match conn.get(&key).await {
        Ok(v) => v,
        Err(_) => return false,
    };
    let Some(raw) = raw else { return false };
    let Ok(body) = serde_json::from_str::<Value>(&raw) else {
        return false;
    };
    // `Brief.parent_brief` serializes as the BriefId string when Some,
    // or as null when None (serde default, no skip_serializing_if).
    matches!(body.get("parent_brief"), Some(v) if !v.is_null())
}

/// Read `agentry:brief:{id}:body`, parse JSON, extract
/// `payload.target_repo`.
async fn read_target_repo(conn: &mut ConnectionManager, brief_id: &BriefId) -> Option<String> {
    let key = brief_id.key_body();
    let raw: Option<String> = conn.get(&key).await.ok()?;
    let raw = raw?;
    let body: Value = serde_json::from_str(&raw).ok()?;
    body.get("payload")?
        .get("target_repo")?
        .as_str()
        .map(str::to_string)
}

/// Read PR number from brief body payload as a fallback when the FSM
/// `run_data` does not yet carry `PrTracking`. Some payloads carry
/// `pr_number` for replayed / rebaser briefs.
async fn read_pr_number_from_body(conn: &mut ConnectionManager, brief_id: &BriefId) -> Option<u32> {
    let key = brief_id.key_body();
    let raw: Option<String> = conn.get(&key).await.ok()?;
    let raw = raw?;
    let body: Value = serde_json::from_str(&raw).ok()?;
    body.get("payload")?
        .get("pr_number")?
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
}

/// Use the FSM-carried head_sha if non-empty; else fall back to a
/// forge GET of the PR head. Self-healing against the partial-ship in
/// brief #535 (shipper-side head_sha capture missing on develop) so
/// the rail does not depend on that fix landing first.
async fn resolve_head_sha(
    state: &BriefState,
    client: &reqwest::Client,
    forge_host: &str,
    token: &str,
    target_repo: &str,
    pr_number: u32,
) -> Option<String> {
    if let Some(sha) = extract_fsm_carried_sha(state) {
        return Some(sha.to_string());
    }
    fetch_pr_head_sha(client, forge_host, token, target_repo, pr_number).await
}

/// Extract the head SHA already carried in the FSM `Walking` run-data,
/// returning `None` when absent or empty.
fn extract_fsm_carried_sha(state: &BriefState) -> Option<&str> {
    if let BriefState::Walking { run_data, .. } = state {
        if let Some(sha) = run_data.head_sha() {
            if !sha.is_empty() {
                return Some(sha);
            }
        }
    }
    None
}

/// Fall back to a forge API GET of the PR head SHA when the FSM
/// run-data does not carry one.
async fn fetch_pr_head_sha(
    client: &reqwest::Client,
    forge_host: &str,
    token: &str,
    target_repo: &str,
    pr_number: u32,
) -> Option<String> {
    let url = format!("https://{forge_host}/api/v1/repos/{target_repo}/pulls/{pr_number}");
    let resp = client
        .get(&url)
        .header("Authorization", format!("token {token}"))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body: Value = resp.json().await.ok()?;
    body.get("head")?.get("sha")?.as_str().map(str::to_string)
}

/// POST `/repos/{repo}/statuses/{sha}` with `BRIEF_FSM_SHIPPED_CONTEXT`.
/// Errors are logged and swallowed.
async fn post_status(
    client: &reqwest::Client,
    forge_host: &str,
    token: &str,
    target_repo: &str,
    head_sha: &str,
    status: &str,
    brief_id: &BriefId,
) {
    let url = format!("https://{forge_host}/api/v1/repos/{target_repo}/statuses/{head_sha}");
    let payload = json!({
        "state": status,
        "context": BRIEF_FSM_SHIPPED_CONTEXT,
        "description": format!("brief {} FSM: {}", brief_id.0, status),
    });
    match client
        .post(&url)
        .header("Authorization", format!("token {token}"))
        .json(&payload)
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => {
            tracing::info!(
                repo = %target_repo,
                sha = %head_sha,
                status = %status,
                "publish_fsm_status: posted commit status"
            );
        }
        Ok(resp) => {
            tracing::warn!(
                repo = %target_repo,
                sha = %head_sha,
                http_status = %resp.status(),
                "publish_fsm_status: forge rejected status POST"
            );
        }
        Err(e) => {
            tracing::warn!(
                repo = %target_repo,
                sha = %head_sha,
                error = %e,
                "publish_fsm_status: forge POST failed"
            );
        }
    }
}

fn build_forge_client(tls_insecure: bool) -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .danger_accept_invalid_certs(tls_insecure)
        .timeout(Duration::from_secs(FORGE_HTTP_TIMEOUT_SECONDS))
        .build()
}

// ---------- shipped-PR merge sweep (#1956 D2) --------------------------------

/// Interval between shipped-PR merge sweep passes. Matches the captain-direct
/// blesser interval — low enough not to hammer the forge rate limit, high
/// enough that a PR going green between passes is merged within minutes.
const SHIPPED_PR_SWEEP_INTERVAL_SECONDS: u64 = 300;

/// Long-running background loop that merges open `auto/*` PRs for briefs
/// already in terminal `Shipped` state, on a fixed interval. Spawned from
/// daemon boot alongside the captain-direct blesser; runs until the process
/// exits. Each pass is best-effort: errors log and the next pass retries.
///
/// **Race guard:** the brief's terminal-`Shipped` state check is load-bearing.
/// A brief still `Walking` is owned by its live ci-watcher leg, which merges
/// on its own CI-green signal. Skipping non-terminal briefs ensures the two
/// callers never double-merge (a second POST to an already-merged PR yields a
/// benign 405, but the guard makes the non-race the common path).
pub async fn run_shipped_pr_merge_sweep(forge: ForgeConfig, redis: RedisConfig) {
    let mut conn = match redis_io::connect(&redis).await {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!(error = %e, "shipped-pr-sweep: redis connect failed; sweep disabled for this boot");
            return;
        }
    };
    let mut ticker = tokio::time::interval(Duration::from_secs(SHIPPED_PR_SWEEP_INTERVAL_SECONDS));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    tracing::info!(
        interval_secs = SHIPPED_PR_SWEEP_INTERVAL_SECONDS,
        "shipped-PR merge sweep started"
    );
    loop {
        ticker.tick().await;
        sweep_shipped_prs(&forge, &mut conn).await;
    }
}

/// One sweep pass using the forge config. Extracts host, token, and builds
/// the HTTP client, then delegates to [`run_sweep_pass`].
async fn sweep_shipped_prs(forge: &ForgeConfig, conn: &mut ConnectionManager) {
    let Some(host) = forge.default_host.as_deref() else {
        tracing::debug!("shipped-pr-sweep: forge.default_host unset, skipping");
        return;
    };
    let token = match std::env::var("GITEA_TOKEN") {
        Ok(t) if !t.is_empty() => t,
        _ => {
            tracing::debug!("shipped-pr-sweep: GITEA_TOKEN unset, skipping");
            return;
        }
    };
    let client = match build_forge_client(forge.tls_insecure) {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!(error = %e, "shipped-pr-sweep: HTTP client build failed");
            return;
        }
    };
    let forge_api_base = format!("https://{host}");
    run_sweep_pass(&forge_api_base, &token, &client, conn).await;
}

/// Inner sweep-pass logic: discovers open `auto/*` PRs in
/// [`PROTECTED_TARGET_REPO`], applies the race guard (brief must be in
/// terminal `Shipped` state), verifies all required statuses are green
/// (combined Gitea status = "success"), then POSTs the merge and records
/// a `merged` delivery event.
///
/// `forge_api_base` is the full URL prefix without a trailing slash,
/// e.g. `"https://gitea.host"`. Accepting a separate base lets tests
/// point at a local HTTP mock server without modifying the forge config.
pub async fn run_sweep_pass(
    forge_api_base: &str,
    token: &str,
    client: &reqwest::Client,
    conn: &mut ConnectionManager,
) {
    let Some(prs) = fetch_open_auto_pr_list(client, forge_api_base, token).await else {
        return;
    };
    for (head_ref, head_sha, pr_number) in prs {
        let Some(brief_id) = brief_id_from_auto_branch(&head_ref) else {
            continue;
        };
        // Race guard: skip non-terminal briefs — their ci-watcher leg owns the merge.
        if !is_brief_shipped(conn, brief_id).await {
            tracing::debug!(brief = %brief_id, pr = pr_number, "shipped-pr-sweep: brief not terminal-Shipped, skipping");
            continue;
        }
        let Some(combined_status) =
            fetch_combined_status(client, forge_api_base, token, &head_sha).await
        else {
            tracing::debug!(brief = %brief_id, pr = pr_number, "shipped-pr-sweep: combined status fetch failed, skipping");
            continue;
        };
        if combined_status != "success" {
            tracing::debug!(
                brief = %brief_id,
                pr = pr_number,
                combined_status = %combined_status,
                "shipped-pr-sweep: statuses not all green, skipping"
            );
            continue;
        }
        if post_merge_pr(client, forge_api_base, token, pr_number).await {
            tracing::info!(brief = %brief_id, pr = pr_number, "shipped-pr-sweep: PR merged");
            record_sweep_merge_delivery(conn, brief_id).await;
        } else {
            tracing::warn!(brief = %brief_id, pr = pr_number, "shipped-pr-sweep: merge POST failed; will retry next pass");
        }
    }
}

/// Parse a single PR JSON entry into `(head_ref, head_sha, pr_number)`.
/// Returns `None` when the PR is non-mergeable, missing required fields,
/// or heads a captain-direct branch (not an `auto/*` fleet branch).
///
/// Extracted from `fetch_open_auto_pr_list` to keep that function's
/// cognitive complexity within bounds.
fn parse_auto_pr_entry(pr: &Value) -> Option<(String, String, u32)> {
    let head_ref = pr.get("head")?.get("ref")?.as_str()?.to_string();
    let head_sha = pr.get("head")?.get("sha")?.as_str()?.to_string();
    let pr_number = pr
        .get("number")?
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())?;
    // Skip PRs that are not mergeable (conflicted, rebasing, etc.) or
    // where the field is absent. A POST to a non-mergeable PR fails
    // with a non-transient 4xx; the guard prevents the POST entirely.
    if !pr
        .get("mergeable")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        return None;
    }
    // Detection-only starts_with (allowlisted by arch-ban-auto-branch-literal category 1).
    if is_captain_direct_head(&head_ref) {
        return None;
    }
    Some((head_ref, head_sha, pr_number))
}

/// Fetch open PRs targeting [`PROTECTED_BRANCH`] in [`PROTECTED_TARGET_REPO`]
/// whose head is an `auto/*` fleet branch. Returns `(head_ref, head_sha,
/// pr_number)` triples, or `None` on HTTP/parse error.
async fn fetch_open_auto_pr_list(
    client: &reqwest::Client,
    forge_api_base: &str,
    token: &str,
) -> Option<Vec<(String, String, u32)>> {
    let url = format!(
        "{forge_api_base}/api/v1/repos/{PROTECTED_TARGET_REPO}/pulls?state=open&base={PROTECTED_BRANCH}&limit=50"
    );
    let resp = client
        .get(&url)
        .header("Authorization", format!("token {token}"))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        tracing::warn!(
            http_status = %resp.status(),
            "shipped-pr-sweep: listing open PRs returned non-2xx"
        );
        return None;
    }
    let body: Value = resp.json().await.ok()?;
    Some(
        body.as_array()?
            .iter()
            .filter_map(parse_auto_pr_entry)
            .collect(),
    )
}

/// Extract the brief-id suffix from an `auto/<brief_id>` branch name.
/// Returns `None` when the branch does not start with the fleet prefix.
/// Detection-only: uses `strip_prefix` to read the namespace, not to
/// construct a branch name (allowlisted by arch-ban-auto-branch-literal
/// fence category 1).
pub fn brief_id_from_auto_branch(head_ref: &str) -> Option<&str> {
    head_ref.strip_prefix("auto/")
}

/// Pure predicate: `true` iff `head_ref` is a fleet `auto/*` branch AND
/// `state` is terminal `Shipped`.
///
/// Combines the branch-namespace check with the race-guard state check into
/// a single testable boundary. The sweep calls this (via `is_brief_shipped`
/// for the state leg) to ensure a Walking brief's live ci-watcher leg is
/// never displaced.
///
/// `head_ref` belongs to the Detection-only namespace family
/// (arch-ban-auto-branch-literal fence, category 1 — `starts_with`).
#[must_use]
pub fn is_shipped_pr_merge_candidate(head_ref: &str, state: &BriefState) -> bool {
    head_ref.starts_with("auto/") && matches!(state, BriefState::Shipped)
}

/// Return `true` iff the brief's `:state` Redis record is `BriefState::Shipped`
/// (terminal). Fails **closed** on any Redis error, missing key, or parse
/// failure — false means "do NOT merge" so a Walking brief is never touched
/// by the sweep.
async fn is_brief_shipped(conn: &mut ConnectionManager, brief_id: &str) -> bool {
    let key = BriefId(brief_id.to_string()).key_state();
    let raw: Option<String> = match conn.get(&key).await {
        Ok(v) => v,
        Err(e) => {
            tracing::debug!(brief = %brief_id, error = %e, "shipped-pr-sweep: redis state GET failed");
            return false;
        }
    };
    let Some(raw) = raw else { return false };
    let Ok(record) = serde_json::from_str::<BriefStateRecord>(&raw) else {
        return false;
    };
    matches!(record.state, BriefState::Shipped)
}

/// GET the Gitea combined commit status for `head_sha`. Returns the
/// top-level `state` field (e.g. `"success"`, `"pending"`, `"failure"`)
/// or `None` on HTTP/parse error.
async fn fetch_combined_status(
    client: &reqwest::Client,
    forge_api_base: &str,
    token: &str,
    head_sha: &str,
) -> Option<String> {
    let url =
        format!("{forge_api_base}/api/v1/repos/{PROTECTED_TARGET_REPO}/commits/{head_sha}/status");
    let resp = client
        .get(&url)
        .header("Authorization", format!("token {token}"))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body: Value = resp.json().await.ok()?;
    body.get("state")?.as_str().map(str::to_string)
}

/// POST the Gitea merge endpoint for `pr_number`. Returns `true` on an HTTP
/// 200/204 (merge accepted or already merged), `false` on any error.
/// Best-effort: the caller logs the failure and retries on the next pass.
async fn post_merge_pr(
    client: &reqwest::Client,
    forge_api_base: &str,
    token: &str,
    pr_number: u32,
) -> bool {
    let url =
        format!("{forge_api_base}/api/v1/repos/{PROTECTED_TARGET_REPO}/pulls/{pr_number}/merge");
    match client
        .post(&url)
        .header("Authorization", format!("token {token}"))
        .json(&json!({"Do": "merge"}))
        .send()
        .await
    {
        Ok(resp) => {
            let code = resp.status();
            if code.is_success() || code.as_u16() == 204 {
                return true;
            }
            tracing::warn!(pr = pr_number, http_status = %code, "shipped-pr-sweep: merge POST returned non-success");
            false
        }
        Err(e) => {
            tracing::warn!(pr = pr_number, error = %e, "shipped-pr-sweep: merge POST failed");
            false
        }
    }
}

/// Write a `merged` delivery event to `agentry:delivery:{brief_id}` via the
/// shared delivery recorder. Best-effort: errors are logged at debug and
/// not propagated — a missed delivery record does not affect the merge itself.
///
/// The `delivery::record` call dispatches `EventKind::Event{msg:"merged"}`
/// through `record_event_payload` → `record_merged`, which writes
/// `HSET agentry:delivery:{id} merged "true"`. That HSET is the observable
/// marker asserted by the regression test.
async fn record_sweep_merge_delivery(conn: &mut ConnectionManager, brief_id: &str) {
    let id = BriefId(brief_id.to_string());
    let event = Event::new(EventKind::Event {
        payload: json!({"msg": "merged"}),
    });
    if let Err(e) = crate::delivery::record(conn, &id, "shipped-pr-merge-sweep", &event).await {
        tracing::debug!(brief = %brief_id, error = %e, "shipped-pr-sweep: delivery record failed (non-fatal)");
    }
}

/// Interval between captain-direct blessing passes. Low-frequency: the
/// target population is rare (captain-direct PRs into develop are
/// uncommon) and Gitea rate-limits HTTP clients; 5 minutes is
/// conservative and more than sufficient.
const BLESSING_INTERVAL_SECONDS: u64 = 300;

/// Commit-status description posted for a captain-direct PR. Names the
/// reason no brief FSM governs this head so audit tooling can distinguish
/// these synthetic statuses from FSM-transition-driven ones.
const CAPTAIN_DIRECT_DESCRIPTION: &str = "captain-direct (no brief FSM governs this head)";

/// Branch this daemon's status-publisher assertion targets. Hardcoded
/// to the agentry-self-host repo for the MVP; expanding to additional
/// target repos is a config addition (`forge.protected_repos`) not
/// covered by this rail's first slice.
const PROTECTED_TARGET_REPO: &str = "yg/agentry";

/// Branch within [`PROTECTED_TARGET_REPO`] the rail protects. The rail
/// does not gate non-base branches — feature branches still merge per
/// Gitea's normal rules; only the develop merge endpoint is rail-gated.
const PROTECTED_BRANCH: &str = "develop";

/// Idempotently ensure Gitea branch protection on
/// [`PROTECTED_TARGET_REPO`] / [`PROTECTED_BRANCH`] requires the
/// [`BRIEF_FSM_SHIPPED_CONTEXT`] commit-status context. Called from
/// daemon boot after the signing key is loaded and before the executor
/// is wired — failure logs a warn and returns Ok so the daemon still
/// comes up, but the rail is BLIND until the protection lands.
///
/// Behaviour:
/// - GET existing protection. If absent, POST a new one with the
///   single required context.
/// - If present, PATCH to ADD the context to `status_check_contexts`
///   when missing. Pre-existing contexts are preserved.
/// - If `enable_status_check` is currently false, PATCH flips it on
///   (the rail requires the check to be enforced, not merely listed).
///
/// Best-effort: any network or forge error logs at warn and returns
/// Ok. The daemon never refuses to boot on a forge hiccup.
#[tracing::instrument(skip(forge))]
pub async fn assert_brief_fsm_shipped_context(forge: &ForgeConfig) -> anyhow::Result<()> {
    let Some(host) = forge.default_host.as_deref() else {
        tracing::warn!(
            "assert_brief_fsm_shipped_context: forge.default_host unset; rail BLIND at boot"
        );
        return Ok(());
    };
    let token = match std::env::var("GITEA_TOKEN") {
        Ok(t) if !t.is_empty() => t,
        _ => {
            // Escalated to error per adversarial-review F2: a silent warn at
            // boot means an operator deploys without GITEA_TOKEN, the daemon
            // boots green, and the merge rail is non-functional with no
            // visible signal. Error-level surfaces it in default-filtered
            // logs and in any dashboard that watches the daemon's error rate.
            tracing::error!(
                "assert_brief_fsm_shipped_context: GITEA_TOKEN unset at boot; rail BLIND — set GITEA_TOKEN in ~/.config/agentry/api-keys.env and restart"
            );
            return Ok(());
        }
    };
    let client = build_forge_client(forge.tls_insecure)?;
    let base_url = format!(
        "https://{host}/api/v1/repos/{PROTECTED_TARGET_REPO}/branch_protections/{PROTECTED_BRANCH}"
    );
    let auth = format!("token {token}");

    let existing = client
        .get(&base_url)
        .header("Authorization", &auth)
        .send()
        .await;
    match existing {
        Ok(resp) if resp.status() == reqwest::StatusCode::NOT_FOUND => {
            create_protection(&client, host, &auth).await;
        }
        Ok(resp) if resp.status().is_success() => {
            // Per adversarial-review F6: a malformed 2xx body (HTML, empty,
            // truncated) without explicit handling falls through to default
            // values and triggers a spurious PATCH on every boot. Surface it
            // and skip the patch — leaving existing protection in place is
            // strictly safer than overwriting based on garbage we didn't
            // parse.
            match resp.json::<Value>().await {
                Ok(body) => patch_protection_if_needed(&client, &base_url, &auth, &body).await,
                Err(e) => {
                    tracing::warn!(error = %e, "assert_brief_fsm_shipped_context: forge returned 2xx with unparseable JSON body; leaving existing protection untouched");
                }
            }
        }
        Ok(resp) => {
            tracing::warn!(http_status = %resp.status(), "assert_brief_fsm_shipped_context: forge GET branch-protection returned non-2xx; rail BLIND");
        }
        Err(e) => {
            tracing::warn!(error = %e, "assert_brief_fsm_shipped_context: forge GET branch-protection failed; rail BLIND");
        }
    }
    Ok(())
}

async fn create_protection(client: &reqwest::Client, forge_host: &str, auth: &str) {
    let url =
        format!("https://{forge_host}/api/v1/repos/{PROTECTED_TARGET_REPO}/branch_protections");
    let payload = json!({
        "branch_name": PROTECTED_BRANCH,
        "enable_status_check": true,
        "status_check_contexts": [BRIEF_FSM_SHIPPED_CONTEXT],
    });
    match client
        .post(&url)
        .header("Authorization", auth)
        .json(&payload)
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => {
            tracing::info!(branch = PROTECTED_BRANCH, repo = PROTECTED_TARGET_REPO,
                "assert_brief_fsm_shipped_context: created branch protection with brief-fsm-shipped context");
        }
        Ok(resp) => {
            tracing::warn!(http_status = %resp.status(),
                "assert_brief_fsm_shipped_context: forge POST branch-protection rejected; rail BLIND");
        }
        Err(e) => {
            tracing::warn!(error = %e,
                "assert_brief_fsm_shipped_context: forge POST branch-protection failed; rail BLIND");
        }
    }
}

async fn patch_protection_if_needed(
    client: &reqwest::Client,
    base_url: &str,
    auth: &str,
    body: &Value,
) {
    let current_contexts: Vec<String> = body
        .get("status_check_contexts")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let enable_status_check = body
        .get("enable_status_check")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let context_present = current_contexts
        .iter()
        .any(|c| c == BRIEF_FSM_SHIPPED_CONTEXT);
    if context_present && enable_status_check {
        tracing::info!("assert_brief_fsm_shipped_context: protection already includes brief-fsm-shipped; no change");
        return;
    }
    let mut next_contexts = current_contexts.clone();
    if !context_present {
        next_contexts.push(BRIEF_FSM_SHIPPED_CONTEXT.to_string());
    }
    let payload = json!({
        "enable_status_check": true,
        "status_check_contexts": next_contexts,
    });
    match client
        .patch(base_url)
        .header("Authorization", auth)
        .json(&payload)
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => {
            tracing::info!(branch = PROTECTED_BRANCH, repo = PROTECTED_TARGET_REPO,
                "assert_brief_fsm_shipped_context: PATCHed branch protection to include brief-fsm-shipped");
        }
        Ok(resp) => {
            tracing::warn!(http_status = %resp.status(),
                "assert_brief_fsm_shipped_context: forge PATCH branch-protection rejected; rail BLIND");
        }
        Err(e) => {
            tracing::warn!(error = %e,
                "assert_brief_fsm_shipped_context: forge PATCH branch-protection failed; rail BLIND");
        }
    }
}

// ---------- captain-direct blessing path ------------------------------------

/// Classify a PR head branch as captain-direct (blessable) or fleet-managed
/// (not blessable).
///
/// Returns `true` iff the branch is non-empty and does NOT start with the
/// fleet-managed prefix `"auto/"`. The `"auto/"` literal is detection-only
/// (a `starts_with` prefix check), explicitly allowlisted by
/// `.cfdb/queries/arch-ban-auto-branch-literal.cypher` category 1; no
/// branch name is CONSTRUCTED here.
///
/// The inverse (`false`) covers fleet branches and the degenerate empty
/// string — neither of which the blesser should touch.
#[must_use]
pub fn is_captain_direct_head(head_branch: &str) -> bool {
    !head_branch.is_empty() && !head_branch.starts_with("auto/")
}

/// Build the Gitea commit-status payload for a captain-direct PR blessing.
///
/// Pure function — no I/O, no side effects. The returned JSON carries the
/// three required fields: `state` = "success", `context` =
/// [`BRIEF_FSM_SHIPPED_CONTEXT`], and a `description` naming the
/// captain-direct reason for audit trail legibility.
#[must_use]
pub fn captain_direct_status_payload() -> Value {
    json!({
        "state": "success",
        "context": BRIEF_FSM_SHIPPED_CONTEXT,
        "description": CAPTAIN_DIRECT_DESCRIPTION,
    })
}

/// Long-running background loop that blesses open captain-direct PRs on
/// a fixed interval. Spawned from daemon boot; runs until the process
/// exits. Each pass is best-effort: errors log and return without aborting
/// the loop — the same never-block-the-driver discipline as the existing
/// FSM publisher.
pub async fn run_captain_direct_blesser(forge: ForgeConfig) {
    let mut ticker = tokio::time::interval(Duration::from_secs(BLESSING_INTERVAL_SECONDS));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    tracing::info!(
        interval_secs = BLESSING_INTERVAL_SECONDS,
        "captain-direct blesser started"
    );
    loop {
        ticker.tick().await;
        bless_open_captain_direct_prs(&forge).await;
    }
}

/// One blessing pass: discover open PRs targeting the protected branch
/// whose head is NOT an auto/* fleet branch, then POST the
/// [`BRIEF_FSM_SHIPPED_CONTEXT`] status with state "success" to each.
/// Best-effort: all errors log and return without panicking.
async fn bless_open_captain_direct_prs(forge: &ForgeConfig) {
    let Some(host) = forge.default_host.as_deref() else {
        tracing::debug!("bless_captain_direct_prs: forge.default_host unset, skipping");
        return;
    };
    let token = match std::env::var("GITEA_TOKEN") {
        Ok(t) if !t.is_empty() => t,
        _ => {
            tracing::debug!("bless_captain_direct_prs: GITEA_TOKEN unset, skipping");
            return;
        }
    };
    let client = match build_forge_client(forge.tls_insecure) {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!(error = %e, "bless_captain_direct_prs: client build failed");
            return;
        }
    };
    let Some(prs) = fetch_open_prs_targeting_base(&client, host, &token).await else {
        return;
    };
    for (head_ref, head_sha) in prs {
        if !is_captain_direct_head(&head_ref) {
            continue;
        }
        post_captain_direct_blessing(&client, host, &token, &head_sha).await;
    }
}

/// GET open PRs targeting [`PROTECTED_BRANCH`] in [`PROTECTED_TARGET_REPO`].
/// Returns `(head_ref, head_sha)` pairs; returns `None` and logs on any
/// HTTP error so the bless pass can cleanly skip this tick.
async fn fetch_open_prs_targeting_base(
    client: &reqwest::Client,
    forge_host: &str,
    token: &str,
) -> Option<Vec<(String, String)>> {
    let url = format!(
        "https://{forge_host}/api/v1/repos/{PROTECTED_TARGET_REPO}/pulls?state=open&base={PROTECTED_BRANCH}&limit=50"
    );
    let resp = client
        .get(&url)
        .header("Authorization", format!("token {token}"))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        tracing::warn!(
            http_status = %resp.status(),
            "bless_captain_direct_prs: listing open PRs returned non-2xx"
        );
        return None;
    }
    let body: Value = resp.json().await.ok()?;
    let prs = body
        .as_array()?
        .iter()
        .filter_map(|pr| {
            let head_ref = pr.get("head")?.get("ref")?.as_str()?.to_string();
            let head_sha = pr.get("head")?.get("sha")?.as_str()?.to_string();
            Some((head_ref, head_sha))
        })
        .collect();
    Some(prs)
}

/// Return the set of `auto/*` branch names that head an open PR targeting
/// [`PROTECTED_BRANCH`] in [`PROTECTED_TARGET_REPO`].
///
/// Called by the orphan-branch sweep as the open-PR guard
/// (`INV-brief_workspace-orphan-sweep-open-pr-guard`).  Returns `None` for
/// any failure — missing `GITEA_TOKEN`, unconfigured forge host, HTTP error,
/// parse error — so the caller can apply fail-safe-on-unknown semantics: a
/// `None` result means "status unknown; do NOT delete the candidate branch."
/// Returns `Some(empty set)` when the query succeeds but no open PRs exist.
///
/// Reuses [`fetch_open_prs_targeting_base`] — no parallel forge query.
pub(crate) async fn open_pr_head_refs(
    forge: &ForgeConfig,
) -> Option<std::collections::HashSet<String>> {
    let host = forge.default_host.as_deref()?;
    let token = std::env::var("GITEA_TOKEN")
        .ok()
        .filter(|t| !t.is_empty())?;
    let client = build_forge_client(forge.tls_insecure).ok()?;
    let prs = fetch_open_prs_targeting_base(&client, host, &token).await?;
    Some(prs.into_iter().map(|(head_ref, _)| head_ref).collect())
}

/// POST the captain-direct [`BRIEF_FSM_SHIPPED_CONTEXT`] status to
/// `head_sha`. Errors are logged and swallowed — same best-effort
/// contract as [`post_status`].
async fn post_captain_direct_blessing(
    client: &reqwest::Client,
    forge_host: &str,
    token: &str,
    head_sha: &str,
) {
    let url =
        format!("https://{forge_host}/api/v1/repos/{PROTECTED_TARGET_REPO}/statuses/{head_sha}");
    let payload = captain_direct_status_payload();
    match client
        .post(&url)
        .header("Authorization", format!("token {token}"))
        .json(&payload)
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => {
            tracing::info!(
                sha = %head_sha,
                "bless_captain_direct_prs: posted captain-direct status"
            );
        }
        Ok(resp) => {
            tracing::warn!(
                sha = %head_sha,
                http_status = %resp.status(),
                "bless_captain_direct_prs: forge rejected captain-direct status POST"
            );
        }
        Err(e) => {
            tracing::warn!(
                sha = %head_sha,
                error = %e,
                "bless_captain_direct_prs: forge POST failed"
            );
        }
    }
}
