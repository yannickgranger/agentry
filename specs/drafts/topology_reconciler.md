---
status: draft
code_landing_pr: null
council: RFC-topology-reconciler §8 — ratified NEW-CONTEXT (3-lens, unanimous, 2026-06-20)
lifecycle_recut: 2026-06-20 — operator correction. Lifecycle is a per-role DATA FIELD
  (per-brief | context-bounded+auto-respawn), NOT a long-lived-unit / Service-vs-Batch
  type. The reconciler is lifecycle-aware container-headcount convergence. Buildable on
  today's per-brief substrate — not gated behind P2. See feedback_self_confirming_assumption.
---

<!--
DRAFT — gate-ignored (specs/dialect.md ### Drafts). Two things are settled:
(1) the bounded-context question is RATIFIED — a 3-lens council statuted this a NEW
bounded context (NOT a Provisioning sub-context), docs/rfc/RFC-topology-reconciler.md §8;
(2) the unit model is operator-corrected (2026-06-20) — lifecycle is a per-role DATA
FIELD, nothing is "long-lived"; the dry-run's "not buildable / waits on P2" finding
(RFC §9-H2/H4) rode an unchecked long-lived premise and is superseded here. Promoted
into the enforced layer (its own specs/concepts/topology_reconciler.md) WITH its backing
pub types when the realizing slice lands.
-->

# Topology Reconciler

The bounded context that owns *the convergence of the running fleet toward its declared
topology*. The **topology** is declared **data** — per role, a **headcount** (how many
instances should be running) and a **lifecycle** (how each instance lives and ends). It
is the desired state agentry reconciles toward; the **observed running set** is the
actual state. The reconciler converges actual → declared — spawn to reach each role's
headcount, retire surplus, replace drift — **lifecycle-aware**, and **through the
executor**, which runs the containers. agentry reconciles the topology; it never realizes
infra itself and never names a backend.

agentry is a **runner, not a composer** (`feedback_agentry_is_runner_not_composer`):
topology is *declared as data* (`feedback_iac_declare_dont_express`), read and realized —
not *expressed in code*, and not *decided* by the reconciler. The reconciler is the loop
that makes the running set match the declared data; the data is authored by the Captain /
Admiral.

## Role lifecycle — a DATA FIELD, not a type

Each declared role carries a **lifecycle** field. There is **no "long-lived / indefinite"
unit** in agentry; everything ends, and the lifecycle field says *how*:

- **per-brief** (the coder): demand-driven — an instance is spawned for one brief, runs
  it, and exits. There is no standing headcount to hold; a finishing instance is normal
  completion, **not** a gap to fill.
- **context-bounded + auto-respawn** (the Captain and ~all senior roles): an instance
  runs until its **context limit** (a threshold), then ends and **auto-respawns** — a
  fresh-context instance **continues the role via handoff** (the Captain already does this
  through the #228 session-handoff: end on a full context, the next session reads
  `next_session_brief` and continues). The *role* stays staffed at its headcount while
  each *instance* turns over.

Lifecycle is a **field on the declared role**, **not** a `Service`-vs-`Batch` *type*. That
infra type-dichotomy (`RFC-declarative-workloads`) is for substrate workloads (redis,
meili, the coder container); modelling an *agent role* as a "Service that stays up" was a
concrete-as-concept error (`feedback_self_confirming_assumption`). One generic runner
reads the field and runs the primitive; the difference between a coder and a Captain is
**data**, not two code paths.

## What the reconciler does — lifecycle-aware headcount convergence

The reconciler converges the **count of running containers per role** toward the declared
headcount, **constrained by each role's lifecycle**:

- **per-brief role:** no standing count is held — instances are brief-driven (spawned by
  the `BriefSequencer` per brief) and a completing one is not treated as missing. These
  largely fall outside the reconciler's standing-headcount concern.
- **context-bounded role:** the reconciler **holds the headcount** — when an instance ends
  at its context threshold, the live count drops below the declared headcount and the
  reconciler **re-dispatches a fresh instance with handoff** to restore it; an over-count
  is retired.

There is **no infra-level "keep-alive."** An instance runs to its lifecycle boundary
(brief done, or context threshold) and **exits**; "staying staffed" is the reconciler
**re-dispatching**, not a container the backend holds up. This is the **agent lifecycle**
and it is agentry's: the executor runs each container to completion and has no notion of a
context threshold or a handoff, so it cannot own the respawn (a backend's restart-policy
would restart the *same* context, never hand off to a fresh one). agentry still never does
infra scheduling — placement, bin-packing, health-gossip are the backend's
(`RFC-orchestration-substrate`); agent lifecycle (when to respawn, with what handoff) is
agentry's. The exact executor↔reconciler boundary for the respawn intent is pinned by the
realizing slice; the principle is fixed.

Idempotent: a pass over a converged fleet (every role at its headcount) emits no intents;
the same (declared, actual) always yields the same intents. An empty diff *is* convergence.

## Why this is a DISTINCT bounded context, not a Provisioning sub-context (ratified)

The council's load-bearing reason is the **dependency cone + verb closure**, NOT altitude.
A context owns a concept iff (a) the concept's **authoritative input is inside the
context's dependency cone** AND (b) its **actuation is expressible in the context's verbs**.
`Provisioning` fails both:

- **(a) Input out of cone.** This context's authoritative input — the observed running set
  (`ActualTopology`) — is read from the daemon-runtime liveness surface (the
  `orchestrator-runtime` reaper liveness; `orchestrator-infra::runtime_registry`).
  `INV-provisioning-no-runtime-dep` bars every `provisioning*` crate from importing the
  daemon-runtime crates, so Provisioning cannot read this context's input. *(Fence
  precision: the rule as written bars `orchestrator-runtime` but not yet
  `orchestrator-infra` — RFC §9-H1; the fence is extended to `orchestrator-infra` with the
  observe-surface slice so the premise is true in code.)*
- **(b) Verb out of closure.** Provisioning's actuation vocabulary is monotone `ensure_*`
  bring-into-existence; its H1 self-disclaims "running-state repair … before work runs."
  Retiring an over-count, and re-dispatching a context-bounded role on its threshold-exit,
  have **zero analogue** in Provisioning. This context *is* running-state repair of the
  fleet's headcount over time.

Altitude alone would not justify a new context (the `Baker` precedent — a higher-cadence
standing concern that stays Provisioning because its input is in-cone). The realizing
engine lives in a **new crate inside the daemon-runtime cone** (so it can read the
observe surface).

## Distinct from

- **The per-brief team `Topology`** (`seed/topologies/*.json`; `brief.rs`) — the
  *role-graph that processes ONE brief*: roles + a `message_graph`, whose role-instances
  spawn **transiently per brief**, carrying **no headcount and no lifecycle** (each role
  appears once). The reconciler's `DeclaredTopology` is the **standing fleet composition**
  — which roles run, at what headcount, under which lifecycle — a different subject sharing
  the word "topology." The per-brief graph is consumed by the `BriefSequencer`; the
  standing composition is converged by this reconciler.
- **`reconciler.md` (the brief-FSM reconciler, #1354)** — its desired state is a *brief's*
  next FSM transition (absence-telemetry over in-flight briefs). This context's desired
  state is the *fleet's headcount + lifecycle*. Shared word "reconcile", no shared machinery.
- **`reconciliation_loop.md` (spec → code)** — converges *code* toward the *spec namespace*
  (coder = actuator, graph-specs = oracle). This converges the *running fleet* toward the
  *declared topology* (the executor runs containers, the running set is the oracle).
- **Provisioning / infra bring-up** — Provisioning brings each declared **infra** unit
  (redis, meili, network, the per-brief container's substrate) into existence and verifies
  it before work runs. This context owns the *agent-role headcount + lifecycle* of the
  fleet and delegates container-running to the executor; it owns no infra mechanism and
  names no backend. The ownership boundary is the dependency cone (above).
- **`orchestration.md ## PendingTopologyApply`** — the per-project quiesce / apply
  *primitive* (park intake, drain, apply, release). It is the reconciler's safe-apply
  *mechanism*, **not** the reconciler: it makes a project quiescent so a topology can be
  applied without racing in-flight briefs. Sibling, not parent.
- **The per-brief `Executor::observe` / `list_runs` / reap** (`spawner.md ## Executor`,
  the **Execution** context — `RFC-orchestration-substrate §10` R9, added 2026-06-20).
  That reads / terminates ONE known **brief's** container(s), keyed by `agentry.brief` /
  `agentry.agent` → `spawner.md ## RunHandle`. This context's `## FleetObserve` reads the
  standing-fleet running **SET**, keyed by `agentry.fleet` / `agentry.role` (headcount-out,
  **no brief** → `## RunRef`). Same verb ("observe a running thing"), two oracles over two
  bounded contexts: a *brief* vs *the fleet*. §9-H3 verbatim: "the reaper is per-known-brief
  liveness, **NOT** a running-SET read." A future slice MUST NOT fold the per-brief reap onto
  this context's `FleetObserve` port — it would invert ownership (Execution depending on the
  reconciler) and conflate the two label vocabularies. **Realisation note:** the podman read
  of BOTH lands in the `execution-podman` adapter crate off one shared `podman ps` helper;
  this reconciler crate stays backend-neutral, consuming the `## ActualTopology` observe port,
  and the daemon root injects the `execution-podman` realisation.

## DeclaredTopology

The desired-state declaration, authored as **data** by the Captain / Admiral, per fleet:
the set of roles the fleet should be running, each carrying its **role-spec reference**, a
**headcount**, and a **lifecycle** (per-brief | context-bounded+auto-respawn, with the
context threshold for the latter). It is the **standing** composition — **distinct from
the transient per-brief team `Topology`** (above), which carries neither headcount nor
lifecycle. The headcount and lifecycle are the fields this concept adds over the per-brief
graph; their exact carrier in code is the coder's (the spec names the contract, not the
struct). It is the single source of desired truth the reconciler reads; nothing else moves
desired state.

## ActualTopology

The observed running set: per declared role, how many instances are actually live, read
from the daemon-runtime registry / liveness surface — **NOT** the `Executor` port (which
runs one container and is not fleet-aware). That this input lives in the daemon-runtime
cone — un-importable by `provisioning*` — is what sites this context above Provisioning.
Never authoritative — a derived snapshot re-read on each pass. *(The existing
`runtime_registry` is brief-keyed and does not enumerate a per-role standing count; the
per-role observe surface is net-new and three-valued on liveness — an `Uncertain` instance
is excluded from the spawn-over decision so a flaky probe never double-spawns — RFC §9-H3.)*

## FleetObserve

The reconciler's read port over the standing-fleet running SET (RFC §9-H3): given a fleet /
role scope, yield the per-role live **count** and the `## RunRef` of each live instance,
three-valued on liveness (an `Uncertain` instance is excluded from the spawn-over decision so
a flaky probe never double-spawns). It is the authoritative input feeding `## ActualTopology`,
read from the daemon-runtime liveness surface (un-importable by `provisioning*` — the
dependency-cone basis that sites this context above Provisioning). **Distinct from** the
per-brief `spawner.md ## Executor` `observe` / `list_runs` — which read ONE known brief's
container(s), `## RunHandle`-keyed by `agentry.brief` / `agentry.agent` (the homonym in
`## Distinct from`). Backend-neutral at the port; its podman realisation lands in
`execution-podman` off the one shared `podman ps` helper, injected at the daemon root, so this
reconciler crate names no backend. Gate-ignored until promoted into `specs/concepts/` with its
backing pub type by the realizing reconciler slice.

## RunRef

The fleet observe's **brief-free** addressing of one running instance — a NEW backend-opaque
value object owned by this (reconciler) context. Its exact crate home is the realizing slice's,
reconciled against `shared_kernel.md` scoping: a **reconciler-only** consumer set defaults to the
**reconciler crate**, NOT the shared kernel (`provisioning.md`: a "narrow consumer set" type does
not fold into `orchestrator-types`). The RFC's "kernel type (`orchestrator-types`)" phrasing
(`RFC-orchestration-substrate §10`) presumes the deferred alternative where Execution's `list_runs`
also adopts it; this draft keeps it reconciler-only (`Executor::list_runs` does NOT adopt it —
below), so the reconciler crate is the home unless that resolution changes. A standing-role
container read by `agentry.fleet`
/ `agentry.role` has **no brief**, so the per-brief `spawner.md ## RunHandle` (`{brief_id,
agent_id, container_name}`) cannot address it. `RunRef` is the handle `## FleetObserve` yields
and `spawner.md ## RunSignal` `Retire` consumes to retire a surplus instance (`## TopologyDiff`
"surplus"). **Distinct from `spawner.md ## RunHandle`** — the Execution context's brief-keyed
reattach key; same role ("name one running thing"), two contexts, two label vocabularies. The
brief-keyed `RunHandle` stays the per-brief reap's addressing (`Executor::list_runs` does NOT
adopt `RunRef`); `RunRef` is the reconciler-only fleet handle. Gate-ignored until promoted into
`specs/concepts/` with its backing pub type by the realizing reconciler slice.

## TopologyDiff

The divergence between `DeclaredTopology` and `ActualTopology`, expressed as a **rich
value, never a bool**, **lifecycle-aware**: per role, one of **converged** / **missing**
(live count below the headcount → spawn; for a context-bounded role whose instance exited
at its threshold this is the **re-dispatch-with-handoff** path, not a fault) / **surplus**
(over-count → retire) / **mismatched** (a live instance whose role-spec / version diverges
from the declaration → replace). A completing **per-brief** instance is **not** a `missing`
slot. The drift token that detects `mismatched` rides the declared **member-wrapper** (a
version on the topology entry, mirroring `AgentRole.version`), **not** a new field on any
reused workload type (RFC §9-H5). An empty diff *is* convergence.

## TopologyReconciler

The engine: read `DeclaredTopology`, observe `ActualTopology`, compute the `TopologyDiff`,
and converge it by issuing **dispatch / retire intents to the executor** plus **handoff on
respawn** — never realizing infra itself, never naming a backend, never re-minting a
per-resource converge resolver. It **reuses as a consumer**: the `Executor` port (which
runs one container to completion — the right primitive; the reconciler **re-dispatches** to
hold a count, it never asks for "keep-alive"), `PendingTopologyApply` (the apply gate), and
the #228 handoff mechanism (continuity across a context-bounded respawn). It **MUST NOT**
re-mint a per-resource converge resolver — Provisioning's `Provisioner`
(`ensure_* -> ConvergeOutcome`) already owns per-resource bring-up; a second one is the
`§17` split-brain. It lives in a **new crate inside the daemon-runtime cone** (so it can
read the observe surface) and takes its inputs (the executor handle, the observe read, the
declared topology) as parameters — no infra construction inside it. Captain-invoked now
(computes the diff; the Captain drives the apply via `PendingTopologyApply`); a per-fleet
autonomous wake-up loop later — only the invocation harness changes, the
read-declared/observe-actual/diff/converge contract is the same.

## FleetScope (future)

The multi-captain boundary: each Captain owns exactly one fleet's `DeclaredTopology` and
reconciles only that fleet; the Admiral apex observes all fleets and authors new ones.
**Deferred** (council) — a per-fleet scope key on the declared topology suffices for NOW;
the multi-captain future adds an ownership layer *above* an already-per-fleet-scoped set
without reshaping the contract.

## Buildable on the existing substrate — not gated behind P2

This context realizes on **today's** machinery: the existing per-brief container **dispatch**
(run-to-completion) is the right primitive; the lifecycle field + the **auto-respawn with
handoff** (the Captain's #228 mechanism, generalized to any context-bounded role) is the
net-new realization; the pure `DeclaredTopology` / `TopologyDiff` headcount math is a leaf
buildable in isolation now. The earlier "long-lived subsystem / waits on P2" reading (RFC
§9-H2/H4) was an artifact of an unchecked long-lived-unit premise — corrected here and
recorded in `feedback_self_confirming_assumption`. What is genuinely upstream is only the
*observe surface* (a per-role running-count read, §9-H3) and the *fence extension* (§9-H1);
neither requires P2.

## CREATE note — ratified (a new bounded context)

CREATE (a new bounded context), **ratified by 3-lens agent-team council, unanimous,
2026-06-20** (`docs/rfc/RFC-topology-reconciler.md §8`). The spec-grep across
`specs/concepts/` + `specs/drafts/` and the RFC-grep across `docs/rfc/` found no owner for
*fleet headcount + lifecycle convergence*: the near neighbours each own a different subject
— `reconciler.md` (brief FSM), `reconciliation_loop.md` (spec ↔ code), `provisioning.md` /
`RFC-declarative-workloads` (infra bring-up), `orchestration.md ## PendingTopologyApply`
(the apply primitive only); the only RFC that named these concepts was the OBSOLETE
`RFC-provisioning-bounded-context` (#2164). It cannot fold into Provisioning without
crossing the `INV-provisioning-no-runtime-dep` fence (the dependency-cone basis above).
Gate-ignored until promoted into its own `specs/concepts/topology_reconciler.md` with its
backing pub types.
