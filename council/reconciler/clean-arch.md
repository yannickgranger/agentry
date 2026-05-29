# Lens verdict — clean-arch (reconciler)

> Condensed by council lead; full verdict in the council session record.

## §1 — Archaeology

- `reaper_redis.rs::kill_containers` (`:360`) shells `podman ps` /
  `podman kill` via raw `tokio::process::Command` — an infra leak inside
  what should be a domain-facing poll loop.
- `reaper_redis.rs::terminate_orphan` (`:436-485`) already writes
  *through* a per-call `RedisStateProjector` (NOT a raw SET) — the
  dependency rule is already honored for the terminal path.
- Two raw-SET bypassers violate the dependency rule:
  `daemon_resume::mark_failed` (raw `conn.set` `:361`, writer 5) and
  `intake_validation::emit_intake_reject` (raw `conn.set` `:732`,
  writer 6).
- `#722/#723` executor port is the container-backend seam (spawn/kill
  *effect*) — a different seam from a liveness *read*.

## §2 — Proposed contribution

- **`SubstrateProbe` read-port.** `async fn container_alive(&self,
  brief_id: &BriefId) -> Result<bool, ProbeError>`. Zero infra types in
  the signature; podman-ps adapter. The read/detection complement to the
  kill effect — distinct contract from the executor port, same backend.
  Keeps the daemon infra-agnostic.
- **Writers 5 & 6 migrate through `StateProjector`.** No `:state` write
  may bypass the port; otherwise CAS + `TERMINAL_GUARD` cannot cover
  them. Dependency rule: the domain depends on the port, never on raw
  Redis.
- **Version-0 bootstrap bypass** so the migration is not a flag-day
  cutover (records predating the `version` field deserialize to 0 and
  skip CAS until writers migrate).

## §3 — Non-negotiables

- The substrate probe MUST be its own port; folding it into the executor
  port blurs read-detection with kill-effect. (CONTESTED — solid may
  argue ISP differently; resolved convergent: both want a separate
  port.)
- No infra types (`std::process`, `podman` strings) in any reconciler
  port signature.
- All `:state` writers route through `StateProjector` — no exceptions
  after the migration window closes.
