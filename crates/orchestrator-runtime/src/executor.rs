//! Executor — the backend-neutral PORT for running one role (RFC #722 R2/R4).
//!
//! An async trait over a backend that dispatches a `RoleSpec`, streams its live
//! events, signals it, and collects its terminal `RunOutcome`. The data types
//! crossing this port (`RoleSpec`, `RunHandle`, `RunOutcome`, `RunSignal`) live
//! in `orchestrator-types`; this module owns only the async trait + event-stream
//! alias.

pub mod localpodman;
pub use localpodman::LocalPodmanExecutor;

/// The backend-neutral live event stream for a run.
pub type EventStream =
    std::pin::Pin<Box<dyn futures::Stream<Item = orchestrator_types::Event> + Send>>;

/// The executor PORT: a backend that runs one role from domain-intent dispatch
/// through to its terminal outcome. The `LocalPodmanExecutor` adapter that
/// implements it — a refactor of `PodmanSpawner` — lands in slice B2; this brief
/// lands the port surface only, with no implementor.
#[async_trait::async_trait]
pub trait Executor: Send + Sync {
    async fn dispatch(
        &self,
        spec: orchestrator_types::RoleSpec,
    ) -> orchestrator_infra::Result<orchestrator_types::RunHandle>;

    fn events(&self, handle: &orchestrator_types::RunHandle) -> EventStream;

    async fn signal(
        &self,
        handle: &orchestrator_types::RunHandle,
        sig: orchestrator_types::RunSignal,
    ) -> orchestrator_infra::Result<()>;

    async fn await_outcome(
        &self,
        handle: &orchestrator_types::RunHandle,
    ) -> orchestrator_infra::Result<orchestrator_types::RunOutcome>;
}
