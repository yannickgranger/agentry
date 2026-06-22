# Topology

The Topology bounded context (`RFC-unifying-iac` §4): the declared fleet, as data —
the core the reconcile mechanism converges toward. It owns the member model: what a
member is and how its instances are kept.

## Member

A declared member of the fleet: a role kept at a headcount under a lifecycle. The
unit the topology declares; the reconcile mechanism converges the running fleet
toward the declared set of members. Plain declared data, not behaviour.

## MemberLifecycle

How a member's instances are kept — a hint on the one reconcile mechanism
(`RFC-unifying-iac` §16), not a process. A service member runs long and is kept
alive; a per-brief member runs once and is not re-dispatched; a context-bounded
member re-dispatches a context-carrying successor when an instance exits.
Transitions of the declaration are the control plane's, outside this context.

## DeclaredTopology

The declared fleet: the set of members the reconcile mechanism converges toward.
Plain declared data — the intent the reconcile diff is computed against.

## ActualTopology

The observed fleet: the running count of each role, as an orchestrator reports it.
The reconcile diff is the declared fleet measured against this.

## RoleCount

A role paired with a count of its instances — both the observed running count of a
role and the per-role delta a reconcile diff carries.

## TopologyDiff

The reconcile verdict: the per-role deltas that converge the observed fleet to the
declared one — roles short of their declared headcount to spawn, and roles over it
(or undeclared) to retire. Converged when both are empty; the diff is a pure
function of the declared and observed fleets, with no I/O.
