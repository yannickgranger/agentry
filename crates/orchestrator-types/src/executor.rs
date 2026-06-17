//! Executor — the backend-neutral PORT for running one role (RFC #722 R2/R4).
//!
//! Relocated to the shared kernel from `orchestrator-runtime`
//! (RFC-provisioning §3.5 / §11 P-Executor) so the provisioning engine can
//! hold a `Box<dyn Executor>` without depending on the runtime crate. The data
//! types crossing this port (`RoleSpec`, `RunHandle`, `RunOutcome`,
//! `RunSignal`) and the live `Event` stream already live here. The
//! `LocalPodmanExecutor` adapter that implements it stays in
//! `orchestrator-runtime` (it moves to `provisioning-podman` in Phase 2).
//!
//! Spec: `specs/concepts/spawner.md ## Executor` and `## ExecutorError`.

use async_trait::async_trait;
use thiserror::Error;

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
}
