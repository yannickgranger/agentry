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
