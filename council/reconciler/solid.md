# Lens verdict — solid (reconciler)

> Condensed by council lead; full verdict in the council session record.

## §1 — Archaeology

- The reaper already splits read (`BriefInventory`,
  `reaper_ports.rs:116-180`) from write (`ReaperSink`, `:186-246`) — an
  existing ISP-clean port split to preserve and widen.
- Three pure detectors (`is_orphan` `:67`, `is_trace_orphan` `:89`,
  `is_no_state_orphan` `:107`) + `process_record` (`:402`) cascade,
  short-circuiting on first reap — the OCP surface to generalize.
- `kill_containers` open-codes the substrate probe — a concern mixed
  into the sink (ISP violation).

## §2 — Proposed contribution

- **Closed `ReconcileAxis` enum** (`WallClock | StaleTrace | NoState |
  FsmAdvancement`), NOT an open `Box<dyn ReconcileStrategy>` registry.
  OCP-clean: a new axis is a new variant behind an exhaustive match, not
  a god-object of `if`-cascades; adding an axis forces every arm to be
  revisited (compiler-driven completeness).
- **`expected_version` NON-optional** (`u64`, not `Option<u64>`) on the
  new `advance_state` sink method, so CAS is visible at the type level
  and cannot be silently forgotten. `0` carries the migration-window
  bypass meaning.
- **Read / write / probe ports stay separate** (ISP): `SubstrateProbe`
  (read), `ReconcilerSink` (write), inventory (read) — no fat port.
- `ReconcilerSink` *widens* `ReaperSink` (keeps `terminate_orphan`, adds
  `advance_state`) — an OCP extension, not a rewrite.

## §3 — Non-negotiables

- The axis model MUST be a closed enum, not an open strategy registry.
  (CONTESTED — rust-systems might prefer trait objects for extensibility;
  resolved convergent: closed-match doctrine wins.)
- `expected_version` MUST be non-optional. (CONTESTED — an `Option`
  reads as ergonomic; resolved convergent: type-level CAS visibility is
  the priority.)
- Widening `ReaperSink` to `ReconcilerSink` must not collapse the
  read/write/probe split into one fat port.
