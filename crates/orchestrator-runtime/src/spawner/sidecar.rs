//! Per-brief ra-query MCP sidecar (#1530 EPIC) — container naming, the
//! sidecar `podman run` argv, spawn + readiness probe, the RAII teardown
//! guard, and the remote-MCP url injection helpers.
//!
//! Mechanically relocated from the spawner module root (#1949 S1-S3);
//! behaviourally identical to the bytes it replaced.

use orchestrator_infra::{Error, Result};
use orchestrator_types::{AgentRole, BriefId};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

/// Container image for the per-brief ra-query MCP sidecar (#1530 EPIC).
/// Mirrors the fleet toolchain (`rust:1.96`) so the host-built `ra-query`
/// binary's glibc matches the image — the binary is bind-mounted, not
/// compiled in.
const RA_QUERY_SIDECAR_IMAGE: &str = "docker.io/library/rust:1.96";

/// Port `ra-query mcp --transport http` binds inside the sidecar. The coder
/// container reaches it by container name on `agentry-net`; the daemon
/// (host-resident, cannot resolve agentry-net names) probes readiness via a
/// host-published ephemeral port (`-p 127.0.0.1::9000`).
const RA_QUERY_SIDECAR_PORT: u16 = 9000;

/// Deterministic per-brief sidecar container name. The coder resolves the
/// sidecar by this name (it is the host of the injected MCP url); the guard's
/// Drop kills it by the same name. The `agentry-raq-` prefix is distinct from
/// the agent container (`agentry-<agent_id>`) so the two name spaces never
/// collide.
fn ra_query_sidecar_name(brief_id: &BriefId) -> String {
    format!("agentry-raq-{}", brief_id.0)
}

/// The container-name url the coder uses to reach its per-brief ra-query
/// sidecar over `agentry-net`. Distinct from the host probe addr (which the
/// daemon uses for readiness) — the coder is *inside* the network.
fn ra_query_sidecar_url(brief_id: &BriefId) -> String {
    format!(
        "http://{}:{RA_QUERY_SIDECAR_PORT}",
        ra_query_sidecar_name(brief_id)
    )
}

/// Resolve the host path of the `ra-query` binary bind-mounted into the
/// sidecar: `${HOME}/.local/bin/ra-query` (built for the rust:1.96 image's
/// glibc by `just ra-query-binary`). Errors if `$HOME` is unset so a
/// misconfigured environment surfaces loudly rather than mounting a bogus path.
fn ra_query_host_binary_path() -> Result<String> {
    let home = std::env::var("HOME")
        .map_err(|_| Error::Spawn("HOME unset — cannot locate ra-query host binary".into()))?;
    Ok(format!("{home}/.local/bin/ra-query"))
}

/// True when `role` declares at least one remote (url-form) MCP server — the
/// trigger for spawning a per-brief ra-query sidecar. A role with only stdio
/// (command-form) servers needs no sidecar and spawns none, so the feature is
/// DORMANT until a seed wires the url-form ra-query entry (#1530 Slice F).
///
/// `pub` so the peer tests in `tests/spawner_test.rs` can drive it directly —
/// the arch ban on inline `#[cfg(test)]` items in `src/` forbids the
/// embedded-tests alternative.
#[must_use]
pub fn role_has_remote_mcp(role: &AgentRole) -> bool {
    role.mcp_servers.iter().any(|s| s.url.is_some())
}

/// Rewrite every remote (url-form) MCP entry's `url` to point at this brief's
/// sidecar, leaving stdio (command-form) entries untouched. Consumes and
/// returns `role` so the caller threads the rewritten value forward — the seed
/// url is a placeholder; the real per-brief sidecar url is only known once the
/// sidecar is spawned.
///
/// `pub` so the peer tests in `tests/spawner_test.rs` can drive it directly —
/// the arch ban on inline `#[cfg(test)]` items in `src/` forbids the
/// embedded-tests alternative.
#[must_use]
pub fn inject_sidecar_url(mut role: AgentRole, url: &str) -> AgentRole {
    for server in &mut role.mcp_servers {
        if server.url.is_some() {
            server.url = Some(url.to_string());
        }
    }
    role
}

/// RAII guard that kills the per-brief ra-query sidecar on drop. The container
/// runs `--rm`, so `podman kill` both stops and removes it. Drop is
/// best-effort and synchronous (blocking `podman kill`): a leaked sidecar is
/// bounded by the brief's own wall-clock reaper, but the guard makes the
/// common path deterministic.
pub struct RaQuerySidecarGuard {
    name: String,
}

impl RaQuerySidecarGuard {
    /// The sidecar container name this guard owns (test-visible).
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl Drop for RaQuerySidecarGuard {
    fn drop(&mut self) {
        // Best-effort, blocking — Drop is sync; `--rm` removes on kill.
        let _ = std::process::Command::new("podman")
            .arg("kill")
            .arg(&self.name)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

/// The `podman` argv (everything after the leading `podman`) for the ra-query
/// sidecar. Pure + `pub` so the peer test in `tests/spawner_test.rs` pins the
/// two rootless-podman-on-Fedora load-bearing flags — a `tokio::process::Command`
/// exposes no argv introspection, so these can only be asserted on a returned
/// `Vec`. Both were runtime-only bugs the reviewer's compile-gate could not catch
/// (the sidecar shipped dormant); a smoke run surfaced them:
///
/// * **Ephemeral host port uses podman's EMPTY-host-port form** —
///   `127.0.0.1::PORT`. A literal `0` (`127.0.0.1:0:PORT`) is REJECTED by podman
///   (`port numbers must be between 1 and 65535 (inclusive), got 0`) and the
///   container never starts.
/// * **`--security-opt label=disable`** — rootless podman on Fedora/Silverblue
///   cannot read the host-owned `:ro` `/workspace` without it (SELinux denies
///   `chdir` with EACCES and ra-query exits). This mirrors `apply_role_mounts`,
///   which disables label translation for every mounted agentry container; the
///   sidecar carries mounts and must do the same. `:z`/`:Z` is wrong here — it
///   would relabel the shared host workspace.
///
/// `brief_id` is the raw brief identifier string (e.g. `brf_abc123`). The
/// `--label agentry.brief=<id>` flag registers the sidecar in the reaper's
/// per-brief container set so `ReaperSink::kill_containers` reaps it on any
/// terminal transition or orphan-reap path — the abnormal-exit backstop the
/// spec mandates (spawner.md #### RaQuerySidecar). Distinct from the
/// `--security-opt label=disable` SELinux flag above; both coexist.
#[must_use]
pub fn ra_query_sidecar_run_args(
    name: &str,
    brief_id: &str,
    workspace_spec: &str,
    binary_spec: &str,
) -> Vec<String> {
    vec![
        "run".into(),
        "-d".into(),
        "--rm".into(),
        "--network=agentry-net".into(),
        "--security-opt".into(),
        "label=disable".into(),
        "--name".into(),
        name.into(),
        "--label".into(),
        format!("agentry.brief={brief_id}"),
        "-p".into(),
        format!("127.0.0.1::{RA_QUERY_SIDECAR_PORT}"),
        "-v".into(),
        workspace_spec.into(),
        "-v".into(),
        binary_spec.into(),
        RA_QUERY_SIDECAR_IMAGE.into(),
        "ra-query".into(),
        "mcp".into(),
        "--transport".into(),
        "http".into(),
        "--workspace".into(),
        "/workspace".into(),
        "--bind".into(),
        format!("0.0.0.0:{RA_QUERY_SIDECAR_PORT}"),
    ]
}

/// Spawn the per-brief ra-query MCP sidecar on `agentry-net` and block until it
/// accepts connections. Returns the [`RaQuerySidecarGuard`] (kills it on drop)
/// and the **container-name url** the coder uses to reach it.
///
/// Topology: the sidecar serves `ra-query mcp --transport http` on
/// `0.0.0.0:9000` inside the container. The coder reaches it by container name
/// (`http://agentry-raq-<id>:9000`). The daemon is host-resident and cannot
/// resolve agentry-net container names, so readiness is probed via a
/// host-published ephemeral port (`-p 127.0.0.1::9000` → `podman port`).
///
/// The workspace is mounted `:ro` at `/workspace` (ra-query only reads); the
/// host `~/.local/bin/ra-query` binary is mounted `:ro` at
/// `/usr/local/bin/ra-query`.
///
/// `pub` so the peer tests in `tests/spawner_test.rs` can drive it directly —
/// the arch ban on inline `#[cfg(test)]` items in `src/` forbids the
/// embedded-tests alternative.
pub async fn spawn_ra_query_sidecar(
    brief_id: &BriefId,
    workspace_host_path: &Path,
) -> Result<(RaQuerySidecarGuard, String)> {
    let name = ra_query_sidecar_name(brief_id);
    let workspace_spec = format!("{}:/workspace:ro", workspace_host_path.display());
    let binary_spec = format!(
        "{}:/usr/local/bin/ra-query:ro",
        ra_query_host_binary_path()?
    );
    let args = ra_query_sidecar_run_args(&name, &brief_id.0, &workspace_spec, &binary_spec);
    let status = Command::new("podman")
        .args(&args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .map_err(|e| Error::Spawn(format!("ra-query sidecar `podman run` failed: {e}")))?;
    if !status.success() {
        return Err(Error::Spawn(format!(
            "ra-query sidecar `podman run` exited {status} for {name}"
        )));
    }

    // Guard now owns teardown — if the readiness probe errors below, dropping
    // it kills the just-started container instead of leaking it.
    let guard = RaQuerySidecarGuard { name: name.clone() };
    let probe_addr = sidecar_host_probe_addr(&name).await?;
    await_sidecar_ready(&probe_addr).await?;
    Ok((guard, ra_query_sidecar_url(brief_id)))
}

/// Resolve the host-published address (`127.0.0.1:<ephemeral>`) podman mapped
/// the sidecar's port to, via `podman port <name> 9000`. The daemon connects
/// here to probe readiness; it cannot reach the in-network `0.0.0.0:9000`.
async fn sidecar_host_probe_addr(name: &str) -> Result<String> {
    let out = Command::new("podman")
        .arg("port")
        .arg(name)
        .arg(RA_QUERY_SIDECAR_PORT.to_string())
        .output()
        .await
        .map_err(|e| Error::Spawn(format!("ra-query sidecar `podman port` failed: {e}")))?;
    if !out.status.success() {
        return Err(Error::Spawn(format!(
            "ra-query sidecar `podman port {name}` exited {}",
            out.status
        )));
    }
    // `podman port` prints `<host>:<ephemeral>`, one mapping per line. Take the
    // first non-empty line and normalise a `0.0.0.0` host to loopback for the
    // daemon's connect (the publish spec bound 127.0.0.1).
    let mapping = String::from_utf8_lossy(&out.stdout);
    let first = mapping
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .ok_or_else(|| Error::Spawn(format!("ra-query sidecar `podman port {name}` empty")))?;
    Ok(first.replace("0.0.0.0", "127.0.0.1"))
}

/// Block until the sidecar accepts a TCP connection on `addr`, or error after
/// a bounded wait. A successful connect is a sufficient liveness signal for the
/// coder's first MCP call (the MCP client retries the handshake). Bounded at
/// 60 × 500ms = 30s — a cold `rust:1.96` start plus ra-query boot.
async fn await_sidecar_ready(addr: &str) -> Result<()> {
    const ATTEMPTS: u32 = 60;
    const INTERVAL: Duration = Duration::from_millis(500);
    for _ in 0..ATTEMPTS {
        if tokio::net::TcpStream::connect(addr).await.is_ok() {
            return Ok(());
        }
        tokio::time::sleep(INTERVAL).await;
    }
    let waited_secs = u64::from(ATTEMPTS) * (INTERVAL.as_millis() as u64) / 1000;
    Err(Error::Spawn(format!(
        "ra-query sidecar not ready at {addr} after {waited_secs}s"
    )))
}
