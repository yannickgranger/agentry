//! Per-brief ra-query MCP sidecar (#1530 EPIC) — container naming, the
//! sidecar `podman run` argv, spawn + readiness probe, the RAII teardown
//! guard, and the remote-MCP url injection helpers.
//!
//! Mechanically relocated from the spawner module root (#1949 S1-S3);
//! behaviourally identical to the bytes it replaced.

use orchestrator_infra::{Error, Result};
use orchestrator_types::{AgentRole, BriefId};
use provisioning_model::{workload::EnvValue, ContainerSpec};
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

/// HTTP path the ra-query MCP server serves on (`ra-query mcp --transport http`
/// binds streamable-HTTP at `/mcp`). The coder's injected url AND the daemon's
/// readiness probe both derive from this single const so the two can never
/// diverge: omitting it (a bare `http://<sidecar>:9000`) makes the coder's MCP
/// client POST to `/` → HTTP 404 → the MCP server never initialises → the coder
/// silently loses every `ra-query` tool and degrades to bare `grep`, while a
/// TCP-only readiness probe false-greens the sidecar. The readiness probe POSTs
/// to this path and requires a non-error response (below), so a path mismatch is
/// caught loudly instead of shipped dormant.
const RA_QUERY_MCP_PATH: &str = "/mcp";

/// Deterministic per-brief sidecar container name. The coder resolves the
/// sidecar by this name (it is the host of the injected MCP url); the guard's
/// Drop stops and removes it by the same name. The `agentry-raq-` prefix is
/// distinct from the agent container (`agentry-<agent_id>`) so the two name
/// spaces never collide.
fn ra_query_sidecar_name(brief_id: &BriefId) -> String {
    format!("agentry-raq-{}", brief_id.0)
}

/// The container-name url the coder uses to reach its per-brief ra-query
/// sidecar over `agentry-net`. Distinct from the host probe addr (which the
/// daemon uses for readiness) — the coder is *inside* the network. Carries the
/// `/mcp` path (`RA_QUERY_MCP_PATH`): the MCP server only answers there, so a
/// bare `:9000` url 404s and the coder loses ra-query entirely.
///
/// `pub` so the peer test in `tests/spawner_test.rs` pins the `/mcp` suffix —
/// the arch ban on inline `#[cfg(test)]` items in `src/` forbids the
/// embedded-tests alternative.
#[must_use]
pub fn ra_query_sidecar_url(brief_id: &BriefId) -> String {
    format!(
        "http://{}:{RA_QUERY_SIDECAR_PORT}{RA_QUERY_MCP_PATH}",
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

/// RAII guard that stops and removes the per-brief ra-query sidecar on drop.
/// The container is NOT `--rm` (retained on exit for diagnostics), so Drop uses
/// `podman rm -f` — stop-and-remove in one step — rather than `podman kill`,
/// which would leave a stopped-but-present container. Drop is best-effort and
/// synchronous (blocking `std::process`): a leaked sidecar is bounded by the
/// brief's own wall-clock reaper (`agentry.brief` label sweep), but the guard
/// makes the common path deterministic.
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
        // Best-effort, blocking — `rm -f` stops and removes in one step (the
        // container is not --rm, so `kill` alone would leave it stopped-but-present).
        let _ = std::process::Command::new("podman")
            .args(["rm", "-f", &self.name])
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

/// Realise a declared member [`ContainerSpec`] into the `podman run` argv (everything
/// after the leading `podman`) — the podman backend's *substitution* of a declared
/// container into a runnable command. This is the realisation half of
/// RFC-declarative-workloads §8 SUPERSEDE: the spawner fold becomes "the podman
/// backend's realisation of a declared `Workload`," so a sidecar is a declared member
/// `ContainerSpec` rather than the hardcoded ra-query argv. The migration that routes
/// the live dispatch path through this fn (retiring `role_has_remote_mcp`) is the
/// next slice; this slice lands the realisation primitive + its faithfulness pin.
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
/// Two rootless-podman-on-Fedora flags are unconditional, matching the retiring
/// `ra_query_sidecar_run_args`: `--network=agentry-net` (members resolve each other
/// by name) and `--security-opt label=disable` (SELinux otherwise denies `:ro` reads
/// of the host-owned workspace). The container is NOT `--rm` — diagnostics survive
/// its exit for the readiness loop / reaper (#2039).
///
/// `pub` so the peer test in `tests/spawner_test.rs` pins this argv against a declared
/// ra-query-shaped spec — a `tokio::process::Command` exposes no argv introspection,
/// so equivalence to the hand-written argv can only be asserted on the returned `Vec`.
/// A `pub fn` imposes no `specs/concepts/` heading (graph-specs parses only `pub`
/// structs/enums/traits/types, per `specs/dialect.md ## What the Rust reader parses`).
#[must_use]
pub fn container_run_args(
    spec: &ContainerSpec,
    name: &str,
    brief_id: &str,
    mounts: &[String],
) -> Vec<String> {
    let mut args = vec![
        "run".into(),
        "-d".into(),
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
    args.push(spec.image().to_string());
    args.extend(spec.command().iter().cloned());
    args
}

/// How many times to attempt spawning the sidecar before surfacing a loud
/// `InfraBlocker`. A pre-readiness crash (contention / OOM / podman race — #2039)
/// is transient; a small bounded retry self-heals without hiding a deterministic
/// failure (per spawner.md INV-spawner-sidecar-respawn-then-blocker).
const SIDECAR_RESPAWN_ATTEMPTS: u32 = 3;

/// Delay between a failed sidecar spawn attempt and the next — gives the host a
/// brief window to release pressure (memory, podman state) that caused the crash.
const SIDECAR_RESPAWN_BACKOFF: Duration = Duration::from_secs(2);

/// Spawn the per-brief ra-query MCP sidecar on `agentry-net` and block until it
/// accepts connections. Returns the [`RaQuerySidecarGuard`] (stops and removes it
/// on drop) and the **container-name url** the coder uses to reach it.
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
/// A sidecar that exits before readiness is respawned up to
/// [`SIDECAR_RESPAWN_ATTEMPTS`] times with a [`SIDECAR_RESPAWN_BACKOFF`] delay.
/// On each failed attempt the dead container is explicitly `rm -f`'d (it is NOT
/// `--rm`, so it persists for the diagnostic read) before the next spawn. Once
/// the attempt budget is exhausted the last captured error — carrying the exit
/// status and log tail from `sidecar_exited_diagnostic` — is surfaced as the
/// `InfraBlocker` detail.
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

    let mut last_err = Error::Spawn(format!("ra-query sidecar {name}: no spawn attempted"));
    for attempt in 0..SIDECAR_RESPAWN_ATTEMPTS {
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

        match await_sidecar_ready(&name).await {
            Ok(()) => {
                // Container is ready — guard now owns teardown for the live container.
                return Ok((
                    RaQuerySidecarGuard { name: name.clone() },
                    ra_query_sidecar_url(brief_id),
                ));
            }
            Err(e) => {
                last_err = e;
                // Explicitly remove the crashed or stuck container. It is not --rm,
                // so it persists after exit; remove it before any respawn, and also
                // on the last attempt so the reaper is not the only cleanup path.
                let _ = Command::new("podman")
                    .arg("rm")
                    .arg("-f")
                    .arg(&name)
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

/// Block until the sidecar's MCP endpoint actually answers, or error after a
/// bounded wait. Two facets, both bounded-retried within one loop so a transient
/// — a host port mapping not yet published the instant `podman run -d` returns,
/// or a cold `rust:1.96` + ra-query boot — recovers instead of single-shot
/// hard-failing:
///   1. resolve the host-published address ([`sidecar_host_probe_addr`],
///      `podman port`), and
///   2. POST an MCP `initialize` to `<addr>/mcp` ([`http_mcp_ready`]) and require
///      an HTTP success.
///
/// Facet 2 is the fence: a bare TCP connect succeeds on any open port and cannot
/// catch a wrong or missing path, so readiness validates the EXACT `/mcp`
/// endpoint the coder will use. A 404 (the path-mismatch defect) keeps the
/// sidecar un-ready — a loud `Spawn` error routed to `InfraBlocker` (spawner.md
/// `#### SidecarUnavailable`) — rather than false-greening into silent grep
/// degradation. If the container has already exited (a crash / OOM), the loop
/// stops early and returns the captured exit-status + log-tail diagnostic; the
/// caller's respawn loop then removes the stopped container and retries.
/// Bounded at 60 × 500ms = 30s.
async fn await_sidecar_ready(name: &str) -> Result<()> {
    const ATTEMPTS: u32 = 60;
    const INTERVAL: Duration = Duration::from_millis(500);
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .map_err(|e| Error::Spawn(format!("ra-query sidecar readiness client: {e}")))?;
    let mut last = String::from("not yet probed");
    for _ in 0..ATTEMPTS {
        if let Some(diag) = sidecar_exited_diagnostic(name).await {
            return Err(Error::Spawn(diag));
        }
        match sidecar_host_probe_addr(name).await {
            Ok(addr) => {
                let url = format!("http://{addr}{RA_QUERY_MCP_PATH}");
                match http_mcp_ready(&client, &url).await {
                    Ok(()) => return Ok(()),
                    Err(why) => last = why,
                }
            }
            Err(e) => last = e.to_string(),
        }
        tokio::time::sleep(INTERVAL).await;
    }
    let waited_secs = u64::from(ATTEMPTS) * (INTERVAL.as_millis() as u64) / 1000;
    Err(Error::Spawn(format!(
        "ra-query sidecar {name} /mcp not ready after {waited_secs}s (last: {last})"
    )))
}

/// POST a minimal MCP `initialize` to `url` and report whether the endpoint
/// answers with an HTTP success. This is the readiness fence: it distinguishes a
/// served `/mcp` endpoint (200) from a path mismatch (404) or a not-yet-serving
/// port (connection error) — a raw TCP connect cannot. Returns the failure
/// reason as `Err(String)` so the caller can surface the last cause after the
/// retry budget is spent.
///
/// `pub` so the peer test in `tests/spawner_test.rs` can drive it against a mock
/// server (404 → rejected, 200 → ready) without a live podman daemon — the arch
/// ban on inline `#[cfg(test)]` items in `src/` forbids the embedded alternative.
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
/// keeps retrying). The container is NOT `--rm`, so a crashed container survives
/// its exit in stopped state — `podman inspect` succeeds and the exit code + log
/// tail are reliably captured. `podman inspect` failure means the container was
/// removed externally (reaper or manual cleanup) before the probe could read it.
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
            "ra-query sidecar {name} is gone (removed externally — \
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
        "ra-query sidecar {name} exited ({}) before readiness; log tail: {tail}",
        state.trim()
    ))
}
