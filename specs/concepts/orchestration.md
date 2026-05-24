# Orchestration

The bounded context that owns *brief sequencing across the running
fleet*. Where `brief_lifecycle` specifies the pure per-brief FSM and
`brief_state_stream` specifies the durable substrate behind one brief's
state, `orchestration` specifies what happens **between** briefs: how
the daemon reads `agentry:briefs` via `XREAD`, runs the intake gate
chain, acquires per-project permits, dispatches via `tokio::spawn`,
and composes meta-verdicts on terminal landing.

The daemon is the single ingress: it owns the read cursor on
`agentry:briefs`, the intake validation chain, the project-permit
allocator, the spawn loop, and the dispatch-on-landing reducer. Every
other component (the captain CLI, the dashboard, the dreaming
listener) consumes the daemon's effects through Redis streams; none of
them mints a brief or runs the intake chain.

`bin/captain.rs::main` is **NOT** a `BriefSequencer`; it is a CLI
sub-command sequencer pending its own spec (issue #1033). The captain
CLI's `main` reads sub-commands from argv (`dispatch`, `ground`,
`freshness`, `new-brief`, etc.) and routes each to its handler. That
loop has the same shape (read input, route, observe), but the inputs,
the routing semantics, and the failure modes are CLI-command-specific
and do not belong in this bounded context.

The H2 concepts that back `orchestration` — `BriefSequencer`,
`BriefExecutionDriver`, `DispatchOnLanding`, `IntakeValidation` —
land WITH their backing code in RFC v4 steps 5-8, not in this
scaffold. The H1 prose declares the bounded context boundary; the H2s
land in the same PR as the pub items they describe so graph-specs
equivalence is satisfied at every merge.

## DaemonAdapters

The bundle of pre-constructed infra adapters that the composition root
(`bin/orchestratord.rs`) hands to `daemon::run` and `daemon::boot`.
Carries the signing and verifying keys, the `Executor` adapter (today
`LocalPodmanExecutor`), and the reaper inventory + sink adapters.

The bundle is the structural enforcement of one half of the cleavage:
the daemon library never constructs concrete infra adapters and never
loads keys from the filesystem; both are responsibilities of the
composition root. `daemon::run` and `daemon::boot` consume this bundle
once at boot and destructure it; the bundle has no lifetime past boot.

Field shapes (RFC v4 step 3 trait-generification):

- `executor: Arc<dyn Executor + Send + Sync + 'static>` — `Arc`
  because the executor fans out per-brief (each `DispatchContext`
  holds an `Arc::clone()`).
- `reaper_inventory: Box<dyn BriefInventory + Send + Sync + 'static>` —
  `Box<dyn>` because moved exactly once into the
  `tokio::spawn(reaper_ports::run)` closure at boot.
- `reaper_sink: Box<dyn ReaperSink + Send + Sync + 'static>` — same
  pattern as reaper_inventory.
- `signing_key`, `verifying_key`: `Arc` — fan out to per-brief
  permits and the executor.

Trait-objects (not concrete types) is the load-bearing shape: it lets
`tests/daemon_test.rs` (and future doubles) substitute fake impls
without touching the production wiring. The lib never names a
concrete adapter type; the binary instantiates and boxes/arcs them
into the bundle. The forwarding `impl BriefInventory for Box<dyn
BriefInventory + Send + Sync>` (and same for `ReaperSink`) in
`reaper_ports.rs` is the glue that lets `Box<dyn>` satisfy
`reaper_ports::run`'s `I: BriefInventory + 'static` bound.
