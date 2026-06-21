# IaC use-case catalog (loop pass 2) — all roadmap files

Harvested 2026-06-21 by four read-only sweeps across **all seven** roadmap files
(`current-the-agentry-way` P2–P5, `next-self-extending-fleet`,
`next-next-admiral-captain-hierarchy`, `next-next-legacy-rescue-track`,
`intelligence-substrate-design`, `role-boundary-cut`, `twelve-factor-conformance`).

The stress test (the loop's question): **does each use-case reduce to "a declared
member reconciled through the one agnostic backend," or does it need a bespoke
path the topology-centric design can't express?** Use-cases that don't reduce are
the **STRESS** rows — the pass-2 council agenda. This catalog frames that agenda;
the council rules it (recorded in `RFC-unifying-iac.md ## 14`).

## Clean baseline (confirmed — no stress)

These reduce cleanly to declared-member-via-agnostic-backend (pass-1 + this
sweep): **bootstrap** (reconcile from empty), **spawn-a-brief** (a `per_brief`
member), **scale** (headcount re-dispatch), **retire** (surplus → retire intent),
**redeploy** (members drift on new image digest), **verify topology**
(FleetObserver + invariants), **diagnostic crew** (per-brief members), **standalone
substrate bootstrap + self-verify**. The agnostic-backend acid test (NomadExecutor
consuming the same `Member`) holds for all of these.

## The stress classes (the pass-2 council agenda)

The ~15 STRESS use-cases collapse into **six classes**. The recurring resolution
is the pass-1 BF-1 ruling *generalizing*: most "stress" is **control plane that
consumes IaC**, not IaC — it resolves by being *outside* the boundary, consuming a
seam. The genuinely-new architectural findings are **Class F (role-type)** and
**Class G (the seam must be first-class)**.

### Class A — control plane / intent / pure-data that *consumes* IaC
Doctrine-amendment (spec edits, not infra), lesson-maturation + the
intelligence-substrate valuation (pure data, no execution), officer-verdict
recording (daemon FSM write-path), kill-switch/replay (operator control-plane),
memory tiers, smart-feedback projection, critical-problem escalation, the
Captain→spec→code enforcement seam, and brief-lifecycle itself (UC-6, already
BF-1). **Emerging resolution:** all *outside* IaC; they consume the trace/event
stream + the Executor port + the declared topology. → **P2-BF-1**.

### Class B — triggering / scheduling / QoS
`routine.tick` cron (UC-8), `fleet.idle` (UC-9), QoS lane reservation / B11 (UC-12),
parallel-variant dispatch (N3), scheduled archival (UC-20). **Emerging
resolution:** the topology declares *what*; *when* and *who-dispatches* and
*resource-arbitration* are **control plane**. Member **lifecycle**
(`context_bounded+respawn`) is IaC; **triggering** is not. Open: is the scheduler
itself a declared member (sidecar) or the orchestrator's native periodic job? →
**P2-BF-2**.

### Class C — multi-fleet / Admiral altitude
Admiral spawns Captains (UC-10), cross-Captain trace aggregation (UC-11),
cross-fleet resource contention (UC-12), multi-Captain topology scoping.
**Emerging resolution:** multi-fleet is a **composition above** per-fleet
topology; the IaC unit stays one-fleet / one-topology / one-agnostic-backend;
multi-cluster = N backends; the Admiral is a control-plane actor, not a new IaC
concept. → **P2-BF-3**.

### Class D — parameterized members + placement (the agnostic-backend stress)
Per-target-repo **toolchain images** (heterogeneous foreign codebases, legacy
rescue), per-engagement **mounts** (rescue writes the target_repo tree), LLM
annotation MCP/credential wiring (intelligence), and **multi-host placement**
(UC-21 NomadExecutor: locality/affinity the `Member` model lacks; UC-22 the
FleetObserver/Executor identity must unify). **Emerging resolution:** additive
*modeling depth* — new `MemberCharacteristics` arms + **Render parameterizing
from brief payload** + **Image bake-variability per target** + an optional
**placement characteristic** adapters interpret (podman ignores unsupported, with
a warning; Nomad honors). This is the one class that genuinely *extends* IaC, and
it's additive, not structural. → **P2-BF-4**.

### Class E — runtime topology mutation / self-extension
The self-extending fleet authoring its own roles; doctrine amendments flowing into
the next dispatch. **Emerging resolution:** the declared topology is *data*; IaC
reconciles whatever is declared, whoever authored it (human Captain or a fleet
officer); self-extension authorship + safety is **control plane** (governance).
IaC handles a mutating declared topology natively. → **P2-BF-5**.

### Class F — role-type taxonomy *(new finding)*
The harvesters repeatedly hit a gap: the `Member` model carries **lifecycle**
(`per_brief`/`service`/`context_bounded`) but no **role-type** distinction —
**worker** (Coder/Reviewer: solve a problem), **curator** (Archivist /
Intent-Indexer / News-Poller: maintain external state), **evaluator** (Lesson
Council: emit verdicts), **bridge** (Gateway: external-channel adapter). Each has
a different liveness/side-effect profile. **Council question:** does the `Member`
model need a role-type, or is role-type **irrelevant to IaC** (all are containers;
type is an intent-layer concept) — i.e. IaC sees lifecycle only, and worker-vs-
curator is the control plane's distinction? → **P2-BF-6**.

### Class G — the seam must be first-class / daemon-as-stateless-reducer *(new finding)*
Every Class-A consumer reaches IaC through "the trace stream as a universal event
bus" — which the harvesters flag is **implicit infrastructure, not in the hexagon
spec.** And multi-host failover (UC-23) needs the daemon to be a **stateless
reducer** over a durable event log (12-factor I4). **Emerging resolution:** the
IaC↔control-plane **event seam must be a first-class IaC contract** — IaC *emits*
a declared, durable event stream (member created / liveness / exited / signalled),
and the control plane (brief-lifecycle, dreaming, officers, admiral, kill-switch,
failover) is purely a *consumer/reducer* of it. This is the keystone that makes
all of Class A resolve cleanly. → **P2-BF-7** (subsumes the observability-decorator
from pass-1 §10).

## Pass-2 boundary findings (the council rules these)

| # | Question | Lean (council decides) |
|---|---|---|
| **P2-BF-1** | Class A: is "outside IaC, consuming the seam" the right home for every control-plane/intent/data consumer? | yes — generalize BF-1 |
| **P2-BF-2** | Class B: is triggering/scheduling/QoS control-plane (IaC stays declare→reconcile)? Scheduler = member or orchestrator-native? | control-plane; scheduler = orchestrator-native where possible, else a declared service member |
| **P2-BF-3** | Class C: does per-fleet Topology + one agnostic backend hold across N fleets, with multi-fleet as composition above? | yes; Admiral is control-plane, not IaC |
| **P2-BF-4** | Class D: are parameterized members + placement additive (characteristics + Render-from-payload + Image-variability + placement arm), not structural? | yes — additive modeling depth |
| **P2-BF-5** | Class E: does IaC reconcile a *mutating* declared topology natively, authorship/safety being control-plane? | yes |
| **P2-BF-6** | Class F: does `Member` need a role-type, or is role-type intent-layer-only (IaC sees lifecycle only)? | **genuinely open** |
| **P2-BF-7** | Class G: make the IaC event seam a first-class contract (IaC emits; control-plane reduces); does this hold for failover (stateless reducer)? | yes — keystone |

**Loop status: CONVERGED (pass 2).** The pass-2 council ratified P2-BF-1..7
(`RFC-unifying-iac.md ## 14`), no residual dissent. The thesis (topology center,
agnostic backend, one reconcile) **holds across the entire roadmap** — every
use-case resolves cleanly. The resolutions were *boundary-drawing* (what's IaC vs
control plane, now crisp) + *additive modeling depth* (Class D — placement via the
existing `Locality`) + *two first-class additions* (the two-stream event seam in
`topology-ports`; the no-role-type ruling). **No use-case structurally breaks the
design.** Residue is transcription (per-hexagon `specs/concepts/` + cfdb fences)
and the carves C1–C7 — not a pass 3.
