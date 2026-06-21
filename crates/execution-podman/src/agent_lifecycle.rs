//! The per-brief AGENT-container OPERATIONAL surface on podman — the adapter's
//! realisation of "observe and tear down a brief's already-running containers":
//! the liveness probe, the wall-clock/orphan reap, the operator-abort terminate,
//! and the abort-all sweep. The daemon names brief/container INTENT through the
//! reaper + executor ports; THIS module owns the `podman ps`/`kill`/`stop`
//! invocation and the `label=agentry.brief=<id>` filter + `{{.Names}}` template
//! SHAPE, so a future `NomadExecutor` sibling realises the same intents without the
//! daemon ever naming a runtime (RFC-orchestration-substrate §5/§6: "execution
//! detail lives ONLY in the adapter; direct podman coupling in the daemon is
//! deleted as adapters absorb it").
//!
//! **Distinct from `container.rs`** (the substrate's long-lived SERVICE containers,
//! reconciled by `PodmanProvisioner`) and from **`workload.rs`** (the per-brief
//! SPAWN argv): this is the OPERATIONAL management of members that are already
//! running. The `agentry.brief=<id>` label VALUE is formed once at the daemon's
//! single write-site (`spawner::member::brief_label`) and passed in as
//! `brief_label`; this module only PLACES it into the `--filter label=…` podman
//! shape, never reconstructs the `agentry.brief=` form (the
//! `arch-ban-inline-brief-label` fence keeps that shape single-sited in the daemon).
//!
//! The daemon keeps all INTERPRETATION: [`check_container_running`] returns the raw
//! probe signals and each caller applies its own fail-safe POLICY (the reaper fails
//! closed via `ContainerLiveness::from_ps_probe`, #1559; the boot reattach scan
//! fails open-to-dead). The adapter logs only the podman-specific failures, at the
//! invocation.

use std::process::Output;
use tokio::process::Command;

/// `RunningCheck` is a value object of the `Executor` port — kernel-OWNED
/// (`orchestrator-types`) so the port method `observe` can return it without
/// importing an adapter (RFC-orchestration-substrate §10; A2). This adapter
/// PRODUCES it from `podman ps`; re-exported here for the producing free fn's
/// callers. Spec: `specs/concepts/spawner.md ## RunningCheck`.
pub use orchestrator_types::RunningCheck;

/// Probe whether the container named `name` is in the running set —
/// `podman ps --filter name=<name> --format {{.Names}}` — returning the raw
/// [`RunningCheck`] signals for the daemon to classify per its caller's fail-safe
/// direction. The podman invocation + the `{{.Names}}` template live HERE, never at
/// the daemon call site.
pub async fn check_container_running(name: &str) -> RunningCheck {
    match Command::new("podman")
        .args([
            "ps",
            "--filter",
            &format!("name={name}"),
            "--format",
            "{{.Names}}",
        ])
        .output()
        .await
    {
        Ok(o) => RunningCheck {
            spawned: true,
            exit_success: o.status.success(),
            listed: !String::from_utf8_lossy(&o.stdout).trim().is_empty(),
        },
        Err(e) => {
            tracing::warn!(container = %name, error = %e, "podman ps spawn failed (liveness probe)");
            RunningCheck {
                spawned: false,
                exit_success: false,
                listed: false,
            }
        }
    }
}

/// Tear down every container carrying the `agentry.brief=<id>` reaper label
/// (`brief_label`, the already-formed `agentry.brief=<id>` value from the daemon's
/// single write-site): `podman ps --filter label=<brief_label> --format {{.Names}}`
/// then `podman kill <name>` per listed container. Returns the names successfully
/// killed (for the daemon's brief-level logging); the podman-specific failures (a
/// failed `ps`, a failed `kill`) are logged HERE, at the invocation. Best-effort:
/// a "container already gone" is not an error. The `--filter label=…` / `{{.Names}}`
/// SHAPE lives HERE; the daemon passes only the pre-formed label.
pub async fn reap_brief_containers(brief_label: &str) -> Vec<String> {
    let listed = match Command::new("podman")
        .args([
            "ps",
            "--filter",
            &format!("label={brief_label}"),
            "--format",
            "{{.Names}}",
        ])
        .output()
        .await
    {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).into_owned(),
        Ok(o) => {
            tracing::warn!(
                label = %brief_label,
                status = ?o.status,
                stderr = %String::from_utf8_lossy(&o.stderr),
                "podman ps failed (reap)",
            );
            return Vec::new();
        }
        Err(e) => {
            tracing::warn!(label = %brief_label, error = %e, "podman ps spawn failed (reap)");
            return Vec::new();
        }
    };
    let mut killed = Vec::new();
    for name in listed.split_whitespace() {
        match Command::new("podman").args(["kill", name]).output().await {
            Ok(o) if o.status.success() => killed.push(name.to_string()),
            Ok(o) => tracing::warn!(
                container = %name,
                status = ?o.status,
                stderr = %String::from_utf8_lossy(&o.stderr),
                "podman kill failed (reap)",
            ),
            Err(e) => {
                tracing::warn!(container = %name, error = %e, "podman kill spawn failed (reap)")
            }
        }
    }
    killed
}

/// Deliver `signal` (e.g. `SIGTERM`) to the container named `name` —
/// `podman kill --signal <signal> <name>` — returning the raw `Output` for the
/// CALLER to classify (a non-success status is the caller's to map, e.g. the
/// executor maps it to `ExecutorError::Signal`; the dashboard to a 503). The
/// `podman kill --signal` SHAPE lives HERE; the caller names only container + signal.
pub async fn terminate_container(name: &str, signal: &str) -> std::io::Result<Output> {
    Command::new("podman")
        .args(["kill", "--signal", signal, name])
        .output()
        .await
}

/// Stop every container carrying any `agentry.brief` label — the operator
/// `abort --all` sweep — `podman ps --filter label=agentry.brief -q` then
/// `podman stop -t 1 <id>` per id. Returns the ids stopped; best-effort, a failed
/// stop is logged and skipped. The bare `agentry.brief` label key + the
/// `-q` / `stop -t 1` SHAPE live HERE.
pub async fn stop_all_brief_containers() -> Vec<String> {
    let out = match Command::new("podman")
        .args(["ps", "--filter", "label=agentry.brief", "-q"])
        .output()
        .await
    {
        Ok(o) => o,
        Err(e) => {
            tracing::warn!(error = %e, "podman ps spawn failed (abort-all)");
            return Vec::new();
        }
    };
    let ids = String::from_utf8_lossy(&out.stdout).into_owned();
    let mut stopped = Vec::new();
    for id in ids.split_whitespace() {
        match Command::new("podman")
            .args(["stop", "-t", "1", id])
            .output()
            .await
        {
            Ok(o) if o.status.success() => stopped.push(id.to_string()),
            Ok(o) => tracing::warn!(
                container = %id,
                status = ?o.status,
                "podman stop failed (abort-all)",
            ),
            Err(e) => {
                tracing::warn!(container = %id, error = %e, "podman stop spawn failed (abort-all)")
            }
        }
    }
    stopped
}

/// Enumerate the running set scoped by the `agentry.brief` label, reconstructing
/// each member's identity from its own labels. `scope` is the pre-formed
/// `agentry.brief=<id>` label value (one brief — the daemon's single write-site
/// shape) or `None` (every brief, the bare `agentry.brief` key — the abort-all
/// shape). Returns `(brief_id, agent_id, container_name)` per listed container,
/// read from the `agentry.brief` / `agentry.agent` labels + the name; best-effort
/// (a failed `ps` logs HERE and returns empty). The `podman ps --filter label=… `
/// `--format` SHAPE + the label reads live HERE; the daemon names only the brief
/// scope (the port reconstructs the `RunHandle`).
pub async fn list_runs(scope: Option<&str>) -> Vec<(String, String, String)> {
    let filter = match scope {
        Some(label) => format!("label={label}"),
        None => "label=agentry.brief".to_string(),
    };
    let out = match Command::new("podman")
        .args([
            "ps",
            "--filter",
            &filter,
            "--format",
            "{{.Label \"agentry.brief\"}}\t{{.Label \"agentry.agent\"}}\t{{.Names}}",
        ])
        .output()
        .await
    {
        Ok(o) if o.status.success() => o,
        Ok(o) => {
            tracing::warn!(
                filter = %filter,
                status = ?o.status,
                stderr = %String::from_utf8_lossy(&o.stderr),
                "podman ps failed (list_runs)",
            );
            return Vec::new();
        }
        Err(e) => {
            tracing::warn!(filter = %filter, error = %e, "podman ps spawn failed (list_runs)");
            return Vec::new();
        }
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let mut parts = line.split('\t');
            let brief = parts.next()?.trim();
            let agent = parts.next()?.trim();
            let name = parts.next()?.trim();
            if name.is_empty() {
                return None;
            }
            Some((brief.to_string(), agent.to_string(), name.to_string()))
        })
        .collect()
}
