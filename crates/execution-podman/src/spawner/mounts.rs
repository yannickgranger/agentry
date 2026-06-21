//! Bind mounts + MCP config for [`super::PodmanSpawner::run_agent`] — role
//! mounts (with the coder-tool warn-skip and `/transcripts` preflight),
//! workspace + worktree-clones mounts, and the per-spawn MCP config file.
//!
//! Mechanically relocated from the spawner module root (#1949 S1-S3);
//! behaviourally identical to the bytes it replaced.

use orchestrator_infra::{Error, Result};
use orchestrator_types::{AgentRole, Brief, BriefId, McpServer};
use provisioning_model::ContainerSpec;
use std::path::Path;
use tokio::process::Command;

/// Bind mounts: `-v source:target[:ro]`. When mounts are declared, the role
/// declares a `workspace_mount`, OR the role has `mcp_servers`, disable
/// SELinux label translation — otherwise rootless podman on Fedora/Silverblue
/// can't read host-owned files (EACCES). `:z`/`:Z` mount flags would relabel
/// the SOURCE on the host, which is worse.
///
/// Coder-tooling host binaries (ra-query, dead-pub-check) are
/// operator-installed via `just <tool>-binary`. A missing host binary must
/// NOT block the reviewer-claude or coder-claude spawn — both entrypoints
/// fall back to `command -v <tool>` and skip the corresponding gate.
///
/// `/transcripts` is a critical mount: `stream_claude` tee-writes to it on
/// every `claude -p` call; the [`preflight_transcripts_mount`] `?`
/// propagates a structured `Error::Config` when the host source isn't
/// writable.
///
/// Returns the MCP config temp file guard (`Some` when `role.mcp_servers` is
/// non-empty). The caller MUST hold it alive for the container's lifetime.
pub(super) fn apply_role_mounts(
    cmd: &mut Command,
    brief: &Brief,
    role: &AgentRole,
) -> Result<Option<tempfile::NamedTempFile>> {
    let role_wants_workspace = role.workspace_mount.is_some();
    if !role.mounts.is_empty() || role_wants_workspace || !role.mcp_servers.is_empty() {
        cmd.arg("--security-opt").arg("label=disable");
    }
    apply_regular_mounts(cmd, brief, role)?;
    // MCP config mount: when the role declares mcp_servers, materialize the
    // claude MCP JSON and bind-mount it read-only at /run/agentry/claude.json
    // (the entrypoint copies it to a writable /root/.claude.json — see
    // apply_mcp_config_mount). The returned guard must stay alive for the
    // container's lifetime.
    apply_mcp_config_mount(cmd, role)
}

/// Iterate `role.mounts` and append each `-v` arg, applying the coder-tool
/// warn-skip and transcripts preflight along the way. Extracted from
/// [`apply_role_mounts`] so the loop body lives at its own complexity level.
fn apply_regular_mounts(cmd: &mut Command, brief: &Brief, role: &AgentRole) -> Result<()> {
    for m in &role.mounts {
        if coder_tool_mount_role_can_warn_skip(role.name.0.as_str())
            && is_coder_tool_mount_target(&m.target)
            && !std::path::Path::new(&m.source).exists()
        {
            let tool = std::path::Path::new(&m.target)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(m.target.as_str());
            tracing::warn!(
                role = %role.name,
                path = %m.source,
                "{} host binary missing at {}; coder gate will be skipped — run 'just {}-binary' on the host",
                tool,
                m.source,
                tool,
            );
            continue;
        }
        if m.target == "/transcripts" {
            preflight_transcripts_mount(&brief.id, role.name.0.as_str(), &m.source)?;
        }
        let spec = if m.readonly {
            format!("{}:{}:ro", m.source, m.target)
        } else {
            format!("{}:{}", m.source, m.target)
        };
        cmd.arg("-v").arg(spec);
    }
    Ok(())
}

/// Workspace mount: when the role declares a `workspace_mount`, bind the
/// brief's host workspace at the declared container path. If the role wants
/// one but the daemon didn't allocate (configuration bug), fail fast rather
/// than silently running without the workspace.
///
/// Recon scratch mount (#1501): whenever a `workspace` was allocated, also
/// bind its `scratch_path` at `/recon:rw`. Same host dir across the recon and
/// write passes, so the recon pass's `ReconDecision` survives into the write
/// pass on the same dispatch.
///
/// If the workspace is a git worktree, its `.git` is a FILE containing a
/// `gitdir:` pointer to `<root>/.clones/.../worktrees/<name>/`. That
/// host-absolute path must resolve INSIDE the container too, or every git
/// operation fails with `fatal: not a git repository` and `set -euo
/// pipefail` kills the script at the first git call. Bind-mount the
/// `.clones/` root at its own host path so the pointer resolves. Read-write
/// because git writes worktree admin files (HEAD, logs/HEAD) on every
/// commit. Contents are public forge objects — no secrets live in the bare
/// clone's config.
///
/// Async because of the `tokio::fs::metadata` `.git` probe — the only
/// reason `build_run_command` is itself async.
pub(super) async fn apply_workspace_mount(
    cmd: &mut Command,
    container: &ContainerSpec,
    role: &AgentRole,
    brief: &Brief,
    workspace: Option<&orchestrator_types::BriefWorkspace>,
    workspace_root: &Path,
) -> Result<()> {
    // Per-brief recon scratch (#1501): bind the brief's writable scratch dir
    // at `/recon:rw` whenever a workspace was allocated. `build_run_command`
    // runs once per `run_agent` call, so BOTH the recon and write passes
    // (same host `scratch_path`) get `/recon:rw` automatically — the scratch
    // survives between passes (same host dir) and the recon pass's
    // ReconDecision is readable by the write pass. Single conditional arg
    // append: never `:ro`, no loop. The role's existing `/transcripts:rw`
    // mount (from `role.mounts`, applied in `apply_role_mounts`) is unchanged
    // and already reaches BOTH passes — `LocalPodmanExecutor::dispatch` clones
    // the role per pass and only flips `workspace_mount.readonly`, leaving
    // `role.mounts` (incl. `/transcripts`) intact.
    if let Some(ws) = workspace {
        let recon_spec = format!("{}:/recon", ws.scratch_path.display());
        cmd.arg("-v").arg(recon_spec);
    }

    // The workspace bind is the declared member mount `render` produced from the
    // role's `workspace_mount` (container path + the per-pass `:ro`/`:rw`); only
    // its host source is realised (the allocated `BriefWorkspace`). The bare-clone
    // `.clones` bind below is pure realisation (worktree gitdir resolution).
    if let Some(vm) = container.volume_mounts().first() {
        let ws = workspace.ok_or_else(|| {
            Error::Config(format!(
                "role '{}' declares a workspace mount but no workspace was allocated for brief {}",
                role.name, brief.id
            ))
        })?;
        let spec = if vm.readonly {
            format!("{}:{}:ro", ws.host_path.display(), vm.path)
        } else {
            format!("{}:{}", ws.host_path.display(), vm.path)
        };
        cmd.arg("-v").arg(spec);
        apply_worktree_clones_mount(cmd, brief, role, &ws.host_path, workspace_root).await;
    }
    Ok(())
}

/// When the workspace's `.git` entry is a FILE (git worktree), bind-mount
/// the bare-clone root so the `gitdir:` pointer inside resolves inside the
/// container. Extracted from [`apply_workspace_mount`] to stay below the
/// complexity wall.
async fn apply_worktree_clones_mount(
    cmd: &mut Command,
    brief: &Brief,
    role: &AgentRole,
    host_path: &Path,
    workspace_root: &Path,
) {
    let dotgit = host_path.join(".git");
    if tokio::fs::metadata(&dotgit)
        .await
        .map(|m| m.is_file())
        .unwrap_or(false)
    {
        let clones_root = workspace_root.join(".clones");
        if clones_root.exists() {
            let spec = format!("{}:{}", clones_root.display(), clones_root.display());
            cmd.arg("-v").arg(spec);
            tracing::debug!(
                brief = %brief.id,
                role = %role.name,
                clones = %clones_root.display(),
                "bind-mounted bare-clone root for worktree"
            );
        }
    }
}

/// Roles whose coder-tooling bind-mounts (ra-query, dead-pub-check, ship) may
/// be silently skipped when the host binary is missing. The reviewer pre-pass,
/// the coder's pre-commit dead-pub gate, and (since brief 1 of #134) the
/// dead-pub-check binary itself all degrade gracefully via `command -v`;
/// for other roles a missing source must surface as a spawn error.
fn coder_tool_mount_role_can_warn_skip(role_name: &str) -> bool {
    matches!(
        role_name,
        "reviewer-claude-agentry"
            | "coder-claude-agentry"
            | "auditor-claude-agentry"
            | "archaeologist-claude-agentry"
            | "planner-claude-agentry"
            | "verifier-claude-agentry"
            | "ac-verifier-claude-agentry"
            | "ac-verifier-gemini-agentry"
            | "ac-verifier-grok-agentry"
    )
}

/// Coder-tooling mount targets that may be warn-skipped when the host
/// binary is missing. Adding a new tool mount means listing it here AND
/// adding the matching `command -v` guard in the role's bash script.
fn is_coder_tool_mount_target(target: &str) -> bool {
    matches!(
        target,
        "/usr/local/bin/ra-query"
            | "/usr/local/bin/dead-pub-check"
            | "/usr/local/bin/ship"
            | "/usr/local/bin/rtk"
    )
}

/// Host-side preflight for the `/transcripts` bind mount.
///
/// Test-touches a uniquely-named sentinel inside `source` and unlinks it
/// (via `tempfile`'s `Drop`). Any IO error (EACCES, EROFS, ENOENT-on-create,
/// ENOTDIR, …) is reported as `Error::Config` with explicit operator
/// instructions — mirroring the structured-error shape of the
/// `workspace_mount` fail-fast (rather than the warn-only `ra-query` pattern,
/// which would mask the failure). `stream_claude` tees every `claude -p`
/// invocation through this directory; if it isn't writable by the
/// rootless-podman container UID, every brief silently exits 2.
///
/// The sentinel name is per-probe-unique (random suffix from `tempfile_in`),
/// so concurrent same-source mounts never collide on a fixed path (#703):
/// two roles probing the same `/transcripts` source get distinct temp files,
/// eliminating the cross-role ENOENT race a shared `.spawner-preflight` name
/// caused. `pub` so the peer test crate can drive it directly.
pub fn preflight_transcripts_mount(
    brief_id: &BriefId,
    role_name: &str,
    source: &str,
) -> Result<()> {
    let probe = tempfile::Builder::new()
        .prefix(".spawner-preflight-")
        .tempfile_in(source)
        .map(|_tmp| ());
    match probe {
        Ok(()) => Ok(()),
        Err(e) => Err(Error::Config(format!(
            "brief {brief_id} role '{role_name}': /transcripts mount source '{source}' is not writable (errno {errno}: {e}). \
             Fix on host: mkdir -p {source} && sudo chown $USER {source}",
            errno = e.raw_os_error().unwrap_or(0),
        ))),
    }
}

/// Render `role.mcp_servers` into the JSON content that `claude` expects at
/// `/root/.claude.json` inside the container.
///
/// The claude CLI reads MCP server configuration from `~/.claude.json`
/// (container-side: `/root/.claude.json`) as:
///
/// ```json
/// {"mcpServers": {"<name>": {"command": "...", "args": [...], "env": {...}}}}
/// ```
///
/// For a **stdio** entry (`command` set, `url` absent) the rendered object is
/// `{"command","args","env"}`. For a **remote** entry (`url` set, `command`
/// absent) the rendered object is `{"type":"http","url"[,"alwaysLoad"]}`.
///
/// Returns `Ok(None)` when `servers` is empty — the caller emits no mount.
/// Returns `Ok(Some(json))` when at least one server is declared. The
/// `BTreeMap` on [`McpServer::env`] ensures deterministic field ordering so
/// identical role definitions produce byte-identical on-disk config files
/// across spawns (registry.md § McpServer).
///
/// `pub` so the peer test in `tests/spawner_mcp_config_test.rs` can drive it
/// directly; the arch ban on inline `#[cfg(test)]` items in `src/` forbids
/// the embedded-tests alternative.
pub fn materialize_mcp_config(servers: &[McpServer]) -> serde_json::Result<Option<String>> {
    if servers.is_empty() {
        return Ok(None);
    }
    // Outer map: name → entry. BTreeMap preserves insertion order from the
    // slice (servers are Vec-ordered by the role author). Inner env is already
    // BTreeMap so per-entry ordering is deterministic.
    let mut mcp_servers = serde_json::Map::new();
    for s in servers {
        let entry = if let Some(url) = &s.url {
            // Remote HTTP form: {"type":"http","url"[,"alwaysLoad"]}
            if s.always_load == Some(true) {
                serde_json::json!({ "type": "http", "url": url, "alwaysLoad": true })
            } else {
                serde_json::json!({ "type": "http", "url": url })
            }
        } else {
            // Stdio form: {"command","args","env"}
            serde_json::json!({
                "command": s.command.as_deref().unwrap_or(""),
                "args": s.args,
                "env": s.env,
            })
        };
        mcp_servers.insert(s.name.clone(), entry);
    }
    let doc = serde_json::json!({ "mcpServers": mcp_servers });
    serde_json::to_string(&doc).map(Some)
}

/// Write the materialized MCP config to a per-spawn host temp file and add a
/// read-only bind-mount of it at `/run/agentry/claude.json` in the container.
/// The generated entrypoint ([`bootstrap_command`]) copies it to a WRITABLE
/// `/root/.claude.json` before claude runs. claude rewrites `~/.claude.json`
/// at startup via temp-file-plus-`rename(2)`; `rename` onto a bind-mount
/// point fails (`EBUSY`/`EXDEV`), so a read-only mount placed AT
/// `/root/.claude.json` hangs headless claude with a 0-byte transcript. The
/// side-path-plus-copy keeps the source immutable while giving claude a real
/// writable file to replace.
///
/// Returns the [`tempfile::NamedTempFile`] guard; the CALLER must hold it
/// alive for the full container lifetime — dropping it unlinks the file
/// before the container has read it. Loop error-shape: short-circuit on
/// serialization failure (the only error mode) via `?`.
///
/// File-private — consumed only by `apply_role_mounts`. The temp file
/// lifetime contract is the load-bearing detail; callers outside the
/// spawn path should call [`materialize_mcp_config`] directly.
fn apply_mcp_config_mount(
    cmd: &mut Command,
    role: &AgentRole,
) -> Result<Option<tempfile::NamedTempFile>> {
    if role.mcp_servers.is_empty() {
        return Ok(None);
    }
    let Some(json) = materialize_mcp_config(&role.mcp_servers).map_err(|e| {
        Error::Config(format!(
            "MCP config serialization for role '{}': {e}",
            role.name
        ))
    })?
    else {
        // materialize_mcp_config returns None only when servers is empty,
        // and that case is guarded above — this branch is unreachable.
        return Ok(None);
    };
    let tmp = tempfile::Builder::new()
        .prefix("agentry-mcp-")
        .suffix(".json")
        .tempfile()
        .map_err(|e| Error::Config(format!("MCP config tempfile for role '{}': {e}", role.name)))?;
    std::fs::write(tmp.path(), json.as_bytes())
        .map_err(|e| Error::Config(format!("MCP config write for role '{}': {e}", role.name)))?;
    let spec = format!("{}:/run/agentry/claude.json:ro", tmp.path().display());
    cmd.arg("-v").arg(spec);
    tracing::debug!(
        role = %role.name,
        servers = role.mcp_servers.len(),
        path = %tmp.path().display(),
        "bind-mounted MCP config at /run/agentry/claude.json (entrypoint copies to writable /root/.claude.json)"
    );
    Ok(Some(tmp))
}
