//! Repo/forge resolution cluster (per `docs/rfc/RFC-daemon-marker-promotion.md
//! ## Landing sequence ### Step 3`): the three verbs that map a brief to its
//! workspace coordinates and forge credentials.

use async_trait::async_trait;
use orchestrator_infra::{redis_io, Error, Result};
use orchestrator_types::{Brief, Profile, TargetRepo};
use redis::aio::ConnectionManager;

/// Resolve the `(repo_url, base_branch)` tuple for this brief's workspace.
///
/// Priority:
/// 1. `brief.project` (when present) → fetch the Project record; use its
///    `repo_url` + `base_branch` if both are set.
/// 2. `brief.payload.target_repo` + `brief.payload.base_branch` (legacy
///    path) → construct a token-bearing forge URL using `GITEA_TOKEN`. The
///    token is needed only for the FIRST `git clone --bare`; subsequent
///    fetches+worktree-adds against the bare clone don't carry auth.
///
/// Returns `Ok(None)` if neither path yields a usable pair — in which case
/// the workspace falls back to an empty scratch dir (probe semantics).
pub(crate) async fn resolve_repo_for_brief(
    brief: &Brief,
    conn: &mut ConnectionManager,
    cfg: &orchestrator_infra::Config,
) -> Result<Option<(String, String)>> {
    if let Some(slug) = brief.project.as_deref() {
        match redis_io::fetch_project(conn, slug).await {
            Ok(project) => {
                if let (Some(url), Some(branch)) = (project.repo_url, project.base_branch) {
                    return Ok(Some((url, branch)));
                }
            }
            Err(Error::NotFound { .. }) => {
                // Project not found in Redis; fall through to payload path.
            }
            Err(e) => return Err(e),
        }
    }

    let target_repo = brief.target_repo();
    let base_branch = brief
        .payload
        .get("base_branch")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let forge_host = match brief.payload.get("forge_host").and_then(|v| v.as_str()) {
        Some(h) => h.to_string(),
        None => match cfg.forge.default_host.as_deref() {
            Some(h) => h.to_string(),
            None => {
                return Err(Error::Config(
                    "forge_host required: set brief.payload.forge_host or [forge] default_host in agentry.toml"
                        .into(),
                ));
            }
        },
    };

    if let (Some(repo), Some(branch)) = (target_repo, base_branch) {
        let url = forge_url(&repo, &forge_host)?;
        return Ok(Some((url, branch)));
    }

    Ok(None)
}

/// Slice I/2b: resolve `.agentry/profile.toml` for the brief's target_repo.
///
/// Skips the network call when any of `target_repo`, `cfg.forge.default_host`,
/// or `GITEA_TOKEN` is absent — the profile is optional and the brief should
/// proceed using role defaults in those cases. Logs the outcome at INFO
/// (success/absent/skipped) or WARN (fetch error). The returned `Option<Profile>`
/// is captured into a local in `handle_brief` and is not yet consumed; slice
/// I/2c will thread it to the spawner.
pub(crate) async fn fetch_brief_profile(
    forge_client: &reqwest::Client,
    brief: &Brief,
    cfg: &orchestrator_infra::Config,
) -> Option<orchestrator_types::Profile> {
    let target_repo = match brief.target_repo() {
        Some(t) => t,
        None => {
            tracing::warn!(
                brief = %brief.id,
                "profile fetch skipped: brief target_repo absent or rejected by strict validation",
            );
            return None;
        }
    };
    let target_repo_str = target_repo.to_string();
    let base_branch = brief
        .payload
        .get("base_branch")
        .and_then(|v| v.as_str())
        .unwrap_or("develop");
    let forge_host = cfg.forge.default_host.as_deref().unwrap_or("");
    let gitea_token = std::env::var("GITEA_TOKEN").unwrap_or_default();

    if forge_host.is_empty() || gitea_token.is_empty() {
        tracing::info!(
            brief = %brief.id,
            target_repo = %target_repo_str,
            forge_host = %forge_host,
            has_token = !gitea_token.is_empty(),
            "profile fetch skipped: missing forge_host/GITEA_TOKEN"
        );
        return None;
    }

    match redis_io::fetch_profile(
        forge_client,
        &target_repo_str,
        base_branch,
        forge_host,
        &gitea_token,
    )
    .await
    {
        Ok(Some(p)) => {
            tracing::info!(
                brief = %brief.id,
                target_repo = %target_repo_str,
                tool_packs_coder = ?p.coder.tool_packs,
                tool_packs_reviewer = ?p.reviewer.tool_packs,
                acceptance_default = ?p.acceptance.default,
                gates = ?p.methodology.gates,
                "fetched .agentry/profile.toml from target_repo"
            );
            Some(p)
        }
        Ok(None) => {
            tracing::info!(
                brief = %brief.id,
                target_repo = %target_repo_str,
                "no .agentry/profile.toml in target_repo; using defaults"
            );
            None
        }
        Err(e) => {
            tracing::warn!(
                brief = %brief.id,
                target_repo = %target_repo_str,
                error = %e,
                "profile fetch failed; using defaults"
            );
            None
        }
    }
}

/// `reqwest`-backed adapter implementing [`crate::orchestration_ports::ForgePort`].
/// Private — callers use [`new_reqwest_forge_port`] to obtain the boxed port.
struct ReqwestForgeAdapter {
    client: reqwest::Client,
}

#[async_trait]
impl crate::orchestration_ports::ForgePort for ReqwestForgeAdapter {
    async fn fetch_brief_profile(
        &self,
        brief: &Brief,
        cfg: &orchestrator_infra::Config,
    ) -> Option<Profile> {
        fetch_brief_profile(&self.client, brief, cfg).await
    }
}

/// Construct the production [`crate::orchestration_ports::ForgePort`] adapter
/// from a pre-built `reqwest::Client`. Called at the composition root
/// (`bin/orchestratord.rs`) to build `DaemonAdapters.forge_port`. The
/// underlying `ReqwestForgeAdapter` struct stays private; callers depend
/// only on the `ForgePort` trait surface.
pub fn new_reqwest_forge_port(
    client: reqwest::Client,
) -> Box<dyn crate::orchestration_ports::ForgePort + Send + Sync + 'static> {
    Box::new(ReqwestForgeAdapter { client })
}

/// Build a token-bearing forge URL for the FIRST bare clone. Subsequent
/// worktree operations against the bare clone do not need to carry auth.
///
/// Brief 1b: the path component is composed via [`TargetRepo::clone_url`]
/// from the validated `(owner, repo)` fields rather than from the raw
/// payload string — this closes the URL-fragment injection vector G3.
/// The token-bearing `oauth2:<token>@host` form is preserved by
/// rewriting the scheme of the typed builder's output.
fn forge_url(target_repo: &TargetRepo, forge_host: &str) -> Result<String> {
    let token = std::env::var("GITEA_TOKEN")
        .map_err(|_| Error::Config("GITEA_TOKEN not in daemon env".into()))?;
    let typed = target_repo.clone_url(forge_host);
    let path = typed
        .strip_prefix("https://")
        .and_then(|rest| rest.strip_prefix(forge_host))
        .ok_or_else(|| Error::Config("clone_url did not start with https://<forge_host>".into()))?;
    Ok(format!("https://oauth2:{token}@{forge_host}{path}"))
}
