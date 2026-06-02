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
