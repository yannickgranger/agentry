# Lens verdict — rust-systems (reconciler)

> Condensed by council lead; full verdict in the council session record.

## §1 — Archaeology

- `LUA_PROJECTOR_WRITE` (`lifecycle_redis.rs:175-194`) already carries
  `TERMINAL_GUARD` (`:176-189`) — monotonic terminal protection only,
  NOT per-version concurrency. `RedisStateProjector::write`
  (`:210-280`) maps the Lua error reply into
  `StateProjectorError::TerminalGuardRejected`.
- `LUA_DOL_EMIT_ATOMIC` (`:502-509`) — precedent for a second atomic
  guard composed in one EVAL (`SET NX EX` + `XADD`).
- `fleet_idle_tracker::claim_emission_window` (`:158-183`) — the
  `SET NX EX` claim seed returning `ClaimOutcome`.
- `grep` confirms `STATE_VERSION_GUARD` / `version: u64` / `StateVersion`
  are net-new across `crates/` + `specs/`.
- The reaper's `run` (`reaper_ports.rs:313`) is one long-lived task; the
  reconciler mirrors that lifetime.

## §2 — Proposed contribution

- **`StateVersion` = `u64`, `#[serde(default)]`** on `BriefStateRecord`,
  incremented per projector-write success; version 0 = unversioned
  bootstrap.
- **`StateVersionGuard`** composes with `TERMINAL_GUARD` in one
  `EVALSHA`; rejects `existing_version != expected_version` when
  `expected_version != 0`; surfaces
  `StateProjectorError::VersionGuardRejected`.
- **CAS now, single-writer claim deferred.** CAS is the load-bearing
  fence for one daemon; the `SET NX EX` claim is a multi-Captain-partition
  belt-and-suspenders deferred to #495-beta. They compose, not exclusive.
- **`ReconcilerTask`** = one long-lived tokio `run` with a dedicated
  `ConnectionManager` (monitoring.md:135).

## §3 — Non-negotiables

- CAS and `TERMINAL_GUARD` are DISTINCT fences that compose in one
  EVALSHA — CAS does not replace the terminal guard. (CONTESTED — solid
  framed it as one fence; resolved convergent: two composing guards.)
- `version` is brief-local `u64`, never sourced from a global ledger
  sequence (no B8 coupling). (CONTESTED — business-domain raised the B8
  question; resolved convergent: local, decoupled.)
- `#[serde(default)]` is mandatory so pre-existing records bootstrap to
  version 0 without a flag-day.
