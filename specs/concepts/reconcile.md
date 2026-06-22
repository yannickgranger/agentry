# Reconcile

The Reconcile vertical (`RFC-unifying-iac` §5): the central verb that converges a
declared topology against a backend. It composes the Topology core (the diff) and
the Orchestrator seam (observe + intents): observe the running fleet, diff it
against the declared topology, then issue the spawn and retire intents the diff
calls for. Bootstrap, spawn-a-brief, and scale are all modes of this one verb.

Distinct from the brief-FSM `Reconciler` (`specs/concepts/reconciler.md`) — that
reconciles brief state; this converges the running fleet to the declared topology.

## TopologyReconciler

The reconcile vertical bound to an orchestrator backend. A convergence pass
observes the running fleet, diffs it against the declared topology, and issues the
spawn / retire intents — backend-agnostic, since it speaks only the orchestrator
port. Idempotent: a converged fleet issues no intents.

## ReconcileReport

What one convergence pass did: the diff it computed from the observed fleet and
applied as intents. Converged when the diff is converged — nothing was spawned or
retired.
