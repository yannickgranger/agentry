//! Forge commit-status publisher driven by FSM transitions.
//!
//! The rail that makes "FSM failed + PR merged" structurally impossible.
//! Branch protection on `develop` requires the [`BRIEF_FSM_SHIPPED_CONTEXT`]
//! status; the daemon is the sole publisher; ci-watcher-runner is the
//! sole forge-merge caller (enforced by
//! `.cfdb/queries/arch-ban-role-merge-not-ci-watcher.cypher`). Together
//! these close every leak surface the wedge audit (2026-05-24) surfaced.
//!
//! Publication semantics, keyed on `BriefState`:
//!
//! - `Walking { node_id == CI_WATCHER_NODE_NAME, .. }` → `success`.
//!   All prior gates (shipper PR creation, reviewer verdicts, CI green
//!   per ci-watcher's own poll) cleared by definition of the FSM
//!   reaching this node. ci-watcher's subsequent merge call clears its
//!   own status-check requirement.
//! - `Failed { .. }` → `failure`. ci-watcher's merge call is blocked by
//!   branch protection; operator UI button greys out.
//! - All other states → silent skip (Gitea treats absent context as
//!   pending; that's the correct rail-closed default).
//!
//! Per-call I/O is best-effort: any Redis miss, parse error, missing
//! PR number, or forge HTTP failure logs at warn/debug and returns. The
//! status rail MUST NEVER block the FSM driver — a stale status defaults
//! the merge endpoint to a denial, which is the safe outcome.

use orchestrator_infra::config::ForgeConfig;
use orchestrator_types::lifecycle::BriefState;
use orchestrator_types::BriefId;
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

/// Read `agentry:brief:{id}:body`, parse JSON, extract
/// `payload.target_repo`.
async fn read_target_repo(conn: &mut ConnectionManager, brief_id: &BriefId) -> Option<String> {
    let key = format!("agentry:brief:{}:body", brief_id.0);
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
    let key = format!("agentry:brief:{}:body", brief_id.0);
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
