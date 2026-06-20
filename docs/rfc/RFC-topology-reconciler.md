# RFC: Topology Reconciler — converging the running fleet toward its declared composition

- **Status:** **§4 STATUTE RESOLVED — 3-lens agent-team council returned UNANIMOUS
  NEW-CONTEXT** (2026-06-20; `rustsys-lens` opened SUB and **flipped SUB→NEW** on
  challenge — §8). Fleet-composition convergence is **NOT** a `Provisioning`
  sub-context; it is its own bounded context, transcribed to a new
  `specs/concepts/topology_reconciler.md`. The council bound it to a **THIN-context**
  contract — reuse, don't re-mint (§8 R2/R3). The §4 statute is closed; the remaining
  design questions (§7) and that contract harden before slices emit. `council: §8`.
- **Date:** 2026-06-20
- **Author:** Captain (Claude).
- **Decision driver:** operator — D2 reframe (2026-06-20): infra convergence is the
  *executor's* bring-up job; the question that survived is whether agentry owns a
  distinct **topology** convergence (which role-instances compose a fleet, and how
  many) one altitude above the workload backend.
- **Relates to / composes with:** `RFC-orchestration-substrate` (the `Executor`
  port — the actuator this would *call*); `RFC-declarative-workloads` (the
  `WorkloadBackend` + `Workload = Service | Batch` model — the **crux neighbour**,
  §4); `specs/concepts/{provisioning,orchestration}.md`; `specs/drafts/reconciler.md`
  (the brief-FSM reconciler — a homonym, §5). **Supersedes nothing.**
- **Obsolete, do not cite:** `RFC-provisioning-bounded-context` (discharged #2164) —
  the only RFC that named these concepts, now OBSOLETE.
- **Pre-existing strawman spec:** `specs/drafts/topology_reconciler.md` (gate-ignored).
  This RFC is the design-rationale + contested-item layer *above* that draft; on
  ratification the draft reconciles to the council's statute and is transcribed.
- **Pipeline:** Design authority. §4 statuted **NEW-CONTEXT** (§8) → on full
  ratification, transcribed into a **new `specs/concepts/topology_reconciler.md`**
  (NOT `provisioning.md`) + the fences. **Specs pre-exist slices** — no code lands
  before that transcription.

---

## 0. Summary

A fleet is a **set of roles** — Captains, officers, pools — each declared with a
**headcount** (how many instances) and a **lifecycle** (per-brief, or context-bounded
with auto-respawn at a context limit). Today that set is
brought up by hand and by the per-brief spawn path; nothing reads a *declared*
fleet composition, observes the *actual* running set, and converges the two. This
RFC proposes the concept that closes that gap: read a **declared topology**,
observe the **actual** running set, compute a rich **diff**, and converge it
**through the executor** — spawn the missing, scale to count, retire the surplus —
never realizing infra directly and never naming a backend.

The model is an **actuated control loop**: agentry is the **controller** (decides
*what should run*); the executor is the **actuator** (runs each unit to its lifecycle
boundary — there is no infra keep-alive of agent units; the controller re-dispatches,
with handoff for context-bounded roles, to hold the headcount). The split that frames
the whole RFC, operator-stated: **agentry reconciles the TOPOLOGY; the executor
reconciles the INFRA.**

**This RFC posed one question to the council** (§4): whether that controller concern
is a *new bounded context* or a *facet of `Provisioning`* that
`RFC-declarative-workloads` already most-of-the-way models. The codebase trend is
**collapse, not multiply** — that RFC unified the old `Provisioner` + `Executor` ports
into one `WorkloadBackend` and already gave `ServiceSpec` a **replica count**, so
"sub-context" was at least as live as "new context." **The council statuted it (§8):
NEW-CONTEXT, unanimous** — decided not on the altitude but on a structural fence:
`Provisioning` cannot import the reconciler's authoritative input, `ActualTopology`.

---

## 1. Problem — there is no declared fleet composition, and nothing converges to one

`RFC-orchestration-substrate` gave agentry an `Executor` port: `dispatch(spec) →
handle`, `events`, `signal`, `await_outcome`. It dispatches **one run at a time**
and is **not fleet-aware** — it has no notion of "this role should have N
instances running." `RFC-declarative-workloads` then unified standing + per-brief
realization into a `WorkloadBackend` that **reconciles one workload's actual →
desired at bring-up** (a `Service` with a `replica_count` is reconciled-to-stay-up; a
`Batch` runs to completion). **Agent role-instances are `Batch`** — run-to-completion,
never standing `Service`s (`provisioning.md ## BatchSpec`); their headcount is held by
**re-dispatch**, not by a stay-up replica.

What neither owns is the **set**: *which* roles compose a fleet and at what headcount,
and the convergence of the live set toward that declaration as it drifts (a Captain's
instance ends at its context limit; a pool is under headcount; a role's spec version
moves). That is done
today by hand-bring-up + the per-brief spawn path. The symptoms are the absence of
the concept, not bugs to patch one by one:

- No single declaration answers "what *should* be running for fleet X."
- No pass observes the actual set and names the divergence as data.
- "Bring the fleet to its intended shape" is an operator ritual, not an idempotent,
  re-runnable convergence.

`podman` **cannot** reconcile to a declared count — it only restarts containers it
already knows about (the "degenerate backend that hand-rolls the reconcile loop
(spawn + probe + kill) that K3s/Nomad provide" — `RFC-declarative-workloads §0`).
So on podman (dev) *something* must hand-roll spawn/probe/retire to a count; on the
`NomadExecutor`/k3s backend (prod — #728, `current-the-agentry-way.md:119`) the
backend reconciles the count natively. The open question is *which concept owns that
hand-rolled loop's decision* — a Provisioning facet, or a context above it.

---

## 2. The proposed model (design rationale)

The strawman concepts (full prose in `specs/drafts/topology_reconciler.md`):

- **`DeclaredTopology`** — the desired-state declaration: the set of **roles** a fleet
  should run, each declared by a **role-spec reference**, a **headcount**, and a
  **lifecycle** (per-brief | context-bounded+auto-respawn) — a member is **not** a
  `ServiceSpec`. Authored as **data** by the Captain/Admiral — agentry is a runner, not
  a composer (`feedback_agentry_is_runner_not_composer`); topology is *declared*, never
  *expressed in code* (`feedback_iac_declare_dont_express`). Scoped **per fleet**. The
  headcount **integer** is count-as-data — the `replicas: u32` concept already exists
  (`provisioning-model/src/lib.rs:773`; §8 R1), reused, not net-new; what is net-new is
  the **fleet set** of role+headcount+lifecycle members, not the count concept.
- **`ActualTopology`** — the observed running set: which declared instances are live
  and at what count, read from the registry / liveness surface (**not** the
  `Executor` port, which is not fleet-aware). A derived snapshot, never
  authoritative; re-read each pass.
- **`TopologyDiff`** — the divergence as a **rich value, never a bool**: per declared
  role-instance, one of **converged / missing** (under-count) **/ surplus**
  (over-count) **/ mismatched** (live instance whose spec/version diverges from the
  declaration — replace). An empty diff *is* convergence.
- **The reconciling engine** — reads declared, observes actual, computes the diff,
  and converges by issuing **dispatch / retire intents to the executor**: re-dispatch
  to close an under-headcount (with **handoff** for a context-bounded role whose
  instance ended at its context limit), `signal` to retire a surplus. Each instance
  runs to its lifecycle boundary and **exits** — there is no infra keep-alive; holding
  the headcount is the controller **re-dispatching**, not a container the backend keeps
  up (a backend restart would restart the *same* context, never hand off to a fresh
  one). **Idempotent**: a pass against a converged fleet (every role at its headcount)
  is a no-op; the same (declared, actual) always yields the same intents.

**Invocation — Captain-invoked now, autonomous per-fleet later.** Today the apply
runs through the existing per-project quiesce/apply primitive
(`orchestration.md ## PendingTopologyApply` — park intake, drain to quiescence,
apply, release). The *contract* (read declared → observe actual → diff → converge)
is independent of the invocation harness; the multi-captain future
(`docs/roadmap/next-next-admiral-captain-hierarchy.md`) runs the same contract
autonomously per fleet. Only the harness changes.

---

## 3. Boundary & doctrine — agentry never builds its own orchestrator

This RFC inherits `RFC-orchestration-substrate §0.1` wholesale: **stand on giants;
author only the seam.** The reconciler owns **no infra mechanism and names no
backend**. Convergence to a count is the executor's native job on Nomad/k3s; on
podman it is a hand-rolled loop *behind the executor boundary*. The reconciler
issues backend-neutral **intents** (`dispatch`/`signal`) and reads `ActualTopology`
from the liveness/registry surface. If a line of this concept does placement,
bin-packing, or health-gossip, it has crossed the line `RFC-orchestration-substrate`
drew.

"Runner, not composer" (`RFC-declarative-workloads §0`) holds one altitude up:
**"reconciler, not author."** The Captain authors the declared topology as data;
the reconciler converges to it; it never invents the composition.

---

## 4. THE OPEN QUESTION — new bounded context, or a facet of `Provisioning`? (council statute)

> **RESOLVED — see §8.** The council statuted this **NEW-CONTEXT** (unanimous,
> 2026-06-20), on the dependency-cone fence (R0), not the altitude. The framing below
> is preserved as the contested-item record; §8 supersedes it where they conflict.

This was the council's primary charge. The decision criterion is the CLAUDE.md
bounded-context test: **which context OWNS this concept, not merely USES it?** and
the split-brain test: **is there already a canonical resolver for "converge actual
→ desired," such that a second one is one future bug?** Both readings are live.

### Reading A — sub-context / facet of `Provisioning` (the "collapse" reading)

`RFC-declarative-workloads` already:
- **unified** the standing (`Provisioner`) and per-brief (`Executor`) ports into one
  `WorkloadBackend` that **reconciles actual → desired** — the codebase's explicit
  trend is *fewer* reconcile concepts, folded into `Provisioning`;
- gave **`ServiceSpec`** a **stable identity, restart policy, and replica count**,
  "reconciled-to-stay-up" (§4).

So `DeclaredTopology` could be **nothing more than the declared set of `Service`
workloads** the Captain authors as data, and convergence is **GitOps**: edit the
desired-state set, the `WorkloadBackend` reconciles each `Service` to its
`replica_count`, and `PendingTopologyApply` is the apply gate. No new engine, no
fourth "reconcile" word (already a taken symbol — below). The "fleet composition" is
just the declared set; "which `Service`s exist" is set membership the backend's
desired-state already expresses natively on Nomad/k3s, and the podman-degenerate
backend hand-rolls — *inside `Provisioning`*, not above it. This reading honors
*dissolve the concrete into the abstraction* and the unification trend.

**The hard question this reading must answer:** `WorkloadBackend` reconciles **one
workload's replicas at bring-up** (`RFC-declarative-workloads §3`, verbatim:
"reconciles the *execution environment* … at bring-up"). Does the *set membership*
(adding/retiring *which* standing role-instances exist, continuously, as the fleet
drifts) fall out of "declare the set of `Service`s + apply," or is it a genuinely
different, standing concern the bring-up backend does not cover?

### Reading B — a new bounded context (the "distinct altitude" reading)

The four homonym fences (§5) show every near-neighbour owns a *different subject*,
and "fleet-of-workloads composition" is ungoverned. `WorkloadBackend` is **bring-up
of one workload**; this is a **standing control loop over the set**, Captain/Admiral
scoped, with a desired-state authoring concern (which Captains, officers, pools, per
fleet/mission) the `Workload` family does not model. **`FleetScope`** (the
multi-captain ownership boundary — each Captain owns one fleet's topology; the
Admiral observes across and authors new ones) is a new ownership concept
`Provisioning` has no seat for. Under this reading the concept is a CREATE — the
rarest decision — justified only if the spec-grep + RFC-grep return no owner (the
draft's grep covered `specs/`; this RFC adds the RFC-grep: only OBSOLETE
`RFC-provisioning` named it).

### What the council must pin

1. **Ownership:** does `Provisioning` OWN fleet-composition convergence, or only the
   realization of each member? If it owns it, this is a sub-context and the concepts
   transcribe into `provisioning.md`. If not, it is a new context with its own doc.
2. **Canonical resolver:** is "converge actual → desired" **one** resolver
   (`WorkloadBackend`, fed a richer desired-state) or **two** (a fleet-set reconciler
   *above* the per-workload backend)? Two resolvers of one verb is the split-brain
   the statute exists to prevent.
3. **Is "desired count" net-new** or is it `ServiceSpec.replica_count` already? If
   the latter, Reading A strengthens sharply.

The Captain's read (non-binding, pre-council) tilted toward **Reading A with one
honest gap** — the *standing set-membership control loop* over time. **The council
inverted this** (§8): the "gap" is decisive, because the loop's authoritative input
(`ActualTopology`) is structurally outside `Provisioning`'s dependency cone — so it
cannot be a sub-concept of `Provisioning`. Reading B, under a THIN-context constraint.

---

## 5. Anti-drift — the homonym fences (hold under either reading)

"Topology" and "reconcile" are overloaded here; these fences are load-bearing
regardless of the §4 statute:

- **The per-brief team `Topology`** (`seed/topologies/*.json`; `brief.rs`) — the
  role-graph that processes ONE brief: roles + a `message_graph`, spawned
  **transiently per brief**, carrying **no count** (each role appears once). The
  declared topology here is the **standing fleet composition** with counts. Same
  word, different subject — the primary split-brain to prevent.
- **`reconciler.md` (the brief-FSM reconciler, #1354)** — an absence-telemetry safety
  engine over in-flight briefs; its desired state is a *brief's* next FSM
  transition. This concept's desired state is the *fleet's composition*. Shared word,
  no shared machinery.
- **`reconciliation_loop.md` (spec → code)** — converges *code* toward the *spec
  namespace* (coder = actuator, graph-specs = oracle). This converges the *running
  fleet* toward the *declared topology* (executor = actuator, running set = oracle).
- **`WorkloadBackend` (`RFC-declarative-workloads`)** — reconciles **one workload's**
  execution environment at bring-up. This reasons about the **set** of workloads. (§4
  is precisely whether this fence is a bounded-context boundary or an
  intra-`Provisioning` altitude.)
- **`orchestration.md ## PendingTopologyApply`** — the per-project quiesce/apply
  *primitive* (park intake, drain, apply, release). It is the reconciler's safe-apply
  *mechanism*, **not** the reconciler. Sibling, not parent.
- **The per-brief `Executor::observe`/`list_runs`/reap** (`RFC-orchestration-substrate §10`,
  the Execution context, added 2026-06-20) — reads/terminates ONE known **brief's** container(s),
  keyed by the brief (`agentry.brief`/`agentry.agent` labels → `RunHandle`). This RFC's
  `ActualTopology` observe reads the standing-fleet running **SET** (`agentry.fleet`/`agentry.role`,
  headcount-out, **no brief**, `RunRef`-keyed — §9-H3). Same verb ("observe a running thing"), two
  oracles: a *brief* vs *the fleet*. §9-H3 verbatim: "the reaper is per-known-brief liveness, **NOT**
  a running-SET read." A future slice MUST NOT fold the per-brief reap onto this RFC's `FleetObserve`
  port — it would invert ownership (Execution depending on the reconciler's port) and conflate the
  two label vocabularies. **Realisation note:** the podman read of BOTH lands in the `execution-podman`
  adapter crate off one shared `podman ps` helper — this RFC's reconciler crate stays backend-neutral,
  consuming the `ActualTopology` observe port (H6), and the daemon root injects the `execution-podman`
  realisation; `RunRef` is this RFC's port-addressable handle (H4-b), distinct from the per-brief
  `RunHandle`.

**Symbol-collision note** (`RFC-declarative-workloads` Naming note): `Reconciler`,
`Executor`, `Provisioner`, `Orchestrator` are **already taken symbols**. Any
realized type must qualify (e.g. `TopologyReconciler`) or — under Reading A — avoid
a new "reconciler" symbol entirely and express the concern as declared
`Service`-set data the existing backend converges.

---

## 6. Net-new vs reuse

**Resolved by the §8 statute (Reading B, THIN):**
- **Reuse — as a CONSUMER (the THIN constraint, §8 R2/R3):** the `Executor` port
  (`dispatch`/`signal` — the actuator, run-to-completion); `PendingTopologyApply` (the
  apply gate); the `replicas: u32` count-concept as count-as-data vocabulary. The new
  context re-owns none of these, and MUST NOT re-mint a per-resource converge resolver —
  `Provisioner` already owns that, and re-minting is the `§17` split-brain.
- **Net-new (the genuinely-unowned trio + engine):** a `DeclaredTopology` aggregate
  (the fleet **set** of **role-spec-ref + headcount + lifecycle** members — NOT a set of
  `ServiceSpec`), an `ActualTopology` snapshot (the net-new observe-the-running-set
  surface), a rich `TopologyDiff` (net-new in its `surplus`/`mismatched` arms), and the
  `TopologyReconciler` engine. `FleetScope` deferred.

**This is exactly why the council ran before any slice:** the two readings transcribe
to *different owning specs*; choosing Reading A would have shipped a second reconcile
resolver one altitude up.

---

## 7. Open questions for the council

> **HARDENED — see §9.** The dry-run-coder pass (§9, 2026-06-20) resolved Q3/Q4/Q5/Q6,
> surfaced two prerequisites (§9-H2/H4) that gate the build, and corrected the §8 fence
> citation (§9-H1). Q1/Q2 are the §4 statute, already closed in §8.

1. **(Primary) The §4 statute** — sub-context of `Provisioning` vs new bounded
   context. Pin ownership, the canonical-resolver count, and whether "desired count"
   is net-new or `ServiceSpec.replica_count`.
2. **Set-membership vs replica-count.** Is converging *which* standing instances
   exist a different concern from converging *how many* of each? Does bring-up cover
   the former?
3. **`ActualTopology` source.** What *is* the registry/liveness surface read on each
   pass, and does it already exist (runner-liveness, `RFC-runner-liveness-contract`)
   or need authoring?
4. **`mismatched` / replace semantics.** Version/spec drift of a live instance —
   retire-then-spawn, or a backend-native rolling update (Reading A folds this into
   `WorkloadBackend` rollout policy)?
5. **`FleetScope` — design now or defer.** The multi-captain boundary is named for
   structural room; does the NOW contract need any of it, or is a per-fleet scope
   field sufficient?
6. **Invocation seam.** Confirm `PendingTopologyApply` is the apply mechanism under
   either reading and that the Captain-invoked → autonomous-loop transition needs no
   contract change.

---

## 8. Council resolutions (decided — supersede §4's open framing where they conflict)

**3-lens agent-team council, 2026-06-20.** Roster: `ddd-lens` (DDD / bounded-context),
`cleanarch-lens` (Clean-Arch / altitude), `rustsys-lens` (Rust-systems / structural
footprint). Deliberated via a shared task list + direct Mailbox challenge.

**Verdict: UNANIMOUS NEW-CONTEXT.** Opening split was 2 NEW / 1 SUB; `rustsys-lens`
opened SUB-CONTEXT and **flipped to NEW** after `cleanarch-lens`'s challenge landed —
converging all three on **one** structural reason (the strongest possible statute
footing). Fleet-composition convergence is **NOT** a `Provisioning` sub-context; it is
its own bounded context. **Transcribe to a new `specs/concepts/topology_reconciler.md`,
NOT `provisioning.md`.**

**R0 — The decisive boundary is the dependency cone + verb closure, NOT altitude.**
Altitude alone does not carry a context boundary — the `Baker` precedent
(`provisioning.md ## Baker`: a higher-cadence standing concern, a distinct *port*, yet
still `Provisioning` because its input — a declared `ImageManifest` — is in-cone and it
observes via a Provisioning-owned `ImageProbe`) proves a higher-altitude standing loop
*can* stay a sub-context. The test is: a context OWNS a concept iff (a) the concept's
**authoritative input is in the context's dependency cone** AND (b) its **actuation is
expressible in the context's verbs**. `TopologyReconciler` **fails both** for
`Provisioning`:
- **(a) Input out of cone.** Its actual-state oracle `ActualTopology` (the observed
  running set) is read from the running registry (`orchestrator-infra::runtime_registry`)
  and the reaper-liveness surface (`orchestrator-runtime::reaper_*`).
  `INV-provisioning-no-runtime-dep` (`provisioning.md:22`, arch-check-enforced,
  retire-when:never) bars every `provisioning*` crate from the daemon-runtime crates —
  **verified: none of the five `provisioning*` Cargo.tomls depend on infra/runtime**. A
  context whose own crates *cannot import* a concept's authoritative input cannot own
  the concept. **[Corrected by §9-H1: the fence as written bars `orchestrator-runtime`
  (the reaper running-set read) but NOT `orchestrator-infra` where `runtime_registry`
  sits; R0(a) re-grounds on the barred reaper surface and the fence is extended to
  `orchestrator-infra`. R0(b) is independently decisive.]**
- **(b) Verb out of closure.** `Provisioning`'s actuation vocabulary is monotone
  `ensure_*` (bring-into-existence). `TopologyDiff::surplus` (retire an over-count
  standing instance) and the observe-the-running-SET read have **zero analogue** —
  `Provisioning`'s own H1 self-disclaims: "owns no … running-state repair … assembles
  and verifies … *before* work runs" (`provisioning.md:9`). The reconciler **is**
  running-state repair of the standing fleet over time.

The dissent's strongest SUB pillars were checked against the tree and both fell: the
"`runtime_registry` gives `Provisioning` a seat" claim landed in the **fenced-out**
`orchestrator-infra`; and the "verify-battery is already a fleet-observe surface" claim
(`run_u1_all`) was refuted — it `read_dir`s runner **binary files** on a handed path
against a handed basis, never the running fleet.

**R1 — "Desired count" is NOT net-new; the RFC's earlier "new field" claim is
corrected.** `ServiceSpec.replicas: u32` is realized today (`provisioning-model/src/lib.rs:773`
— "the desired number of replicas the backend reconciles to keep up"); the whole
standing-workload kernel (`Workload = Service | Batch`, `RestartPolicy`, `Volume`,
`ContainerSpec`) is already in the `provisioning-model` leaf. Count-of-one-`Service` is
**reused**; what is net-new is **fleet-set-membership-over-time**, not the per-member
count. (Conceded by all three lenses; this is REUSE, not a SUB signal.)

**R2 — The genuinely-unowned (net-new) shapes are exactly four; everything else is
REUSE.** The new context OWNS only: `DeclaredTopology` (the fleet **set**, declared
*over the reused* `ServiceSpec`/`replicas` vocabulary + a per-fleet scope key),
`ActualTopology` (the net-new observe-the-running-set surface), `TopologyDiff` (net-new
specifically in its `surplus`/`mismatched` arms), and the `TopologyReconciler` engine
(`FleetScope` deferred). It **REUSES as a consumer** (arrow points down — fence-legal):
the `Executor` port (`dispatch`/`signal` — actuator), `PendingTopologyApply` (apply
gate), and `ServiceSpec`/`Workload` (declared vocabulary). It re-owns none of them. A
**new crate in the daemon-runtime cone** is required (so it *can* read the registry for
`ActualTopology`).

**R3 — THIN context (the dissent's structural lens, survived its flip — a hard
constraint on transcription).** The new context MUST be thin. It MUST NOT re-mint a
per-resource converge resolver — `Provisioning`'s `Provisioner`
(`ensure_* -> ConvergeOutcome`, idempotent `AlreadyConverged`,
`provisioning/src/lib.rs:980`) already owns per-resource actual→desired bring-up, and a
second one would be **the exact unbuilt scaffolding `RFC-declarative-workloads §17`
retired** (the `WorkloadBackend`/`BatchBackend` unification — "ceremony, not a
capability"). The reconciler converges the SET and **delegates per-member realization
to the executor**.

**R4 — Not a converge-verb split-brain.** Per-resource bring-up (`Provisioner`,
declared-resource oracle, monotone `ensure_*`) and set-convergence (`TopologyReconciler`,
observed-running-set oracle, includes retire-surplus) are **different verbs over
different oracles with different actuation** (the reconciler issues `dispatch`/`signal`
*intents*; it never mutates infra). Two resolvers of *different* verbs is not a
split-brain; reproducing per-resource bring-up (R3) would be.

**Statute:** **NEW-CONTEXT**, transcribed to its own `specs/concepts/topology_reconciler.md`,
bound by the THIN contract (R2/R3). Reading A is **rejected** on R0; its facts (R1, §17)
are conceded and fold in as the THIN constraints. No dissent remains.

**Still open (NOT in the council's charge — §7 carries them) before slices emit:** the
`ActualTopology` source surface (R0 located it in `runtime_registry`/`reaper_*` but did
not contract it), `mismatched`/replace semantics, `FleetScope` design-now-vs-defer, and
the invocation seam. These harden in a follow-up pass (or the implementation framing).
The §4 statute itself is closed.

---

## 9. Dry-run hardening pass (2026-06-20)

> **Superseded in part — operator lifecycle correction (2026-06-20).** H2's prereq-inference
> ("nothing runs standing → gated behind P2") and **H4's keep-alive half** ("the `Executor`
> can't keep-alive") rode an **unchecked long-lived-unit premise** and are **withdrawn**
> (H2's grounded fact and H4's *retire*-mechanic both survive — see H2, H4): agentry has no
> long-lived units. A role's lifecycle is a
> per-role **data field** (per-brief | context-bounded+auto-respawn); the existing
> run-to-completion `dispatch` is the *right* primitive; "staffed" is the reconciler
> **re-dispatching with handoff** on a context-threshold exit, not keep-alive. The
> reconciler is therefore **buildable on today's substrate** — re-cut in
> `specs/drafts/topology_reconciler.md`; root-cause in `feedback_self_confirming_assumption`.
> **H1, H3, H5, H6, H7 stand.** This pass is itself the cautionary case: an imported
> analogy about an unbuilt thing, which the premise-free tree could not contradict, so it
> survived four grounded agents — exactly the blind spot code-grounding cannot cover.

Four read-only dry-run coders — anti-bias-grounded with the coder-bias /
no-hardcoded-podman / declare-don't-express / actuated-loop memories injected (they
have no memory of their own) — dry-ran the four §7 areas against the tree. Verdicts:
**`ActualTopology` BLOCKED · `DeclaredTopology`+`TopologyDiff` IMPLEMENTABLE-WITH-NOTES ·
reconciler engine BLOCKED · placement+invocation IMPLEMENTABLE-WITH-NOTES.** The design
is sound; the pass's value is catching — before a single slice was written — that the
reconciler is **gated behind prerequisites that do not exist today**. Each coder also
flagged where its *naive default* would have drifted (reach for `podman ps`, re-mint a
resolver, add a field to `ServiceSpec`); those flags are the cfdb-fence inputs (H7).

**H1 — Statute correction: the §8 R0(a) cone fence does not bar `orchestrator-infra`.**
Verified: `INV-provisioning-no-runtime-dep` (`scripts/arch-check.sh:777`; `provisioning.md`)
bars `orchestrator-runtime/-observe/-fsm/-memory/-role-runtime` — **not**
`orchestrator-infra`, where `runtime_registry` sits. So R0(a)'s "provisioning* cannot
import ActualTopology's input" is not enforced as cited. **The statute HOLDS,
re-grounded:** (i) the running-set read the reconciler actually needs is the
reaper-liveness surface in `orchestrator-runtime` — which *is* barred; (ii) R0(b)
verb-closure is independently decisive. **Action:** extend
`INV-provisioning-no-runtime-dep` to bar `orchestrator-infra` (one-line fence change,
zero current violations — DRC verified — lands with the observe-surface slice) so the
premise is true in code.

**H2 — What runs today (grounded fact; the prerequisite *inference* is WITHDRAWN).** Every
container today is a per-brief `Batch` (coder + sidecar), labeled brief/role/agent
(`spawner/command.rs:129`); the Captain is a host Claude session; there is no
`agentry.fleet` label and no auto-respawn-to-headcount path (grep: none). That **fact**
stands and is load-bearing — it is exactly *why* the corrected model re-dispatches
run-to-completion `Batch` units rather than holding `Service` replicas. The original H2
*inference* — "nothing runs standing, so the reconciler is gated behind a
standing-`Service` realization path / P2" — **rode the withdrawn long-lived premise and is
withdrawn** (§9 banner; re-cut draft): re-dispatching `Batch` units to a headcount is
buildable on today's substrate.

**H3 — `ActualTopology` is a net-new backend-neutral observe PORT, not `runtime_registry`
(§7 Q3 resolved).** The named source is a process-local `HashMap<BriefId, ContainerHandle>`
— brief-keyed, no role/count/fleet identity, no enumeration; the reaper is per-known-brief
liveness, not a running-SET read; every running-set read in the tree is a podman-specific
`podman ps` shell-out (doctrine flag — agentry names no backend). **Resolution:**
`ActualTopology`'s source is a **net-new backend-neutral observe port** (read-only sibling
of `Executor`), shape `(fleet_scope, role_ref, spec_version) → live_count +
port-addressable handle`, **three-valued liveness** (`Uncertain` excluded from the
spawn-over decision — the #1559 double-spawn family one altitude up), realized per-backend
behind the boundary (the podman adapter shells `podman ps` over a net-new
`agentry.fleet`/`agentry.role`/version label set).

**H4 — `Executor` port: the keep-alive need is WITHDRAWN; a small retire need SURVIVES.**
The original H4 bundled two needs. **(a) start-and-return / keep a standing replica alive
— WITHDRAWN:** `dispatch` runs to completion (`executor/localpodman.rs:635`), and
run-to-completion is exactly the right primitive for a `Batch`-lifecycle role re-dispatched
to hold a headcount — no keep-alive verb is needed. **(b) retire a surplus instance the
reconciler did not spawn — SURVIVES:** `RunSignal` has only `Abort`→`kill(brief_id)` and
`RunHandle` is brief-keyed (`role_spec.rs:51`), so retiring an *observed* instance needs a
retire `RunSignal` variant + a port-addressable handle (carried by the H3 observe surface).
That is a **small** `RFC-orchestration-substrate` amendment — **NOT** a converge/ensure
method (that re-mints `Provisioner`, R3) and **not** a P2-scale gate; it co-lands with the
slice.

**H5 — `mismatched` drift-identity goes on the member-wrapper, not `ServiceSpec` (§7 Q4
resolved).** `ServiceSpec` carries `name` (stable — useless for drift) + an optional image
`Digest`. Adding a `version` field to `ServiceSpec` would violate THIN/R2 (a new field on
the reused vocabulary). **Resolution:** the drift token is a `version` on the
**`DeclaredTopology` member-wrapper** (mirroring the existing `VersionedRef` /
`AgentRole.version` pattern), leaving `ServiceSpec` untouched — or digest-as-version where
a digest is pinned. `mismatched → replace` emits retire+start *intents* (podman) or
declares desired and lets the backend roll (Nomad) — the rich diff stays backend-neutral;
the engine interprets per substrate. Also: split `surplus` (over-count of a *declared*
role) from a distinct `undeclared` arm (a live role with **no** declaration entry) — two
shapes the draft folded into one.

**H6 — Resolved by doctrine (the §7 items that did NOT become prerequisites):**
- **Crate home (Q6):** a new leaf crate (`topology-reconciler`) depending on
  `orchestrator-types` + the observe surface, **below** `orchestrator-runtime`, consumed
  by the daemon at its composition root; the engine takes its inputs (`Executor`, the
  observe read, `DeclaredTopology`) as **parameters** (no infra construction). Confirmed
  it cannot be a `provisioning*` crate.
- **Invocation (Q6):** `PendingTopologyApply` reused verbatim (`captain.rs:1860` quiesce
  request/release + `BriefSequencer` park/drain). The reconcile-and-converge pass runs
  **daemon-side** (the captain CLI holds no `Executor`). Net-new = the daemon-side
  reconcile entry. Captain-invoked→autonomous needs no contract change to the gate.
- **`FleetScope` (Q5):** **DEFERRED, safely.** `PendingTopologyApply.project: ProjectSlug`
  is already the per-fleet grain; a per-fleet scope key on `DeclaredTopology` suffices for
  NOW; the multi-captain future adds an ownership layer *above* an already-scoped set
  without reshaping the contract.

**H7 — The bias map (cfdb-fence inputs).** Each coder's "naive default → doctrine" flags
name the fences to land with the slices: a `podman` literal inside the reconciler crate;
a `Box<dyn Provisioner>` / `ensure_*` / `ConvergeOutcome` in the reconciler crate (the
re-mint); a new field on `ServiceSpec` (THIN violation); a synthetic `Brief` for a
standing member; `runtime_registry::kill` / `podman kill` direct from the engine
(backend-naming on the retire path).

**Sequencing (corrected — lifecycle model).** The reconciler is **buildable on today's
substrate**: there is no standing-`Service` prerequisite and no P2 gate. The real upstream
is small — (1) the net-new backend-neutral observe surface (H3, which also carries the
port-addressable handle); (2) a retire `RunSignal` variant (the surviving H4-(b) — a small
`RFC-orchestration-substrate` amendment that co-lands, not a gate); (3) the
`INV-provisioning-no-runtime-dep` fence extension (H1). The pure
`DeclaredTopology`/`TopologyDiff` headcount math (H5) is a leaf buildable now; the engine
converges by **re-dispatching run-to-completion `Batch` units** (handoff for
context-bounded) and retiring surplus. The two withdrawn gates — a standing-`Service`
realization path and an `Executor` keep-alive verb — were artifacts of the long-lived
premise (`feedback_self_confirming_assumption`).
