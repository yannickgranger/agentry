//! The podman realisation of a per-brief `Batch`'s declared member `ContainerSpec`
//! into a `podman run` argv — the adapter's *substitution* of a declared container
//! into a runnable command, behind the `Executor` port (RFC-declarative-workloads §6/§8).
//!
//! This is the `declared ContainerSpec → podman` translation, owned by the podman
//! **adapter**, never coded directly in the daemon core: the daemon core hands the
//! adapter a declared `Workload` (`render`'s output) and the adapter realises it.
//! Holds NO `podman` process literal — it produces everything *after* the leading
//! `podman`, which the executing caller prepends; the literal lives in the
//! agent-spawn surface the `arch-ban-podman-outside-spawner` fence governs.
//!
//! **Distinct from `container.rs`** (the substrate's long-lived *service* containers,
//! reconciled by the `PodmanProvisioner`): this is the per-brief *agent* member
//! realisation — same crate (podman idioms live in one place), different concern.
//!
//! See `specs/concepts/provisioning.md ## ContainerSpec` (the render seam) and
//! `specs/concepts/spawner.md ## MemberGuard` (the lifecycle that consumes this argv).

use provisioning_model::workload::EnvValue;
use provisioning_model::ContainerSpec;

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
/// per-brief container name), `brief_label` (the already-formed `agentry.brief=<id>`
/// reaper label — the daemon owns its *shape* at the single write site in the spawner
/// module; the adapter only places it, never reconstructs the `agentry.brief=` form),
/// and `mounts` (the already-resolved `-v host:container[:mode]` specs). A
/// `VolumeMount` names a unit-scoped `Volume`, but resolving that name to a host path
/// is runtime realisation, not the pure spec's concern — so the caller resolves it and
/// passes the bind specs here. `spec.volume_mounts()` is therefore intentionally NOT
/// read by this fn (it is the input the caller resolved into `mounts`).
///
/// Two rootless-podman-on-Fedora flags are unconditional: `--network=agentry-net`
/// (members resolve each other by name) and `--security-opt label=disable` (SELinux
/// otherwise denies `:ro` reads of the host-owned workspace). The container is NOT
/// `--rm` — diagnostics survive its exit for the readiness loop / reaper (#2039).
///
/// `pub` so the peer test in `provisioning-podman/tests/` pins this argv against a
/// declared ra-query-shaped spec — a `tokio::process::Command` exposes no argv
/// introspection, so equivalence to the hand-written argv can only be asserted on the
/// returned `Vec`.
#[must_use]
pub fn container_run_args(
    spec: &ContainerSpec,
    name: &str,
    brief_label: &str,
    mounts: &[String],
) -> Vec<String> {
    // A co-scheduled member is detached (`-d`) and runs its own declared `command`.
    // Everything before the image is the declared core shared with every member —
    // including the worker (primary), which reuses [`container_base_args`] and
    // diverges only in its interaction flags (`-i`) and what follows the image
    // (entrypoint + bootstrap, not a declared `command`).
    let mut args = container_base_args(spec, name, brief_label, mounts);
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
/// "member realisation"; realisation is uniform, and the only real distinction
/// (which member the daemon pipes the bundle to and reads events from) is
/// *interaction*, layered by the caller, not a second realisation path.
///
/// `env` realisation: an `EnvValue::Value` literal becomes `-e KEY=val`; an
/// `EnvValue::From` reference becomes `-e KEY`, inheriting the host var of that
/// name (the podman realisation of a render-resolved passthru binding).
/// `spec.volume_mounts()` is intentionally NOT read here — the caller resolved the
/// unit-scoped volume names into the `mounts` bind specs (runtime realisation).
/// `brief_label` is placed verbatim — its `agentry.brief=<id>` shape is the daemon's
/// reaper contract, owned at the single write site in the spawner module.
fn container_base_args(
    spec: &ContainerSpec,
    name: &str,
    brief_label: &str,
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
        brief_label.to_string(),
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
