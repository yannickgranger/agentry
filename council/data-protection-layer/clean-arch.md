# Clean-architecture lens — RFC-data-protection-layer

**Verdict: RATIFY-WITH-REVISIONS** (no blocking concerns; revisions are implementation guidance)

## Dependency rule
No violations. L1 (infra-to-infra reconcile: reads `seed/`, writes registry keyspace; produces registry types, not lifecycle-FSM domain types), L2 (config/credential injection), L3 (ops) are all infra/composition. Domain never imports the protection layer.

## Port purity
Existing ports clean (`EventSource`, `StateProjector::write`, `TraceWriter::append`, `TraceReader::read_range` — no infra types in signatures). RFC adds no port methods. **Unowned seam confirmed:** registry.md:7 "persistence adapter" has no port trait — registry read/write goes direct-to-Redis via `redis_io` helpers. Pre-existing, not introduced by the RFC, but the RFC touches it.

## Composition-root impact (revision)
The L1 reconciler belongs in the **binary** (`orchestratord.rs`, spawned alongside the dreaming tasks in `main()`), NOT inside `daemon::run` and NOT inside `seed.rs` — `seed.rs` is shared with the `orchestrator seed` CLI; a timer loop there would couple the CLI path to a background task. Draft §2 "thin reconcile loop in existing composition" is underspecified — name the spawn site before brief dispatch.

## Coupling map
L1 touches only `seed.rs` + registry keys (independent — ships alone). L2 touches `spawner.rs` env-injection + a Redis ACL config change (coupled — ship together). L3 pure ops.

## OQ#2 — L2 placement: extend the spawner's env-injection path to pass a role-class-specific credential per container; composition/config concern, does not leak into any port. OQ#3 — reconcile authority: **daemon-side timer** (self-healing infra concern; a captain audit-pass would add an unnecessary outer-process dependency).

## Revisions
- §2/L1: name the spawn site = composition root alongside dreaming tasks, not `seed.rs`.
- §3: recommend EXTEND `registry.md` with a `## RegistryStore` port H2 formalizing the read/write contract, so the reconciler calls through a port rather than deepening the direct-to-Redis seam.
- OQ#4: L1 first; L2 not before L1; L3 independent.

## Round 2 (2026-06-03) — corrected RFC re-validation

**Verdict: RATIFY. OQ-R2: (a) DEFER. New revisions: none.**

Round-1 "name the spawn site" concern fully resolved. Verified against source:
`orchestratord.rs:195` is the `tracing::info!` spawn-log; `:196` is the
`spawn_routine_tick_scheduler(...)` call. The reconcile host is now correctly named as the
`orchestrator_runtime::routine_tick_scheduler` module (`run_routine_tick_scheduler`), NOT the
`seed.rs` library fn (which is shared with the `orchestrator seed` CLI — coupling it to a timer
loop was the round-1 violation).

Dependency direction clean: `routine_tick_scheduler` already imports
`orchestrator_infra::{Error, Result}` and calls `orchestrator_infra::redis_io::xadd_capped`;
adding a reconcile call to `orchestrator_infra::redis_io::register_team_strict` adds no new
crate-level edge. The reconciler's `seed/topologies/` read is an infra concern injected via the
daemon's `Config` (already present at spawn) or as a pre-loaded `Vec<TeamTopology>` — neither
opens an inner→outer violation. The function-ownership correction (infra `redis_io`, not
`seed.rs`) is clean.

Round-1 "optional `## RegistryStore` port" recommendation still stands as **optional, not
mandatory** — runtime→infra direct call is dependency-rule-permitted; the port would only
formalize the seam for isolated testing.

**OQ-R2 (a):** (b) landing `register_role_strict` in `redis_io.rs` is same-module/same-crate/
same-direction — no layer-story change. The objection to (b) is therefore not architectural; it
is RFC-minimalism: a "CREATE: none" RFC should not fold in a new function without reclassifying
the ledger entry (which round-2 §3/§5b now does, justifying the DEFER). The `fetch_*` fence
detects a missing role key at submit; the asymmetry is documented residual risk, not a silent
gap.
