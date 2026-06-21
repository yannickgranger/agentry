//! The Execution context's podman adapter — the per-brief AGENT-container
//! realisation behind the `Executor` port (RFC-orchestration-substrate §10).
//! It owns the `podman ps`/`kill`/`stop` operational idioms for a brief's
//! already-running member containers (`agent_lifecycle`) and the declared
//! `ContainerSpec` → `podman run` argv realisation (`workload`).
//!
//! **Distinct from `provisioning-podman`** (the SUBSTRATE adapter: long-lived
//! service containers, image bake, readiness/lock/network probes). The two are
//! split by reason-to-change — per-brief agent spawn/teardown vs
//! substrate-converge — not by the shared `podman` mechanism (§10 D-1).
//!
//! The `LocalPodmanExecutor` and the `spawner/*` tree (the `## PodmanSpawner`
//! realisation) fold in here as one coherent adapter (D1b — the §722-S3
//! keystone): the per-brief spawn / event-loop / teardown machinery and the
//! operational leaf fns now share one crate, below the kernel `Executor` port.

mod agent_lifecycle;
pub mod localpodman;
pub mod spawner;
mod workload;

pub use agent_lifecycle::{
    check_container_running, list_runs, reap_brief_containers, stop_all_brief_containers,
    terminate_container, RunningCheck,
};
pub use localpodman::LocalPodmanExecutor;
pub use workload::container_run_args;
