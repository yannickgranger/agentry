//! Executor-port domain-intent types (RFC #722 R2/R4).
//!
//! The serializable data surface handed across the executor PORT: the dispatch
//! unit (`RoleSpec`), the reattach key (`RunHandle`), the terminal record
//! (`RunOutcome`), the operator signal (`RunSignal`), and the placement /
//! resource INTENT enums (`Locality`, `ResourceClass`). Image, digest, host
//! path, cpu/memory number, and node name are deliberately ABSENT — the backend
//! resolves those from the role kind when the port is wired (slice B2). The
//! async `Executor` trait that consumes these types lives in
//! `orchestrator-runtime` (this crate stays free of async-trait / futures).

use provisioning_model::VolumeSource;
use serde::{Deserialize, Serialize};

/// Placement INTENT for a run — NOT a node name. The backend maps each variant
/// to a concrete node / substrate when the port is wired (slice B2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Locality {
    Bulk,
    PublicIp,
    Trusted,
}

/// Resource INTENT for a run — NOT cpu / memory numbers. The backend maps each
/// variant to concrete resource limits when the port is wired (slice B2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ResourceClass {
    Bulk,
    Realtime,
}

/// The out-of-band operator / abort signal for a run.
///
/// RFC R1 moved permit kill-on-violation INTO the sandbox, so `signal()` is
/// reduced to this latency-tolerant operator path. Intentionally minimal and
/// extensible: additional operator signals are added as new variants here when
/// a concrete need surfaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunSignal {
    Abort,
}

/// The SERIALIZABLE, backend-reconstructible reattach key for a run (RFC R2) —
/// NOT an in-process child handle.
///
/// `daemon_resume` reattaches `events()` / `signal()` / `await_outcome()` to an
/// already-running role by reconstructing the backend reference from this
/// handle after a daemon restart. `brief_id` locates the role's trace stream
/// `agentry:brief:<brief_id>:trace` (read by `events()`) and resolves the
/// container the abort signal kills; daemon-restart reattach keys off it too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunHandle {
    pub brief_id: crate::BriefId,
    pub agent_id: String,
    pub container_name: String,
}

/// Terminal outcome of one role-run.
///
/// Role-emitted messages flow via the event stream, not this record; downstream
/// routing is reconciled when the port is wired (slice B2).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunOutcome {
    pub handle: RunHandle,
    pub verdict: crate::Verdict,
}

/// The domain-intent dispatch unit handed across the executor port.
///
/// The workspace travels as **declared intent**: `workspace_source` is the
/// portable [`VolumeSource`] the composition root resolved (a `GitClone` for a
/// repo-backed brief, `HostBind` for a scratch role), which the backend places
/// into the rendered `Workload`. The backend re-derives the *realised* host
/// mount path deterministically from the brief id — so this struct carries the
/// declaration, never a host path. Image / script / resources are resolved by
/// the backend from `role_kind` (R4 — this struct is image-free by construction).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RoleSpec {
    pub brief: crate::Brief,
    /// The versioned role reference (`name` + `version`) the backend resolves
    /// to a concrete role record via `fetch_role(name, version)`. A bare
    /// `RoleName` would drop the pinned version the resolver requires.
    pub role_kind: crate::RoleRef,
    pub permit: crate::WorkPermit,
    pub resource_class: ResourceClass,
    pub locality: Locality,
    pub team_context: TeamContext,
    pub profile: Option<crate::Profile>,
    /// The declared workspace source the composition root resolved for this
    /// role — `Some(GitClone{..})` for a repo-backed clone, `Some(HostBind{..})`
    /// for a scratch role, `None` for a role declaring no workspace mount. The
    /// backend hands it to `render`, which places it as the unit's `workspace`
    /// volume; the realised host bind is re-derived from the brief id, never
    /// carried here. Defaults `None` for back-compat with serialized specs that
    /// predate the declared-workspace wiring.
    #[serde(default)]
    pub workspace_source: Option<VolumeSource>,
    pub default_forge_host: Option<String>,
    /// Whether the configured forge serves a self-signed TLS cert
    /// (`cfg.forge.tls_insecure`). Threaded to the spawn script so it injects
    /// the git/cargo TLS-bypass env when true. Defaults false (production-safe).
    #[serde(default)]
    pub forge_tls_insecure: bool,
    #[serde(default = "default_role_spec_cluster_window_seconds")]
    pub default_cluster_window_seconds: u64,
}

fn default_role_spec_cluster_window_seconds() -> u64 {
    604_800
}

/// Per-brief, per-role context delivered on stdin. Accumulates in the daemon
/// as upstream roles emit `Message` events.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TeamContext {
    pub messages: Vec<RoutedMessage>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RoutedMessage {
    pub from: String,
    pub to: String,
    pub payload: serde_json::Value,
    pub at: chrono::DateTime<chrono::Utc>,
}
