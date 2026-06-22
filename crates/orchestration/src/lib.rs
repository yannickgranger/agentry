//! The Orchestration seam (`RFC-unifying-iac` §4): the backend-agnostic port the
//! topology converges through — observe the running fleet, spawn and retire its
//! members. See `specs/concepts/orchestrator.md`.

use topology::{ActualTopology, Member};

/// Why an orchestrator intent could not be carried out — a rich failure, never a
/// bare bool. See `specs/concepts/orchestrator.md ## OrchestratorError`.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum OrchestratorError {
    /// The backend could not carry out the intent.
    #[error("orchestrator backend failed: {detail}")]
    Backend {
        /// What went wrong.
        detail: String,
    },
}

/// The backend-agnostic fleet seam (`RFC-unifying-iac` §4): observe the running
/// fleet, and issue spawn / retire intents — the deltas a reconcile diff produces
/// — over its members. Podman / Nomad / k8s are adapters; a different backend
/// consuming the same `Member` changes nothing here. Object-safe (held as
/// `&dyn Orchestrator`). See `specs/concepts/orchestrator.md ## Orchestrator`.
pub trait Orchestrator {
    /// Observe the running fleet.
    fn observe(&self) -> Result<ActualTopology, OrchestratorError>;
    /// Bring up `count` more instances of a member.
    fn spawn(&self, member: &Member, count: u32) -> Result<(), OrchestratorError>;
    /// Bring down `count` instances of a role.
    fn retire(&self, role: &str, count: u32) -> Result<(), OrchestratorError>;
}
