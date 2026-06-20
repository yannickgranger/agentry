---
status: draft
code_landing_pr: null
council: RFC-topology-reconciler §8 — ratified NEW-CONTEXT (3-lens, unanimous, 2026-06-20)
---

<!--
DRAFT — gate-ignored (specs/dialect.md ### Drafts). The bounded-context question
is RATIFIED: a 3-lens agent-team council statuted this a NEW bounded context
(NOT a Provisioning sub-context) — see docs/rfc/RFC-topology-reconciler.md §8.
This draft is the transcription of that statute. It stays in specs/drafts/
(gate-ignored) and is promoted into the enforced layer — its own
specs/concepts/topology_reconciler.md — WITH its backing pub types when the
realizing slice lands. The §7 design questions (ActualTopology source contract,
mismatched/replace semantics, FleetScope now-vs-defer, invocation seam) harden
before slices emit.
-->

# Topology Reconciler

The bounded context that owns *the convergence of the running fleet toward its
declared topology*. The **declared topology** is the desired state — the set of
role-instances, each with a desired count, that should be running for a fleet;
the **actually-running set** is the actual state; the **executor** is the
actuator. When the two diverge — a declared role-instance is missing,
under-counted, or surplus — the reconciler's charge is to converge them: spawn
the missing, scale to count, retire the surplus, **through the executor**. The
reconciler closes the gap; it never realizes infra itself.

**The split that defines this context (operator-stated, 2026-06-20): agentry
reconciles the TOPOLOGY; the executor reconciles the INFRA.** agentry decides
*what should run* (which role-instances, how many) and drives convergence; the
executor decides *how each unit stays alive* on its substrate. podman **cannot**
reconcile to a declared count — it only restarts containers it already knows
about (the "degenerate backend that hand-rolls the reconcile loop (spawn + probe
+ kill) that K3s / Nomad provide", `specs/drafts/provisioning.md`) — so on podman
(dev) agentry hand-rolls spawn / probe / retire; on Nomad / k3s (prod, the #728
`NomadExecutor`, `current-the-agentry-way.md:119`) the executor reconciles the
count natively and agentry declares the desired topology to it. **agentry never
builds its own orchestrator** — when real reconciling orchestration is needed it
adopts one as an executor backend.

## Why this is a DISTINCT bounded context, not a Provisioning sub-context (ratified)

The council's load-bearing reason is the **dependency cone + verb closure**, NOT
altitude. A context owns a concept iff (a) the concept's **authoritative input is
inside the context's dependency cone** AND (b) its **actuation is expressible in
the context's verbs**. `Provisioning` fails both for this concept:

- **(a) Input out of cone.** This context's authoritative input — `ActualTopology`,
  the observed running set — is read from the daemon-runtime registry /
  liveness surface (`orchestrator-infra::runtime_registry`, the
  `orchestrator-runtime` reaper liveness). `INV-provisioning-no-runtime-dep`
  (`provisioning.md`, arch-check-enforced, retire-when:never) bars every
  `provisioning*` crate from importing the daemon-runtime crates — so Provisioning
  literally **cannot** read this context's input. A context whose own crates cannot
  import a concept's authoritative input cannot own that concept.
- **(b) Verb out of closure.** Provisioning's actuation vocabulary is monotone
  `ensure_*` bring-into-existence; its H1 self-disclaims "running-state repair …
  before work runs." `TopologyDiff.surplus` (retire an over-count standing
  instance) and the observe-the-running-SET read have **zero analogue** in
  Provisioning. This context *is* running-state repair of the standing fleet over
  time.

Altitude alone would NOT justify a new context — the `Baker` precedent
(`provisioning.md ## Baker`: a higher-cadence standing concern, a distinct port,
yet still Provisioning because its input is in-cone and it observes via a
Provisioning-owned probe) proves a higher-altitude standing loop can stay a
sub-context. The cone + verb test, not the altitude, is what makes this one
distinct. So the realizing engine lives in a **new crate inside the daemon-runtime
cone** (so it *can* read the registry for `ActualTopology`).

## THIN context — own the unowned, reuse the rest as a CONSUMER (ratified constraint)

The council bound the transcription to a **THIN** shape (it must not re-grow the
unification scaffolding `RFC-declarative-workloads §17` retired):

- **OWNS only** the genuinely-unowned concepts below: `DeclaredTopology` (the
  fleet *set*, declared over the **reused** standing-workload vocabulary),
  `ActualTopology` (the net-new observe-the-running-set surface), `TopologyDiff`
  (net-new specifically in its `surplus` / `mismatched` arms), and the
  `TopologyReconciler` engine. `FleetScope` is deferred.
- **REUSES as a consumer** (never re-owns): the `Executor` port (`dispatch` /
  `signal` — the actuator), `PendingTopologyApply` (the apply gate), and
  `ServiceSpec` / `Workload` / `ServiceSpec.replicas` (the declared
  standing-workload vocabulary — already realized in `provisioning-model`).
- **MUST NOT re-mint a per-resource converge resolver.** Provisioning's
  `Provisioner` (`ensure_* -> ConvergeOutcome`, idempotent `AlreadyConverged`)
  already owns per-resource actual→desired bring-up. A second one would be **the
  exact `§17` split-brain**. This context converges the *set* and **delegates
  per-member realization to the executor** — a different verb over a different
  oracle (R4), not a duplicate of `Provisioner`.

**Invocation — Captain-invoked now, autonomous per-fleet later.** For now the
reconciler is **Captain-invoked**: the Captain computes (or reviews) the
desired-vs-actual diff and drives the apply through the existing per-project
quiesce / apply primitive (`orchestration.md ## PendingTopologyApply`). The
contract below — *read declared, observe actual, compute the diff, converge via
the executor* — is **independent of the invocation mode**. In the future fleet
structure — several Captains on different missions / fleets under an Admiral apex
(`docs/roadmap/next-next-admiral-captain-hierarchy.md`) — the same contract runs
**autonomously per fleet**: each Captain owns its fleet's declared topology and
reconciles it on a wake-up tick; the Admiral observes across fleets and authors
new ones. Only the invocation harness changes (Captain-driven apply today, a
per-fleet autonomous loop tomorrow); the desired-vs-actual contract is the same.

## Distinct from

- **The per-brief team `Topology`** (`seed/topologies/*.json`; `brief.rs:252`
  *"which team topology should handle this brief"*; carried as a `VersionedRef` /
  `TeamName`) — **the load-bearing homonym.** That topology is the *role-graph
  that processes ONE brief*: a set of roles + a `message_graph`
  (from → to → rework_target) whose role-instances spawn **transiently per
  brief** as the brief flows through the graph, and it carries **no count** (each
  role appears once). The reconciler's `DeclaredTopology` is the **standing fleet
  composition** — which role-instances are *running* (Captains, officers,
  standing pools) and *how many* — a different subject sharing the word
  "topology." Conflating them is the split-brain this fence prevents: the
  per-brief graph is consumed by the `BriefSequencer` (`orchestration.md`); the
  standing composition is converged by this reconciler.
- **`reconciler.md` (the brief-FSM reconciler, #1354)** — that context's desired
  state is a *brief's* next FSM transition, an absence-telemetry safety engine
  over in-flight briefs. This context's desired state is the *fleet's
  composition*. Its `SubstrateProbe` is a per-container liveness bool; this
  context reasons about *counts of declared role-instances*. They share the word
  "reconcile" and no machinery.
- **`reconciliation_loop.md` (spec → code)** — that converges *code* toward the
  *spec namespace* (a coder is the actuator, `graph-specs` the oracle). This
  converges the *running fleet* toward the *declared topology* (the executor is
  the actuator, the running set the oracle).
- **Provisioning / infra convergence** — the executor backend keeps each declared
  unit alive and healthy (infra). The topology reconciler decides the *set* of
  units and delegates their realization to the executor; it owns no infra
  mechanism and names no backend. (`RFC-declarative-workloads`: "runner, not
  composer" = "reconciler, not author" — the executor reconciles infra toward
  declared workloads; this context reconciles the *fleet of workloads* toward the
  declared topology, one altitude up.) The ownership boundary is the dependency
  cone (above): Provisioning realizes each *member* and cannot import this
  context's `ActualTopology` input.
- **`orchestration.md ## PendingTopologyApply`** — that is the per-project
  quiesce / apply *primitive* (park intake, drain to quiescence, apply, release).
  It is the reconciler's safe-apply *mechanism* today, **not** the reconciler:
  `PendingTopologyApply` makes a project quiescent so a topology can be applied
  without racing in-flight briefs; the reconciler is what computes *which*
  topology the fleet should hold and drives convergence to it. Sibling, not
  parent.

## DeclaredTopology

The desired-state declaration: the set of **standing** role-instances a fleet
should be running, each carrying its role-spec reference and a desired count
(replicas). It is the *standing* composition (long-lived role-instances —
Captains, officers, standing pools), **distinct from the transient per-brief team
`Topology`** (above). The per-role **count is REUSED, not net-new** — it is the
existing `ServiceSpec.replicas` (`provisioning-model`); what is net-new here is the
*fleet **set*** declared over that reused standing-workload vocabulary. Authored as
**data** by the Captain / Admiral — agentry is a runner, not a composer
(`feedback_agentry_is_runner_not_composer`); topology is *declared*, never
*expressed* in code (`feedback_iac_declare_dont_express`). Scoped per fleet (per
`target_repo` / per engagement / per mission, in the multi-captain future). It is
the single source of desired truth the reconciler reads; nothing else moves
desired state.

## ActualTopology

The observed running set: which declared role-instances are actually live, and at
what count, read from the daemon-runtime registry / liveness surface
(`orchestrator-infra::runtime_registry` + the `orchestrator-runtime` reaper
liveness) — **NOT** the `Executor` port (which is not fleet-aware). That this
input lives in the daemon-runtime cone — un-importable by `provisioning*` — is
exactly what sites this context above Provisioning (see "Why this is a distinct
bounded context"). Never authoritative — a derived snapshot re-read on each
reconcile pass. The declaration is the truth; the observation is only what it is
compared against. *(The exact read contract over that surface is a §7 open
question to harden before slices.)*

## TopologyDiff

The divergence between `DeclaredTopology` and `ActualTopology`, expressed as a
rich value, never a bool: per declared role-instance, one of **converged** /
**missing** (under-count — N to spawn) / **surplus** (over-count — N to retire) /
**mismatched** (a live instance whose spec / version diverges from the
declaration — replace). The `surplus` and `mismatched` arms are the net-new shapes
— Provisioning's monotone `ensure_*` has no analogue for retiring an over-count or
enumerating the live set. The diff is exactly what the reconciler acts on; an empty
diff *is* convergence.

## TopologyReconciler

The engine that reads `DeclaredTopology`, observes `ActualTopology`, computes the
`TopologyDiff`, and converges it by issuing **spawn / scale / retire intents to
the executor** — never realizing infra itself, never naming a backend, never
re-minting a per-resource converge resolver (THIN constraint above). It lives in a
**new crate inside the daemon-runtime cone** (so it can read `ActualTopology`), and
converges through the existing backend-neutral `Executor` port
(`orchestrator-types/src/executor.rs`), which dispatches **one** run at a time
(`dispatch(spec, role)`) and is **not fleet-aware**: the reconciler issues **N**
`dispatch` calls to close an under-count, `signal` to retire a surplus, and reads
`ActualTopology` from the registry / liveness surface (NOT the Executor port). On
a reconciling backend (Nomad / k3s, #728) the backend's native count-convergence
subsumes the N-dispatch loop — the reconciler declares the desired count and the
executor closes it. Idempotent: a pass against a converged fleet is a no-op; the
same (declared, actual) always yields the same intents. It closes the diff once;
keeping each spawned unit alive afterward is the executor's restart / reconcile
job, not the reconciler's. Captain-invoked now (computes the diff; the Captain
drives the apply via `PendingTopologyApply`); a per-fleet autonomous wake-up loop
later.

## FleetScope (future)

The multi-captain boundary: each Captain owns exactly one fleet's
`DeclaredTopology` and reconciles only that fleet; fleets never reconcile across
each other; the Admiral apex observes all fleets and authors new ones. **Deferred**
(council) — named here so the NOW (single Captain-invoked) contract leaves
structural room for the multi-captain / multi-mission future without a redesign,
exactly as the `DeclaredTopology` is already per-fleet scoped. A per-fleet scope
key on the declared set suffices for NOW; whether any of `FleetScope` is needed
before the multi-captain future is a §7 open question.

## CREATE note — ratified (a new bounded context)

CREATE (a new bounded context), **ratified by 3-lens agent-team council, unanimous,
2026-06-20** (`docs/rfc/RFC-topology-reconciler.md §8`). The spec-grep across
`specs/concepts/` + `specs/drafts/` and the RFC-grep across `docs/rfc/`
(2026-06-20) found no owner for *fleet-composition convergence*: the near
neighbours each own a different subject — `reconciler.md` (brief FSM),
`reconciliation_loop.md` (spec ↔ code), `provisioning.md` /
`RFC-declarative-workloads` (infra under one workload),
`orchestration.md ## PendingTopologyApply` (the apply primitive only); the only
RFC that named these concepts was the OBSOLETE `RFC-provisioning-bounded-context`
(#2164). The concept cannot be folded into Provisioning without crossing the
`INV-provisioning-no-runtime-dep` fence (the dependency-cone basis above). This
draft pre-exists the realizing slice and is gate-ignored until promoted into its
own `specs/concepts/topology_reconciler.md` with its backing pub types.
