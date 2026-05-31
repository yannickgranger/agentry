# Lens verdict — business-domain (reconciler)

> Condensed by council lead; full verdict in the council session record.
> Lens: agentry fleet doctrine — Commandant / officer / runner /
> fleet-safety, "runner holds primitives, not composition."

## §1 — Archaeology

- The scar (`target.md` §1): a frozen brief holds a project-semaphore
  permit; the held permit cascades to intake stall (#1298) because new
  briefs cannot mint. Permit release is gated on terminal transition.
- intake-reject #625 relies on a terminal-accounting contract — every
  brief reaches exactly one terminal state, which the permit-release +
  accounting cascade depends on.
- The B8 amendment ledger is preview-v3 (not committed) — a forward
  composability question, not an alpha dependency.
- `registry.md ## NodeClass` is read-only in alpha (#494); #495-beta
  wires per-node reattach — the multi-Captain partition territory.

## §2 — Proposed contribution

- **Idempotent republish is the make-or-break fleet-safety property.**
  The reconciler writes to *live* briefs; a non-idempotent re-run
  corrupts a still-executing brief. Idempotency = CAS + `TERMINAL_GUARD`
  + SETNX-gated verdict emit.
- **No escape from terminal accounting.** An `Advanced` (non-terminal)
  write MUST NOT let a brief dodge the single-terminal-outcome contract
  intake-reject #625 relies on — else the intake-stall scar re-opens
  from the other side.
- **Permit is a phantom.** The per-project semaphore permit is an
  implementation detail of brief admission, NOT a reconciler concept.
  The reconciler drives the brief terminal so the permit releases
  through the existing gate; it does not own/model/mint it. No
  `## Permit` heading.
- **NodeClass partitioning** deferred to #495-beta with only a seam
  (`Skipped { not-my-node-class }`); the reconciler is a primitive, not
  a composer — it does not orchestrate multi-Captain partition policy.

## §3 — Non-negotiables

- Idempotent republish is mandatory — a non-idempotent reconciler is a
  fleet hazard, not a fix. (CONTESTED — others may treat it as an impl
  detail; resolved convergent: it is a load-bearing invariant.)
- No reconciler write may sever a brief's terminal-accounting obligation.
- No `## Permit` spec heading; the permit stays an admission impl detail.
- B8 ledger is forward-only; `version` stays brief-local (no ledger
  coupling) until B8 actually lands.
