# Lens verdict — ddd-specialist (reconciler)

> Condensed by council lead; full verdict in the council session record.

## §1 — Archaeology

- `brief_state_stream.md` owns the durable state substrate behind the
  FSM: `INV-derived-projection` (`:108`) and
  `INV-reaper-direct-terminal-write` (`:151-169`). The latter already
  codifies "the poll-driven sweep writes terminal `:state` directly
  through `StateProjector`, reconciled by `TERMINAL_GUARD`."
- `monitoring.md` owns *observation* of the running fleet (Watchdog,
  agent index, dashboards) + the connection-ownership invariant
  (`:135`). It documents the reaper's three passes (`:120-145`).
- Three things touch `:state`: reaper (poll, terminal-only), reconciler
  (poll + push, all transitions), projector (push, all transitions) —
  the homonym to adjudicate.
- `registry.md ## NodeClass` (`:191`) / `## NodeId` (`:201`) — the
  partition key + evidence-multiset key.

## §2 — Proposed contribution

- **Context placement: EXTEND `brief_state_stream`.** The reconciler is
  a *sibling concept doc within that context*, not a new context and not
  `monitoring`. It extends `INV-derived-projection` +
  `INV-reaper-direct-terminal-write`. Authored as a separate file only
  because `/pre-council` does not overwrite the existing
  `brief_state_stream.md`; H1 prose must state the membership so the
  file boundary is not read as a context boundary.
- **Homonym resolution:** reaper ⊆ reconciler. The reaper is NOT a
  distinct concept — it is the reconciler's terminal-axis sweep. Narrow
  the `reaper` alias accordingly (HTML-comment aliases). projector stays
  distinct (push fast-path, not the absence-net).
- **Context Mapping:** conformist (upstream monitoring → connection
  ownership); published_language (upstream registry → NodeClass/NodeId,
  read-only).

## §3 — Non-negotiables

- The reconciler MUST declare its `brief_state_stream` context
  membership in H1 prose. (CONTESTED — clean-arch may prefer
  `monitoring`; resolved convergent: it owns *repair* of the substrate,
  not *observation*.)
- `reaper` is narrowed to an alias, not kept as a parallel concept.
- NodeClass partitioning is a SEAM in v1, deferred to #495-beta.
