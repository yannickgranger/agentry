//! The reconcile vertical (`RFC-unifying-iac` §5): the central verb — converge a
//! declared topology against a backend by observing the running fleet, diffing it,
//! and issuing the spawn / retire intents. Composes the Topology core and the
//! Orchestrator seam. See `specs/concepts/reconcile.md`.

use orchestration::{Orchestrator, OrchestratorError};
use topology::{DeclaredTopology, TopologyDiff};

/// What one convergence pass did: the diff it computed from the observed fleet and
/// applied as intents. Converged when the diff is converged. See
/// `specs/concepts/reconcile.md ## ReconcileReport`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReconcileReport {
    /// The diff computed against the observed fleet and applied as spawn / retire
    /// intents.
    pub diff: TopologyDiff,
}

/// The reconcile vertical (`RFC-unifying-iac` §5): converges a declared topology
/// against an orchestrator backend. Distinct from the brief-FSM `Reconciler`
/// (`specs/concepts/reconciler.md`). See
/// `specs/concepts/reconcile.md ## TopologyReconciler`.
pub struct TopologyReconciler<'a> {
    orchestrator: &'a dyn Orchestrator,
}

impl<'a> TopologyReconciler<'a> {
    /// Bind the vertical to an orchestrator backend.
    #[must_use]
    pub fn new(orchestrator: &'a dyn Orchestrator) -> Self {
        Self { orchestrator }
    }

    /// One convergence pass: observe the running fleet, diff it against the
    /// declared topology, and issue the spawn / retire intents the diff calls for.
    pub fn converge(
        &self,
        declared: &DeclaredTopology,
    ) -> Result<ReconcileReport, OrchestratorError> {
        let actual = self.orchestrator.observe()?;
        let diff = declared.reconcile(&actual);

        for shortfall in &diff.to_spawn {
            if let Some(member) = declared
                .members
                .iter()
                .find(|member| member.role == shortfall.role)
            {
                self.orchestrator.spawn(member, shortfall.count)?;
            }
        }
        for excess in &diff.to_retire {
            self.orchestrator.retire(&excess.role, excess.count)?;
        }

        Ok(ReconcileReport { diff })
    }
}
