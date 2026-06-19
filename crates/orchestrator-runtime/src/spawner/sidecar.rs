//! Per-brief declared sidecars (RFC-declarative-workloads §6/§8) — the realisation
//! of a `Batch`'s declared sidecar members on podman: the `podman run` argv from a
//! declared [`ContainerSpec`] ([`container_run_args`]), spawn + readiness driven by
//! the member's declared [`ContainerProbe`], the RAII teardown guard, and the
//! coder's MCP-url resolution to the deterministic sidecar address.
//!
//! Supersedes the imperative ra-query path (#1530): existence is **declared**
//! (`AgentRole.sidecars`), not inferred (`role_has_remote_mcp`); shape is
//! **declared** (the member `ContainerSpec`), not a hardcoded argv
//! (`ra_query_sidecar_run_args`); the binary is **baked** into the declared image
//! (`agentry-ra-query`), not host-mounted; and the coder reaches the sidecar at a
//! deterministic name, substituted into its remote-MCP entry by
//! [`point_remote_mcp_at`] rather than the post-spawn `inject_sidecar_url` rewrite.

use orchestrator_infra::{Error, Result};
use orchestrator_types::{AgentRole, BriefId};
use provisioning_model::workload::EnvValue;
use provisioning_model::{ContainerProbe, ContainerSpec};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

/// Deterministic per-brief container name for the declared sidecar at index `idx`.
/// The coder resolves the sidecar by this name (it is the host of its MCP url) and
/// the guard's Drop stops and removes it by the same name. The `agentry-sc-` prefix
/// is distinct from the agent container (`agentry-<agent_id>`) so the two name
/// spaces never collide, and per-brief + per-index so concurrent briefs and
/// multi-sidecar units never clash on `agentry-net`.
///
/// `pub` so the peer test in `tests/spawner_test.rs` pins the shape — the arch ban
/// on inline `#[cfg(test)]` items in `src/` forbids the embedded-tests alternative.
#[must_use]
pub fn declared_sidecar_name(brief_id: &BriefId, idx: usize) -> String {
    format!("agentry-sc-{}-{idx}", brief_id.0)
}

/// The container-name url the coder uses to reach a declared sidecar over
/// `agentry-net`: `http://<name>:<port><path>`. Distinct from the host probe addr
/// (which the daemon uses for readiness) — the coder is *inside* the network. The
/// `path` is the member's `Http` `ContainerProbe` path (`/mcp` for ra-query): the
/// MCP server only answers there, so a bare `:<port>` url 404s and the coder loses
/// the tool entirely. Deterministic from the name the backend assigned, so the
/// substitution is pure — no post-spawn rewrite.
///
/// `pub` so the peer test in `tests/spawner_test.rs` pins the `/mcp` suffix.
#[must_use]
pub fn declared_sidecar_url(name: &str, port: u16, path: &str) -> String {
    format!("http://{name}:{port}{path}")
}

/// Point every remote (url-form) MCP entry of `role` at `url` — the declared
/// sidecar's deterministic address. Supersedes `inject_sidecar_url`: existence is
/// declared (`role.sidecars`) and the url is the sidecar's deterministic address
/// known *before* spawn, so this is a pure substitution, not an inferred post-spawn
/// rewrite. Stdio (command-form) entries are untouched. The single url-form entry
/// maps to the unit's declared sidecar (the coder declares one of each).
///
/// `pub` so the peer test in `tests/spawner_test.rs` can drive it directly.
#[must_use]
pub fn point_remote_mcp_at(mut role: AgentRole, url: &str) -> AgentRole {
    for server in &mut role.mcp_servers {
        if server.url.is_some() {
            server.url = Some(url.to_string());
        }
    }
    role
}

/// RAII guard that stops and removes a declared sidecar container on drop. The
/// container is NOT `--rm` (retained on exit for diagnostics), so Drop uses
/// `podman rm -f` — stop-and-remove in one step — rather than `podman kill`, which
/// would leave a stopped-but-present container. Drop is best-effort and synchronous
/// (blocking `std::process`): a leaked sidecar is bounded by the brief's own
/// wall-clock reaper (`agentry.brief` label sweep), but the guard makes the common
/// path deterministic. See `specs/concepts/spawner.md ## DeclaredSidecarGuard`.
pub struct DeclaredSidecarGuard {
    name: String,
}

impl DeclaredSidecarGuard {
    /// The sidecar container name this guard owns (test-visible).
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl Drop for DeclaredSidecarGuard {
    fn drop(&mut self) {
        // Best-effort, blocking — `rm -f` stops and removes in one step (the
        // container is not --rm, so `kill` alone would leave it stopped-but-present).
        let _ = std::process::Command::new("podman")
            .args(["rm", "-f", &self.name])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

/// Realise a declared member [`ContainerSpec`] into the `podman run` argv (everything
/// after the leading `podman`) — the podman backend's *substitution* of a declared
/// container into a runnable command (RFC-declarative-workloads §8 SUPERSEDE).
///
/// The **declared** pieces are read straight off `spec`: the image (`Display`, so a
/// bare `name` or `name@digest`), the `command`, the published `ports`
/// (`-p 127.0.0.1::<port>` — the empty-host-port ephemeral form podman requires;
/// `127.0.0.1:0:<port>` is rejected outright), and the `env` (an `EnvValue::Value`
/// literal becomes `-e KEY=val`; an `EnvValue::From` reference becomes `-e KEY`,
/// inheriting the host var of that name — the podman realisation of a render-resolved
/// passthru binding, since `render` emits passthru as `From`).
///
/// The **realised**, non-declared pieces are passed in by the caller: `name` (the
/// per-brief container name), `brief_id` (the reaper label value), and `mounts` (the
/// already-resolved `-v host:container[:mode]` specs). A `VolumeMount` names a
/// unit-scoped `Volume`, but resolving that name to a host path is runtime
/// realisation, not the pure spec's concern — so the caller resolves it and passes
/// the bind specs here. `spec.volume_mounts()` is therefore intentionally NOT read
/// by this fn (it is the input the caller resolved into `mounts`).
///
/// Two rootless-podman-on-Fedora flags are unconditional: `--network=agentry-net`
/// (members resolve each other by name) and `--security-opt label=disable` (SELinux
/// otherwise denies `:ro` reads of the host-owned workspace). The container is NOT
/// `--rm` — diagnostics survive its exit for the readiness loop / reaper (#2039).
///
/// `pub` so the peer test in `tests/spawner_test.rs` pins this argv against a declared
/// ra-query-shaped spec — a `tokio::process::Command` exposes no argv introspection,
/// so equivalence to the hand-written argv can only be asserted on the returned `Vec`.
#[must_use]
pub fn container_run_args(
    spec: &ContainerSpec,
    name: &str,
    brief_id: &str,
    mounts: &[String],
) -> Vec<String> {
    // A co-scheduled member is detached (`-d`) and runs its own declared `command`.
    // Everything before the image is the declared core shared with every member —
    // including the worker (primary), which reuses [`container_base_args`] and
    // diverges only in its interaction flags (`-i`) and what follows the image
    // (entrypoint + bootstrap, not a declared `command`).
    let mut args = container_base_args(spec, name, brief_id, mounts);
    args.insert(1, "-d".into());
    args.push(spec.image().to_string());
    args.extend(spec.command().iter().cloned());
    args
}

/// The declared core of a member's `podman run` argv — the part identical for
/// **every** realized member regardless of interaction mode: `run`, the
/// `agentry-net` join, the SELinux `label=disable` opt, the per-brief `--name`, the
/// `agentry.brief` reaper label, the published `ports`, the resolved `mounts`, the
/// declared `env`. It stops **before** the image so the caller can insert its
/// interaction flag (`-d` for a detached co-scheduled member, `-i` for the worker)
/// and then append the image plus whatever follows it (a member's declared
/// `command`, or the worker's entrypoint + bootstrap).
///
/// This is the single declared-`ContainerSpec` → podman realisation both the
/// co-scheduled members and the primary worker share — there is no separate
/// "sidecar realisation"; realisation is uniform, and the only real distinction
/// (which member the daemon pipes the bundle to and reads events from) is
/// *interaction*, layered by the caller, not a second realisation path.
///
/// `env` realisation: an `EnvValue::Value` literal becomes `-e KEY=val`; an
/// `EnvValue::From` reference becomes `-e KEY`, inheriting the host var of that
/// name (the podman realisation of a render-resolved passthru binding).
/// `spec.volume_mounts()` is intentionally NOT read here — the caller resolved the
/// unit-scoped volume names into the `mounts` bind specs (runtime realisation).
fn container_base_args(
    spec: &ContainerSpec,
    name: &str,
    brief_id: &str,
    mounts: &[String],
) -> Vec<String> {
    let mut args = vec![
        "run".into(),
        "--network=agentry-net".into(),
        "--security-opt".into(),
        "label=disable".into(),
        "--name".into(),
        name.into(),
        "--label".into(),
        format!("agentry.brief={brief_id}"),
    ];
    for port in spec.ports() {
        args.push("-p".into());
        args.push(format!("127.0.0.1::{port}"));
    }
    for mount in mounts {
        args.push("-v".into());
        args.push(mount.clone());
    }
    for entry in spec.env() {
        args.push("-e".into());
        match &entry.value {
            EnvValue::Value(value) => args.push(format!("{}={value}", entry.key)),
            EnvValue::From(_) => args.push(entry.key.clone()),
        }
    }
    args
}

/// How many times to attempt spawning a sidecar before surfacing a loud
/// `InfraBlocker`. A pre-readiness crash (contention / OOM / podman race — #2039)
/// is transient; a small bounded retry self-heals without hiding a deterministic
/// failure (per spawner.md INV-spawner-sidecar-respawn-then-blocker).
const SIDECAR_RESPAWN_ATTEMPTS: u32 = 3;

/// Delay between a failed sidecar spawn attempt and the next — gives the host a
/// brief window to release pressure (memory, podman state) that caused the crash.
const SIDECAR_RESPAWN_BACKOFF: Duration = Duration::from_secs(2);

/// Spawn a declared sidecar member (`args` is the [`container_run_args`] output) on
/// `agentry-net` and block until its declared readiness probe passes. `port` is the
/// member's published container port (the daemon probes it via a host-published
/// ephemeral port — it cannot resolve agentry-net names); `probe` is the member's
/// declared [`ContainerProbe`]. Returns the [`DeclaredSidecarGuard`] (stops and
/// removes it on drop).
///
/// A sidecar that exits before readiness is respawned up to
/// [`SIDECAR_RESPAWN_ATTEMPTS`] times with a [`SIDECAR_RESPAWN_BACKOFF`] delay; on
/// each failed attempt the dead container is explicitly `rm -f`'d (it is NOT `--rm`,
/// so it persists for the diagnostic read) before the next spawn. Once the budget is
/// exhausted the last captured error — carrying the exit status + log tail from
/// `sidecar_exited_diagnostic` — is surfaced as the `InfraBlocker` detail.
///
/// `pub` so the peer tests in `tests/spawner_test.rs` can drive it directly.
pub async fn spawn_declared_sidecar(
    name: &str,
    args: &[String],
    port: u16,
    probe: Option<&ContainerProbe>,
) -> Result<DeclaredSidecarGuard> {
    let mut last_err = Error::Spawn(format!("sidecar {name}: no spawn attempted"));
    for attempt in 0..SIDECAR_RESPAWN_ATTEMPTS {
        let status = Command::new("podman")
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await
            .map_err(|e| Error::Spawn(format!("sidecar `podman run` failed: {e}")))?;
        if !status.success() {
            return Err(Error::Spawn(format!(
                "sidecar `podman run` exited {status} for {name}"
            )));
        }

        match await_sidecar_ready(name, port, probe).await {
            Ok(()) => {
                return Ok(DeclaredSidecarGuard {
                    name: name.to_string(),
                })
            }
            Err(e) => {
                last_err = e;
                // Explicitly remove the crashed or stuck container. It is not --rm,
                // so it persists after exit; remove it before any respawn, and also
                // on the last attempt so the reaper is not the only cleanup path.
                let _ = Command::new("podman")
                    .arg("rm")
                    .arg("-f")
                    .arg(name)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .await;
                if attempt + 1 < SIDECAR_RESPAWN_ATTEMPTS {
                    tokio::time::sleep(SIDECAR_RESPAWN_BACKOFF).await;
                }
            }
        }
    }
    Err(last_err)
}

/// Resolve the host-published address (`127.0.0.1:<ephemeral>`) podman mapped the
/// sidecar's `port` to, via `podman port <name> <port>`. The daemon connects here to
/// probe readiness; it cannot reach the in-network `0.0.0.0:<port>`.
async fn sidecar_host_probe_addr(name: &str, port: u16) -> Result<String> {
    let out = Command::new("podman")
        .arg("port")
        .arg(name)
        .arg(port.to_string())
        .output()
        .await
        .map_err(|e| Error::Spawn(format!("sidecar `podman port` failed: {e}")))?;
    if !out.status.success() {
        return Err(Error::Spawn(format!(
            "sidecar `podman port {name}` exited {}",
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
        .ok_or_else(|| Error::Spawn(format!("sidecar `podman port {name}` empty")))?;
    Ok(first.replace("0.0.0.0", "127.0.0.1"))
}

/// Block until the sidecar's declared readiness probe passes, or error after the
/// probe's bounded budget. The declared `ContainerProbe` selects the check; the
/// podman backend realises `Http` (the only probe a podman sidecar uses today) by
/// POSTing an MCP `initialize` to the probe path — a bare TCP connect false-greens a
/// served-but-wrong-path endpoint, so the MCP POST validates the EXACT path the coder
/// will use (a 404 on a path mismatch keeps the sidecar un-ready, a loud
/// `InfraBlocker` rather than silent grep degradation). `Tcp`/`Exec`/absent probes
/// are unsupported on the podman sidecar path and surface loudly — the declared
/// ra-query sidecar carries `Http{/mcp}`.
async fn await_sidecar_ready(name: &str, port: u16, probe: Option<&ContainerProbe>) -> Result<()> {
    match probe {
        Some(ContainerProbe::Http {
            path,
            timeout_secs,
            retries,
        }) => await_http_ready(name, port, path, *timeout_secs, *retries).await,
        other => Err(Error::Spawn(format!(
            "sidecar {name}: podman readiness requires an Http ContainerProbe, got {other:?}"
        ))),
    }
}

/// Realise an `Http` `ContainerProbe`: resolve the host-published address and POST an
/// MCP `initialize` to `<addr><path>`, retrying up to `retries` times at a 500ms
/// interval (`timeout_secs` is the per-request HTTP timeout). If the container exits
/// before readiness the loop stops early with the captured exit-status + log-tail
/// diagnostic; the caller's respawn loop then removes the stopped container and
/// retries.
async fn await_http_ready(
    name: &str,
    port: u16,
    path: &str,
    timeout_secs: u64,
    retries: u32,
) -> Result<()> {
    const INTERVAL: Duration = Duration::from_millis(500);
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| Error::Spawn(format!("sidecar readiness client: {e}")))?;
    let mut last = String::from("not yet probed");
    for _ in 0..retries {
        if let Some(diag) = sidecar_exited_diagnostic(name).await {
            return Err(Error::Spawn(diag));
        }
        match sidecar_host_probe_addr(name, port).await {
            Ok(addr) => {
                let url = format!("http://{addr}{path}");
                match http_mcp_ready(&client, &url).await {
                    Ok(()) => return Ok(()),
                    Err(why) => last = why,
                }
            }
            Err(e) => last = e.to_string(),
        }
        tokio::time::sleep(INTERVAL).await;
    }
    let waited_secs = u64::from(retries) * (INTERVAL.as_millis() as u64) / 1000;
    Err(Error::Spawn(format!(
        "sidecar {name} {path} not ready after {waited_secs}s (last: {last})"
    )))
}

/// POST a minimal MCP `initialize` to `url` and report whether the endpoint answers
/// with an HTTP success. This is the readiness fence: it distinguishes a served
/// endpoint (200) from a path mismatch (404) or a not-yet-serving port (connection
/// error) — a raw TCP connect cannot. Returns the failure reason as `Err(String)` so
/// the caller can surface the last cause after the retry budget is spent.
///
/// `pub` so the peer test in `tests/spawner_test.rs` can drive it against a mock
/// server (404 → rejected, 200 → ready) without a live podman daemon.
pub async fn http_mcp_ready(
    client: &reqwest::Client,
    url: &str,
) -> std::result::Result<(), String> {
    let init = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "agentry-readiness", "version": "0" }
        }
    });
    match client
        .post(url)
        .header(
            reqwest::header::ACCEPT,
            "application/json, text/event-stream",
        )
        .json(&init)
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => Ok(()),
        Ok(resp) => Err(format!("{url} -> HTTP {}", resp.status())),
        Err(e) => Err(format!("{url} -> {e}")),
    }
}

/// If the sidecar container is no longer running, return a diagnostic string
/// carrying the exit status and log tail; `None` while it is still up (readiness
/// keeps retrying). The container is NOT `--rm`, so a crashed container survives its
/// exit in stopped state — `podman inspect` succeeds and the exit code + log tail are
/// reliably captured. `podman inspect` failure means the container was removed
/// externally (reaper or manual cleanup) before the probe could read it.
async fn sidecar_exited_diagnostic(name: &str) -> Option<String> {
    let inspect = Command::new("podman")
        .args([
            "inspect",
            "--format",
            "{{.State.Status}} {{.State.ExitCode}}",
            name,
        ])
        .output()
        .await
        .ok()?;
    if !inspect.status.success() {
        // inspect failed → container no longer present (removed externally).
        return Some(format!(
            "sidecar {name} is gone (removed externally — \
             likely entrypoint crash with external reaper cleanup); exit code and logs unavailable"
        ));
    }
    let state = String::from_utf8_lossy(&inspect.stdout);
    if state.split_whitespace().next() == Some("running") {
        return None;
    }
    let logs = Command::new("podman")
        .args(["logs", "--tail", "20", name])
        .output()
        .await
        .ok();
    let tail = logs
        .map(|o| {
            let mut t = String::from_utf8_lossy(&o.stdout).trim().to_string();
            let err = String::from_utf8_lossy(&o.stderr);
            if !err.trim().is_empty() {
                if !t.is_empty() {
                    t.push('\n');
                }
                t.push_str(err.trim());
            }
            t
        })
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "(no logs)".into());
    Some(format!(
        "sidecar {name} exited ({}) before readiness; log tail: {tail}",
        state.trim()
    ))
}
