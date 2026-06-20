//! Executor — the backend-neutral PORT for running one role (RFC #722 R2/R4).
//!
//! Relocated to the shared kernel from `orchestrator-runtime`
//! (RFC-provisioning §3.5 / §11 P-Executor) so the provisioning engine can
//! hold a `Box<dyn Executor>` without depending on the runtime crate. The data
//! types crossing this port (`RoleSpec`, `RunHandle`, `RunOutcome`,
//! `RunSignal`, `RunningCheck`) and the live `Event` stream live here. The
//! adapter that implements it homes in the `execution-podman` crate
//! (RFC-orchestration-substrate §10 — the Execution context's one adapter,
//! below this port); the composition root selects it from
//! `provisioning.md ## SubstrateClass` and holds it as `Arc<dyn Executor>`.
//!
//! Spec: `specs/concepts/spawner.md ## Executor`, `## ExecutorError`,
//! `## RunningCheck`.

use async_trait::async_trait;
use thiserror::Error;

/// The raw, backend-neutral signals of one "is this container in the running
/// set?" probe — the observation the daemon CLASSIFIES into a liveness verdict,
/// returned across the port by [`Executor::observe`]. A value object of the
/// Executor port (kernel-OWNED so the port can return it without importing an
/// adapter); the execution adapter PRODUCES it from its `podman ps` read, it
/// does not own the type. `spawned` is whether the probe process launched at
/// all; `exit_success` whether it exited cleanly (authoritative only when
/// `spawned`); `listed` whether the running set named the container.
///
/// NOT a classified verdict: the daemon keeps the fail-safe POLICY — the reaper
/// fails CLOSED (`ContainerLiveness::from_ps_probe`, #1559 — a spawn error or
/// non-zero exit is `Uncertain`, never `Gone`), the boot reattach scan fails
/// open-to-dead. Two consumers with opposite fail-safe directions must not
/// share one classified verdict, so this carries the raw three signals.
///
/// Spec: `specs/concepts/spawner.md ## RunningCheck`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunningCheck {
    /// The probe process launched (vs. a `Command` spawn error).
    pub spawned: bool,
    /// The probe exited cleanly (status success) — authoritative only when `spawned`.
    pub exit_success: bool,
    /// The running set named the container.
    pub listed: bool,
}

/// The backend-neutral live event stream for a run: a pinned, boxed, `Send`
/// stream of [`Event`](crate::Event)s returned by [`Executor::events`].
pub type EventStream = std::pin::Pin<Box<dyn futures::Stream<Item = crate::Event> + Send>>;

/// The error surface of the [`Executor`] port — one variant per fallible
/// method, each carrying a `String` detail. Infra-free by construction: the
/// port lives in this kernel crate, which cannot depend on `orchestrator-infra`
/// (the dependency runs the other way), so the port's error cannot be the infra
/// error type. Adapters map their backend failures into the matching variant;
/// `orchestrator-infra` bridges this into its own `Error` via `From`, so the
/// runtime driver still propagates a port failure with `?` — the relocation is
/// behaviour-neutral.
#[derive(Debug, Error)]
pub enum ExecutorError {
    /// `dispatch` failed to launch the run.
    #[error("dispatch failed: {detail}")]
    Dispatch { detail: String },
    /// `signal` failed to deliver the out-of-band signal.
    #[error("signal failed: {detail}")]
    Signal { detail: String },
    /// `await_outcome` failed to resolve the run's terminal outcome.
    #[error("await_outcome failed: {detail}")]
    AwaitOutcome { detail: String },
}

/// The executor PORT: a backend that runs one role from domain-intent dispatch
/// through to its terminal outcome.
#[async_trait]
pub trait Executor: Send + Sync {
    /// Launch the run for `spec` and yield its reattach
    /// [`RunHandle`](crate::RunHandle).
    ///
    /// `role` is the pre-resolved [`AgentRole`](crate::AgentRole) record the
    /// composition root already fetched (RFC-declarative-workloads §6/§16): the
    /// adapter consumes it instead of re-reading the role from its backend, so
    /// resolution happens once at the composition root and the engine never
    /// fetches its own inputs. Passed ALONGSIDE the image-free `spec` — never
    /// folded into it — so `RoleSpec` stays image-free (R4); `AgentRole` carries
    /// the image and lives in this same kernel crate, so the parameter adds no
    /// crate coupling.
    async fn dispatch(
        &self,
        spec: crate::RoleSpec,
        role: &crate::AgentRole,
    ) -> Result<crate::RunHandle, ExecutorError>;

    /// Return the run's live event stream (synchronous — hands back the
    /// stream, not an awaited result).
    fn events(&self, handle: &crate::RunHandle) -> EventStream;

    /// Deliver an out-of-band [`RunSignal`](crate::RunSignal) to the run.
    async fn signal(
        &self,
        handle: &crate::RunHandle,
        sig: crate::RunSignal,
    ) -> Result<(), ExecutorError>;

    /// Await and yield the run's terminal [`RunOutcome`](crate::RunOutcome).
    async fn await_outcome(
        &self,
        handle: &crate::RunHandle,
    ) -> Result<crate::RunOutcome, ExecutorError>;

    /// Return the raw running-set observation for the run — the [`RunningCheck`]
    /// signals, NOT a classified verdict. Infallible: a probe-spawn failure is
    /// encoded as `spawned: false`, so the daemon keeps the fail-safe POLICY
    /// (#1559) instead of the port collapsing it into one direction. The port
    /// form of the execution adapter's `check_container_running` — the per-brief
    /// operational liveness read (RFC-orchestration-substrate §10 R9), keyed by
    /// the brief-scoped `RunHandle`.
    async fn observe(&self, handle: &crate::RunHandle) -> RunningCheck;

    /// Enumerate the running set as reattach [`RunHandle`](crate::RunHandle)s,
    /// scoped by `scope`: `Some(brief)` lists that one brief's member
    /// container(s), `None` lists every brief's (the operator `abort --all`
    /// sweep). The handles are reconstructed from the containers' own
    /// `agentry.brief` / `agentry.agent` labels, so the set is complete even for
    /// daemon-untracked containers (`INV-spawner-cleanup-independent-of-fsm`).
    /// Best-effort and infallible — a failed enumeration logs in the adapter and
    /// yields an empty set. The per-brief operational enumerate
    /// (RFC-orchestration-substrate §10 R9); the reaper's per-brief reap and the
    /// operator abort-all `list_runs` then `signal` each handle.
    async fn list_runs(&self, scope: Option<&crate::BriefId>) -> Vec<crate::RunHandle>;
}
