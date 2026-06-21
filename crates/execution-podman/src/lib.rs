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
//! This slice (D1a) lands the leaf execution fns moved out of
//! `provisioning-podman` — they had zero substrate callers. The
//! `LocalPodmanExecutor` + the `spawner/*` tree fold in next (D1b).

mod agent_lifecycle;
mod workload;

pub use agent_lifecycle::{
    check_container_running, list_runs, reap_brief_containers, stop_all_brief_containers,
    terminate_container, RunningCheck,
};
pub use workload::container_run_args;
