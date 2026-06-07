---
status: draft
code_landing_pr: null
council: ratified 2026-06-08 (RFC-officer-circle-and-reconciliation-loop, PR #1665)
rfc: docs/rfc/RFC-officer-circle-and-reconciliation-loop.md
---

# Reconciliation Loop

The bounded context that owns *the convergence of code toward spec*. The spec
namespace is the desired state; the code is the actual state; a coder is the
actuator. When an officer's spec edit opens a divergence, the loop's charge is
that a coder narrows it until the equivalence check is clean again.
Convergence is the equivalence check returning clean — at the concept level,
`graph-specs` (a top-level `pub` type ⟷ its `##` heading, two-way); at the
prose level, a behavior anchor or a test, since `graph-specs` is blind to
prose, fields, and non-trait methods.

**Distinct from**: the brief-FSM reconciler (`reconciler.md` draft, #1354) —
that context's desired state is a *brief's* next FSM transition, an
absence-telemetry safety engine over in-flight briefs; this context's desired
state is the *spec namespace*, and the two share no spec↔code machinery; slice
transmission (`slice_transmission.md`) — the loop is the trigger that wakes a
coder, the slice is the grain delivered.

## DesiredState

The spec namespace, taken as the declaration of what the code is to satisfy. A
spec edit is the only authorized way to move desired state; the loop carries
no opinion of its own beyond the equivalence between desired and actual.

## ConvergenceOracle

The heterogeneous check by which the loop knows a divergence is closed:
`graph-specs` concept-equivalence for top-level types and trait signatures, a
behavior anchor or test for the prose the gate cannot see. A divergence that
only `graph-specs` would catch and a divergence that only a behavior anchor
would catch are both in scope; the loop is converged only when both are clean.

## SpecCommitDetector

The seam by which the loop learns a spec edit landed. Its existence is
deferred to its own slice — the substrate today carries only a time-driven
tick, not an edit-driven event — so the detector's shape (a poll-and-delta
over two whole-namespace snapshots, or an event source) is left to the coder
reconciling the watcher slice against the tree, not pinned here (RFC C-3, §3.4;
RFC §9 backlog).
