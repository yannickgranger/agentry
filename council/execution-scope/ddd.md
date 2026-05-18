# DDD lens verdict — `execution.md` bounded-context scope review

## §1 Archaeology

### Is "Execution" a single bounded context?

Evans's test for a bounded context is linguistic: within the context,
every term in the ubiquitous language has exactly one meaning, and that
meaning is stable across the whole model. The context has a single
team of domain experts who share that language. Where two sub-teams
use the same word differently, or where two coherent change-drivers
exist independently, you have two contexts — not one.

Applying this test to the 15 concepts in `specs/concepts/execution.md`
(post-#665) reveals **three linguistically distinct sub-vocabularies**:

**Sub-vocabulary 1 — container substrate**

Words in this group: container, spawn, image, label, network, agent_id,
kill, probe, teardown. The domain expert here is a platform engineer
who reasons about podman lifecycle. Terms: `Spawner`, `PodmanSpawner`,
`RunAgentCtx`, `AgentHandle`, `ContainerHandle`, `AgentOutcome`.

Key evidence: `execution.md:158-247` (the "Operational invariants"
section) uses **exclusively** container-substrate language —
`agentry-{agent_id}`, `agentry.brief={brief_id}`, `podman run`,
`agentry-net`, `podman kill`. None of these invariants apply to
filesystem concepts. The invariant cluster is coherent and self-contained
within the container substrate sub-vocabulary.

Code anchor: `crates/orchestrator-runtime/src/spawner.rs:101-124`
defines `Spawner` trait and `PodmanSpawner`. The `container_name`
helper at line 121 is the canonical name-construction function —
private today, the spec itself notes it leaks at
`cli_abort.rs:195`, `daemon_resume.rs:363`, `watchdog.rs:454`.

**Sub-vocabulary 2 — filesystem lifecycle**

Words in this group: workspace, worktree, bare clone, host path, GC,
retention, disposition. The domain expert here is a systems operator
who manages disk resources. Terms: `BriefWorkspace`, `TerminationDisposition`,
`WorkspaceEntry`, `GcTarget`.

Key evidence: `execution.md:20-58` (the filesystem concepts) have zero
intersection with container vocabulary. `BriefWorkspace.host_path` is
a `PathBuf` (line 71 in `workspace.rs`). `TerminationDisposition`
(line 89 in `workspace.rs`) is a pure two-state enum over verdict
strings — it never mentions containers. `WorkspaceEntry` and `GcTarget`
are operator-facing CLI records; the spec explicitly says "the runtime
daemon does not consume it" (`execution.md:43`).

The workspace's relationship to the spawner is one of **composition**:
the spawner receives an `Option<&BriefWorkspace>` in `RunAgentCtx`
(spawner.rs:86) and calls `.host_path.display()` to build a bind-mount
argument. This is a customer relationship, not shared vocabulary. The
workspace does not need to know what a container is; the spawner does
not need to know what a GcTarget is.

Code anchor: `crates/orchestrator-runtime/src/workspace.rs:68-93`
defines `BriefWorkspace` and `TerminationDisposition`. These types
are entirely self-contained; they import only `BriefId` from
`orchestrator-types` — nothing from the spawner module.

**Sub-vocabulary 3 — inter-role messaging surface**

Words in this group: message, route, inbound, outbox, team context,
upstream, downstream. Terms: `TeamContext`, `RoutedMessage`.

Key evidence: `execution.md:64-87` (the messaging concepts). The
`RoutedMessage` H2 section explicitly describes the execution DAG
semantics ("The team's `message_graph` defines both message routing
AND the execution DAG") — but `message_graph` is **owned by
`registry.md`** as a field of `TeamTopology`
(`registry.md:MessageEdge`, `registry.md:TeamTopology`). The
`execution.md` prose on `RoutedMessage` is DESCRIBING the registry's
DAG semantics, not owning them. `TeamContext` and `RoutedMessage` are
delivery vehicles — envelopes that carry `registry`-authored routing
decisions at dispatch time.

Code anchor: `spawner.rs:38-56` — `AgentStartup`, `TeamContext`, and
`RoutedMessage` are defined here precisely because the spawner is the
point of delivery. Their identity is messaging vocabulary (from, to,
payload, at) but their ownership by the spawner module creates a
shared-kernel tension with registry's `message_graph` concept.

### Where do the natural seams fall?

**Seam 1: filesystem vs. container (clearest seam)**

`BriefWorkspace`, `TerminationDisposition`, `WorkspaceEntry`, `GcTarget`
form a cohesive island. Their change-driver is "how does the operator
manage host disk?" — independent of container substrate. A future
non-Podman substrate (Docker, LXC, VM) would still need this exact
island unchanged. A future GC policy change (retention TTL, different
disposition rules) would not touch spawner.rs at all.

The seam is structurally validated: `registry.md:49` references
`BriefWorkspace` by name ("the host path is chosen by the daemon from
the allocated `BriefWorkspace`"), meaning `BriefWorkspace` is already
consumed by a neighboring context — it is Published Language, not
internal vocabulary of a single context.

**Seam 2: messaging surface vs. container substrate (softer seam)**

`TeamContext` and `RoutedMessage` live in `spawner.rs:38-56` as a
physical co-location of convenience. Their change-driver is "how do
roles communicate?" — which is primarily `registry.md`'s question
(who routes to whom, via which `MessageEdge`). The spawner's role is
merely to package the accumulated `RoutedMessage` list into `TeamContext`
at dispatch time and to collect outbox messages from stdout.

However, the coupling here is tighter than at seam 1: `AgentOutcome`
at spawner.rs:66-72 carries `outbox: Vec<RoutedMessage>` — the spawner
both produces and consumes `RoutedMessage`. Splitting messaging into a
third spec would put `RoutedMessage` in a position where both the
spawner spec and the messaging spec reference it, creating either a
shared kernel or an anti-corruption layer at the spec level. Given
that the message vocabulary (from, to, payload, at) is simple and
unlikely to evolve independently of the delivery mechanism, this seam
is softer.

### Homonym analysis

**`container_name` — NOT a homonym, but a split-brain risk**

`AgentHandle.container_name` (spawner.rs:62) and
`ContainerHandle.container_name` (referenced via
`orchestrator_infra::runtime_registry`) use the same field name but
represent different consumer perspectives. `AgentHandle` is teardown-facing
(the daemon post-run), `ContainerHandle` is dashboard-facing (while
running, keyed by `BriefId` in the registry). The concept IS the same
(`agentry-{agent_id}` string), but the spec documents them as separate
types for separate callers. This is correct DDD: two views of the same
aggregate, separated by role. The documented drift
(`execution.md:174-180`: three callsites reconstruct the format inline)
is a **code split-brain** within the container-substrate sub-context,
not a **spec split-brain** between contexts.

**`Brief` — cross-context reference, not homonym**

`Brief` appears in execution.md (as `RunAgentCtx.brief`) and in
`briefing.md`. It is not a homonym — the same concept, owned by briefing,
consumed by execution. This is a conformist relationship: execution
adopts briefing's type without translation. No risk here.

**`Verdict` — multi-context polysemy, properly resolved**

`Verdict` appears in `outcome.md` (team-level terminal record),
`execution.md` (per-role `AgentOutcome.verdict`), and `agent_contract.md`
(`EventVerdict`, the agent's self-report). The specs correctly
distinguish these: outcome.md's H1 prose explicitly calls out
"Distinct from `agent_contract::EventVerdict`". The per-role
`AgentOutcome.verdict` at spawner.rs:69 is a `Verdict` (from
`orchestrator_types`) — the same type as `outcome.md`'s `Verdict`.
This means the spawner produces the outcome context's type directly,
and the spec alignment is correct.

**`RoutedMessage` / `message_graph` — genuine cross-context tension**

`execution.md:78-87` describes the DAG semantics of `message_graph`
("Roles with no inbound edges fire first; roles with multiple inbound
edges fire when ALL their upstreams have shipped") — but this is
`registry.md`'s concept (`MessageEdge`, `TeamTopology.message_graph`).
The execution spec is narrating the registry's DAG. This creates an
authorship ambiguity: who owns the statement "the team's message_graph
defines the execution DAG"? If this sentence moves to registry.md where
it belongs, `RoutedMessage` and `TeamContext` in execution.md shrink to
delivery envelopes only, which strongly supports keeping them with the
spawner (Option B/D) rather than splitting them out (Option C).

### Do neighbor specs already own concepts the proposed split would migrate?

`registry.md:WorkspaceMount` (line 46-52) already references
`BriefWorkspace` by name: "the host path is chosen by the daemon at brief
dispatch from the allocated `BriefWorkspace`". This is exactly the
Published Language relationship — `BriefWorkspace` is a concept that
**registry already treats as external**. Giving `BriefWorkspace` its own
spec (`brief_workspace.md`) would formalize this Published Language
relationship rather than creating a new dependency.

`monitoring.md:H1` states: "Monitoring is the customer of `execution`'s
trace stream". It uses the phrase "execution's trace stream" — but the
trace stream itself is owned by `brief_state_stream.md`. "Execution" here
is used loosely to mean "the substrate that produces events," not a precise
spec reference. This loose usage would benefit from a narrowed scope: if
execution.md becomes `spawner.md`, monitoring.md's customer relationship
becomes unambiguous.

## §2 Recommendation

**Option B — two-way split: spawner.md + brief_workspace.md**

Rationale grounded in DDD principles:

1. **One ubiquitous language per context.** The filesystem concepts
   (`BriefWorkspace`, `TerminationDisposition`, `WorkspaceEntry`,
   `GcTarget`) form a coherent vocabulary whose domain expert is an
   operator managing host disk. The container-substrate concepts
   (`Spawner`, `PodmanSpawner`, `RunAgentCtx`, `AgentHandle`,
   `ContainerHandle`, `AgentOutcome`) form a coherent vocabulary whose
   domain expert is a platform engineer managing podman lifecycle.
   These two expert personas would talk past each other in a single
   bounded context.

2. **One reason to change.** The filesystem context changes when GC
   policy, retention TTL, or disposition logic changes. The spawner
   context changes when container substrate changes (e.g., adding Docker
   or LXC), or when permit enforcement logic changes, or when the startup
   bundle format changes. These are **independent change-drivers** — the
   hallmark of a bounded context seam.

3. **Published Language is already in use.** `registry.md:WorkspaceMount`
   references `BriefWorkspace` as an external concept. Formalizing this
   as a Published Language in `brief_workspace.md` makes the relationship
   explicit and auditable by graph-specs.

4. **Messaging surface stays with spawner.** `TeamContext` and
   `RoutedMessage` remain in the spawner context (renamed `spawner.md`).
   They are delivery envelopes produced and consumed by the spawner
   at its own boundary. Splitting them further (Option C) would create
   a third spec for two types that have no independent change-driver
   from the spawner. The DAG semantics they describe belong to registry.md's
   prose, but the types themselves are spawner-owned. The coupling is
   functional: `AgentOutcome.outbox: Vec<RoutedMessage>` means the spawner
   both authors and delivers messages — indivisible in the spawner context.

5. **`Error` and `Result` stay with spawner.** They are runtime-scoped
   housekeeping that belongs to whatever context owns the runtime boundary
   (`spawner.md` post-split).

**Proposed canonical names:**

- `specs/concepts/spawner.md` — replaces `execution.md`. Owns: `Spawner`,
  `PodmanSpawner`, `RunAgentCtx`, `AgentStartup`, `AgentHandle`,
  `ContainerHandle`, `AgentOutcome`, `TeamContext`, `RoutedMessage`,
  `Error`, `Result`. The operational invariants section (substrate
  contracts) moves here intact.

- `specs/concepts/brief_workspace.md` — new spec. Owns: `BriefWorkspace`,
  `TerminationDisposition`, `WorkspaceEntry`, `GcTarget`. H1 prose:
  "The bounded context that owns the per-brief host filesystem scratch —
  allocation, bind-mount declaration, retention policy, and operator GC."
  Filesystem invariants (worktree allocation, retention TTL, GC predicates,
  teardown disposition) land here as a new operational invariants section.

The `spawner.md` H1 prose narrows to: "The bounded context that owns
*running work in containers* — spawn, stdin bundle, event stream,
permit enforcement, and outcome collection. It consumes `BriefWorkspace`
from the filesystem context as a bind-mount source; it produces verdicts
consumed by `outcome`."

**What moves to `registry.md`:**

The DAG-execution semantics currently narrated in `execution.md:78-87`
(the `RoutedMessage` H2 section) — "Roles with no inbound edges fire
first; roles with multiple inbound edges fire when ALL their upstreams
have shipped (the join)" — should migrate to `registry.md`'s
`message_graph` prose or to a dedicated H2 under `MessageEdge`. This
is a prose relocation, not a type migration.

## §3 Contested non-negotiables

**Rule 1: `BriefWorkspace` must own its own spec.**

The filesystem lifecycle is an independent bounded context with its own
ubiquitous language, its own expert persona (operator/GC), and its own
change-driver. Keeping it in a "spawner" spec violates the one-context-
one-language rule regardless of where the boundary is drawn. The
current absence of filesystem-specific invariants in any spec (target.md:§2
notes this explicitly) is a gap that will compound over time.

**Rule 2: `TeamContext` and `RoutedMessage` stay with the spawner (no Option C).**

CONTESTED — the clean-arch lens may argue these should live in a
messaging layer between registry and spawner, and the solid-architect lens
may argue ISP implies a separate delivery interface. My counter: in DDD
terms, `TeamContext` is the at-dispatch envelope that makes upstream messages
available to the spawned container's stdin. It is a spawner-internal
type (delivery-facing), not a messaging-domain type. `RoutedMessage`'s
field set (from, to, payload, at) is structurally identical to
`MessageEdge`'s routing declaration but carries runtime-accumulated
payloads, not static routing topology. The distinction is correct: static
routing topology belongs to registry; runtime message envelopes belong to
the spawner that accumulates and delivers them. Moving them to a third
spec creates a shared-kernel between registry and spawner with no net gain.

**Rule 3: The DAG-execution prose in `RoutedMessage` H2 moves to registry.**

CONTESTED — rust-systems or solid-architect may see no value in prose
relocation without a type change. My rationale: the prose "The team's
`message_graph` defines both message routing AND the execution DAG" is a
claim about `registry.md`'s concept. Keeping it in `spawner.md` is a
documentation split-brain that will cause future readers to look in the
wrong spec for the canonical statement about DAG execution semantics.
This relocation is low-risk but high-clarity.

**Rule 4: Do NOT rename the file `execution.md` without renaming the spec title.**

If the council chooses Option B, both the filename AND the H1 title must
change to `spawner` (or another chosen name). Keeping the file as
`execution.md` while narrowing its scope creates a stale label that
contradicts the bounded-context principle. `execution` as a concept name
is overbroad even for the narrowed spawner+messaging surface — it
correctly describes the daemon-level concern (the H1 prose's "the daemon
reads briefs...") but the spec would then be owning only the spawner
subtree of execution. Synthesis should pick the canonical name per DDD's
ubiquitous-language priority.

**Rule 5: `brief_workspace.md` must NOT be a child of `spawner.md`.**

CONTESTED — clean-arch may see the workspace as a port/entity within
the execution layer (hexagonal layer argument). DDD rejects this: the
workspace has its own lifecycle (allocation, retention, GC) that outlives
any individual spawn invocation. A workspace `Preserve` disposition means
the workspace survives the spawner's teardown entirely. An entity that
outlives its supposed parent context is not a child — it is a peer context.
The relationship is conformist: spawner consumes workspace as a read-only
input (`Option<&BriefWorkspace>` in `RunAgentCtx`), not as an owned entity.
