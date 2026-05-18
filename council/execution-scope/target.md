# Council target — `execution`/`spawner` bounded-context scope review

> Convened post-#665 to validate whether `specs/concepts/execution.md`
> is the correct bounded-context owner for the substrate it currently
> describes, and to take a deeper view on what `execution`/`spawner`
> should fulfill going forward.
>
> Lens verdicts at `council/execution-scope/<lens>.md`. Synthesis at
> `council/execution-scope/synthesis.md`.

## §1 — The question

`specs/concepts/execution.md` (post-#665) currently owns 15 H2 concepts:

```
AgentStartup        — stdin bundle
BriefWorkspace      — per-brief filesystem scratch
TerminationDisposition — TearDown / Preserve verdict
WorkspaceEntry      — CLI triage record
GcTarget            — GC pass result
TeamContext         — per-role inbound message container
RoutedMessage       — inter-role message envelope
AgentHandle         — teardown-facing container reference
ContainerHandle     — dashboard-facing container reference
AgentOutcome        — post-run record (handle + verdict + outbox)
Spawner             — abstract trait
RunAgentCtx         — borrowed inputs to Spawner::run_agent
PodmanSpawner       — concrete podman adapter
Error               — runtime error type
Result              — runtime Result alias
```

The H1 prose calls this "the bounded context that owns *running work*".
Empirically, the 15 concepts cover at least three distinct concerns:

- **Container substrate** (8 concepts): `AgentStartup`, `Spawner`,
  `PodmanSpawner`, `RunAgentCtx`, `AgentHandle`, `ContainerHandle`,
  `AgentOutcome`, `TeamContext`+`RoutedMessage` (the messaging
  surface threaded through the spawner's stdin/stdout).
- **Filesystem lifecycle** (4 concepts): `BriefWorkspace`,
  `TerminationDisposition`, `WorkspaceEntry`, `GcTarget`. Allocation,
  bind-mount, teardown disposition, operator GC.
- **Crate housekeeping** (2 concepts): `Error`, `Result` — runtime-
  level error union + alias.
- **Messaging surface** (arguably split from substrate): `TeamContext`,
  `RoutedMessage`. These also have a cross-cutting concern with the
  team's `message_graph` (DAG execution model in `registry`).

**The question for the lenses:** is "Execution" the right bounded
context, or is it a crate-level grouping wearing a bounded-context
badge? If split, where do the seams go?

## §2 — Why this matters now

The recent #665 evolution (this PR's predecessor on this branch's
merge target) added an `#### Operational invariants` section with
seven substrate contracts. The invariants are explicitly about the
**container substrate** — naming, labels, kill semantics, network
membership, cleanup-FSM independence. None of them apply to
`BriefWorkspace` or `WorkspaceEntry` or `GcTarget` (those have their
own ambient invariants: worktree allocation, retention TTL, GC
predicates). Filesystem invariants do not yet exist in any spec.

If "Execution" stays one bounded context, the operational invariants
section will accumulate **two unrelated invariant clusters** — one
for containers, one for filesystem — under the same heading, with no
structural cue separating them. Future readers (humans and agent
sub-tools alike) will struggle to find the right cluster.

If "Execution" splits, each resulting spec has a coherent invariant
surface and the bounded-context boundary aligns with the DDD
expectation: one concept per spec.

The fence rules `#665` queues
(`arch-ban-inline-container-name`, `arch-ban-inline-brief-label`,
`arch-ban-podman-outside-spawner`) are container-substrate-scoped.
They have nothing to do with the filesystem invariants that would
eventually fence `BriefWorkspace` teardown, retention TTL, or GC
predicates. The fence corpus's per-rule prose will cite spec
sections; ambiguous spec ownership produces ambiguous citations.

## §3 — Three structural options

### Option A — Status quo (keep execution.md as-is)

- One spec; minimal churn.
- Invariant section accumulates clusters by topic (substrate vs.
  filesystem) without structural separation.
- Bounded-context name "Execution" remains overbroad.
- Cross-cutting concerns (messaging surface is shared between
  substrate and team-DAG-from-registry) stay tangled.

### Option B — Two-way split: spawner + workspace

- `specs/concepts/execution.md` retains: `Spawner`, `PodmanSpawner`,
  `RunAgentCtx`, `AgentStartup`, `AgentHandle`, `ContainerHandle`,
  `AgentOutcome`, `TeamContext`, `RoutedMessage`, `Error`, `Result`,
  the substrate operational invariants. Renamed to `spawner.md`?
  Or kept as `execution.md` but narrowed?
- New `specs/concepts/brief_workspace.md`: `BriefWorkspace`,
  `TerminationDisposition`, `WorkspaceEntry`, `GcTarget`, plus
  filesystem invariants (clone substrate, worktree allocation,
  retention TTL, GC predicates, teardown disposition rules).
- Cross-reference in both H1 prose: spawner consumes workspace via
  bind-mount; workspace teardown follows verdict-driven disposition
  from the spawner-owned `AgentOutcome.verdict`.

### Option C — Three-way split: spawner + workspace + messaging

- Option B plus a third spec for the messaging surface:
  `specs/concepts/messaging.md` (or extending `briefing.md` /
  `registry.md`): `TeamContext`, `RoutedMessage`, plus the
  message_graph DAG semantics currently described in `execution.md`
  and `registry.md`.
- Strongest DDD separation but biggest churn. May conflict with
  `registry.md`'s existing ownership of `team.message_graph`.

### Option D — Hybrid: only split out the filesystem; keep substrate
### + messaging together in execution.md (renamed `spawner.md` or
### staying as `execution.md` with narrowed scope)

- Substrate and messaging are tightly coupled at the trait boundary
  (Spawner reads `TeamContext`, writes `RoutedMessage` to outbox).
- Splitting them creates a downstream dependency cycle in spec
  citations.
- Filesystem is cleanly separable.

## §4 — What each lens should verify and recommend

### §4.1 — ddd-specialist
- Is "Execution" a single bounded context or three? Cite Eric Evans
  patterns (one-language-per-context, anti-anemic-domain, etc.).
- Where do the natural seams fall? Filesystem vs. container is one
  candidate; messaging vs. substrate is another.
- Are there homonyms or shared terms that complicate the split?
  (e.g., "container" appears in `AgentHandle.container_name`,
  `ContainerHandle.container_name` — same concept, different
  consumer; `Brief` appears across briefing/execution; etc.)
- Recommended option (A/B/C/D) with rationale.
- If split: propose canonical names for resulting specs.

### §4.2 — clean-arch
- Is `Spawner` a port? `PodmanSpawner` an adapter? What hexagonal
  layering does `BriefWorkspace` belong to (substrate? port? entity?)?
- Dependency direction: does anything in the proposed split create a
  cycle?
- Composition root: does the daemon's `main` change shape if the
  spec splits? (Implementation stays put; only the doctrine moves.)
- Verify: would a clean-arch reading of `crates/orchestrator-runtime/`
  agree that "Execution" is one layer or several?
- Recommended option with rationale.

### §4.3 — rust-systems
- Crate granularity: all 15 concepts live in `orchestrator-runtime`.
  Does splitting the spec require splitting the crate?
  (Probably not — spec scope and crate scope are orthogonal — but
  verify.)
- Pub surface: would any of the splits make a private item need
  to become pub, or vice versa?
- Module structure inside `orchestrator-runtime`: is the current
  module layout (`spawner.rs`, `workspace.rs`, `daemon.rs`, ...)
  consistent with one or another spec split?
- Feature flags / cfg gates: any concerns?
- Recommended option with rationale.

### §4.4 — solid-architect
- SRP for "Execution": does the bounded context have one reason to
  change, or many? (Substrate changes vs. filesystem changes vs.
  messaging changes are clearly independent change drivers today.)
- CRP / CCP / SDP / SAP: how do the splits affect component-level
  cohesion + dependency direction?
- ISP for the `Spawner` trait: one method (`run_agent`) bundled with
  context plumbing — could it be more granular? If so, does that
  argue for a different spec shape?
- Main-sequence distance: which option keeps the bounded contexts
  closest to the main sequence (zero-instability + max-abstraction
  or full-instability + zero-abstraction)?
- Recommended option with rationale.

## §5 — Lens verdict shape

Each lens MUST produce `council/execution-scope/<lens>.md` via Bash
heredoc with three sections:

### §1 archaeology
Lens-specific read of `specs/concepts/execution.md` (post-#665) plus
relevant code references. File:line cites required.

### §2 recommendation
One of A / B / C / D from §3 above, plus rationale grounded in the
lens's primary focus. The lens MUST propose canonical spec name(s)
if a split is recommended.

### §3 contested non-negotiables
Rules the lens insists on. Mark **CONTESTED** any rule the lens
suspects another lens would disagree with. ≥3 contested across
lenses → second round.

## §6 — Lens framing rules

- Lenses MUST NOT read each other's verdicts during their run
  (parallel isolation).
- Each lens writes its verdict via `cat << 'EOF' > council/execution-scope/<lens>.md`
  (Bash heredoc) since the read-only lens subagent types lack the
  Write tool.
- Working directory is the worktree root
  `/var/mnt/workspaces/agentry/.claude/worktrees/council-execution`.

## §7 — Lens roster

Four lenses, minimum quorum:

- **ddd-specialist** — bounded-context integrity, ubiquitous language.
- **clean-arch** — hexagonal layering, dependency direction, port
  purity, composition root.
- **rust-systems** — crate granularity, pub surface, module
  structure, feature flags.
- **solid-architect** — SRP / CRP / CCP / SDP / SAP, main-sequence
  distance, ISP for the Spawner trait.

C7/C8 (financial-precision, pipeline-stage cross) do NOT fire. No
business-domain / quant-trader / llm-behavior lenses required.

## §8 — Out of scope for this council

- Choosing the H1 names of any new specs (synthesis picks per DDD's
  ubiquitous-language priority).
- Code-side refactor (any spec split is doctrine-only; no source
  changes in the resulting PR).
- Fence-rule landings — the three `arch-ban-*` rules queued in
  execution.md's `#### Fence-rule roadmap` are scope for future PRs
  regardless of this council's verdict.
