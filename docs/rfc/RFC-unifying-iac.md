# RFC: The Unifying IaC — decompose the burger into isolated hexagons, recompose through verticals

> **Status: DRAFT — Captain design input, awaiting council ratification.**
> Designed top-down from **what agentry must do** (the roadmap use-cases),
> folding the **behavioural intents** of the historical RFCs — *not* by reforming
> the existing code or taking the RFCs as the structure. On ratify, this
> supersedes the historical IaC RFCs and the two megaspecs (§8). Migration is
> tracked by `docs/iac-decomposition/`.
>
> **There is no shared core.** An earlier draft proposed a "Reconciliation
> kernel"; that is exactly where every context would mix into a ball-of-cheese.
> Killed. Reconciliation survives only as a **discipline each hexagon follows on
> its own** (§3). Hexagons are **independent, isolated, testable**, and talk only
> through **port abstractions** so they are agnostic to real infra. The
> recomposition happens in the **verticals** (the use-cases), not a core.

## 0. Summary

Infrastructure-as-code is **one recurring shape** — *declare desired → observe
actual → diff → converge → verify* — applied independently to each thing the
fleet needs. The current layer sliced that shape **horizontally by phase**
("all-converge", an "all-verify" battery of phase-letter checks `r1..d1`, a
1013-line `lib.rs` fusing four contexts). Horizontal slicing writes each
resource's invariant twice and makes nothing testable alone.

This RFC re-cuts the layer into **independent hexagons, one per resource-kind.**
Each hexagon owns its resource's *entire* loop, with its **invariant defined
once**, and depends only on **port abstractions** (so podman/keepassxc/http are
swappable adapters, and the hexagon is testable with none of them). The shape is
shared as a **discipline**, never a module. The hexagons are **recomposed** by
the **verticals** — the use-cases the roadmap asks for — wired at the composition
root.

## 1. Motivation — the burger, honestly

The layer works but is **un-modifiable**, and that gates fleet revival (the fleet
spawns *through* it).

- **Sliced by technical phase, not concept.** `provisioning/` modules `r1 r2 r3
  n1 m1 u1 i1 i2 d1` are a horizontal verify *battery*; converge lives
  elsewhere; model + verify + converge + secrets fuse in one `lib.rs`.
- **Invariant duplication → latent split-brain.** A store's durability/eviction
  policy is *set* by converge and *re-checked* by verify — the same rule in two
  layers. Every horizontal slice has this for every resource.
- **The backend leaked everywhere first.** Podman was baked across the layer; the
  burger + podman-insulation were the *necessary first move* to extract the
  adapter. Largely done — which is why the contexts are now visible and cuttable.

The historical RFCs and the roadmap are not the structure to reform — they are
the **intent** to fold (§2.5).

## 2. First principle — one shape, many isolated hexagons

**IaC is the reconciliation shape applied per resource.** Everything the fleet
needs — an image, a store, a network, a search index, a runnable workload, a
fleet of roles, a deployed build — is reconciled by the *same five-step shape*,
but each in **its own hexagon** with its own language and invariant.

- **Decompose** — one hexagon per resource-kind. Each owns *declare + observe +
  diff + converge + verify* end to end, defines its invariant **once** (converge
  consults it to set; verify consults the *same* rule to check), and exposes only
  **ports** for I/O. A hexagon imports no other hexagon's adapter and no backend.
- **Recompose — through verticals, not a core.** The use-cases (§5) are thin
  application services that thread hexagons **via their ports at the composition
  root.** That is the only place hexagons meet. There is no shared engine they
  all call into.

The shape is a **discipline** (§3) — a convention each hexagon implements in its
own types, enforced per-context by graph-specs — so the system feels consistent
**without** a module everyone depends on. Consistency by convention, not by
coupling.

**The test of a hexagon: bisect at its port.** Fake the port → test the
invariant with zero infra; contract-test fake + real adapter. If you cannot
bisect, it is a veneer over legacy, not a hexagon.

### 2.5 Intent provenance — where the design is anchored (not thin air)

Every hexagon and vertical traces to a **roadmap use-case** (the WHAT) and folds
the **behavioural intent** of the historical RFCs (the required behaviours). The
RFCs are mined for behaviour, never for structure.

| Vertical (use-case) | Roadmap intent (the WHAT) |
|---|---|
| Bootstrap substrate | `current-the-agentry-way.md` P1: *"a standalone substrate that bootstraps + self-verifies with no daemon and no briefs"* |
| Redeploy | P1: *"the redeploy ceremony"* — SHA-fenced, atomic, stop-the-world version bump |
| Verify substrate | P1: *"a deep behavioral verify battery as a hard gate"* (the #1268/#1270/#2004 scars) |
| Spawn (Execute) | the fleet-revival premise: the fleet *spawns through* the substrate, *observable events at every spawn* |
| Reconcile topology | RFC-topology-reconciler §2 / P2 #475: Captain-invoked apply now, autonomous per-fleet later |
| Multi-host | P1 #728: NomadExecutor — the acid test that the Execution port is backend-agnostic |

| Hexagon | Folded RFC behavioural intent |
|---|---|
| Image | RFC-provisioning-bounded-context §5 — glibc-safe full bake; "a binary that can't link there is never installed"; digest pinning (I1/I2) |
| Substrate | RFC-prov-bc §6/§9 — converge the durable substrate; store policy + **three-store isolation** + DNS + health |
| Secret | RFC-prov-bc §6.1 — resolve at apply-time; `requires_auth` is declared, the value never is; never carry a bare value |
| Workload | RFC-declarative-workloads §6 + RFC-uniform-workload-members — substitute-never-infer; every member a uniform declared container |
| Execution | RFC #722 / spawner.md — the backend-agnostic `Executor` port; run/await/signal/observe; #728 multi-host |
| Topology | RFC-topology-reconciler §2 — `DeclaredTopology`/`ActualTopology`/`TopologyDiff`; headcount by re-dispatch, not infra keep-alive |
| Release | RFC-daemon-marker-promotion + the U1/D1 prelaunch gate — the live build *is* the declared basis; exactly one daemon |

## 3. The reconciliation shape (a discipline, not a module)

Each hexagon independently realises the same five steps **in its own types**:

- **Declare** — read its slice of the Desired-State model (pure data).
- **Observe** — read actual through its **observe port** (never stored; actual is
  re-observed each pass — no `tfstate`).
- **Diff** — a rich value per resource (*converged | absent | drifted | surplus*),
  never a `bool`. Empty diff = converged.
- **Converge** — apply toward desired through its **converge port**,
  **idempotently** (re-running a converged resource is a no-op). Converge is
  observe→diff→apply-if-diff, never blind apply.
- **Verify** — judge actual against declared, a rich `Pass | Fail | Degraded`,
  consulting the **same invariant** converge uses.

What is **shared**: the *shape* (these five steps), the *law* (idempotence,
statelessness, rich-not-bool outcomes, backend-neutrality), and the per-context
graph-specs heading-ladder that enforces it. What is **not shared**: any code.
Each hexagon owns its own outcome types (`BakeOutcome`, `ConvergeOutcome`, its
own `Verdict`); they *rhyme* by discipline but do not couple through a common
enum or a common engine. **This is the deliberate refusal of a kernel** — a
shared core is where unlike lifecycles (Image is build-once-pin; Store is
ensure-running; Topology is headcount-converge) would melt together.

## 4. The hexagons (independent, port-abstracted, testable)

| Hexagon | Language | Aggregate(s) | Port(s) — its only I/O | Invariant owned once |
|---|---|---|---|---|
| **Desired-State** *(shared data, not a hexagon)* | the declared world | `DesiredState` + every spec | — | declarations well-formed; resource identity declared/derived |
| **Image** | base, packages, digest, smoke | `Image` | `ImageBuilder` | a binary that can't link there is never installed |
| **Substrate** | store policy, isolation, reachability, health | `Store`, `Network`, `Search` | `StoreControl` / `NetworkControl` / `SearchControl` (each split observe vs converge per ISP) | store policy; **store isolation**; DNS; health |
| **Secret** | reference, resolution, redaction | `Secret` | `SecretStore` | never carry a bare value |
| **Workload** | container-unit, mounts, env, entrypoint, probes | `Workload` | — (render is pure) | substitute, never infer |
| **Execution** | run, await, signal, observe | `Run` | `Executor` | a run is observable + abortable; **backend-agnostic** (Nomad/k3s with no hexagon change) |
| **Topology** | declared fleet (role×count×lifecycle), actual, diff, intents | `Topology` | `LivenessSource` (+ the Execution port) | headcount held by re-dispatch, not infra keep-alive |
| **Release** | deploy basis, runner-SHA, daemon marker, single-instance | `Release` | (reads marker + lock) | the live build *is* the declared basis; exactly one daemon |

Granularity still council's, not mine: **Substrate** as one hexagon (three
aggregates) vs three hexagons (Q1); **Execution** absorbing agent-spawn vs a
distinct Spawn hexagon (Q2); **Release** confirmed distinct from Substrate (Q3).
Each hexagon, whatever the cut, must satisfy the bisect test.

## 5. The verticals (recomposition — the roadmap use-cases)

Each vertical is a thin application service threading isolated hexagons through
their ports at the composition root. Anchored to §2.5's roadmap use-cases.

| Vertical | Threads (← consumes) | Trigger → outcome |
|---|---|---|
| **Bootstrap substrate** | Secret → Substrate, Verify | declared substrate → converge (network→stores→search) → self-verify, **no daemon, no briefs** |
| **Bake** | Image | declared image-classes → built-inside-target + smoke + minted+pinned digest |
| **Verify substrate** | Substrate | declared substrate → observe → verdict (policy/isolation/DNS/health) |
| **Render** | Workload ← Image, Secret | intent (role+brief) → substituted `Workload` (+ volume/probe/wiring verify) |
| **Spawn / Execute** | Execution ← Workload | `Workload` → run on backend → await/observe/signal, **observable events** |
| **Reconcile topology** | Topology ← Execution, Liveness | declared fleet → observe → diff → dispatch/retire intents |
| **Redeploy** | Release ← Bake, Substrate, Verify | atomic version bump → bake-if-changed → converge → verify substrate + release → relaunch |

Verify is **both** the observe-half of a converge vertical *and* a standalone
use-case (verify without converging is converge stopped before apply).

## 6. The dependency flow + the hexagon property

```
        composition root (binary) — selects backend by substrate_class, wires adapters
                 │ instantiates + wires ports
   ┌─────────────┼───────────────────────────────────────────────┐
   ▼ verticals (Bootstrap / Bake / Verify / Render / Spawn / Reconcile / Redeploy)
   │   the ONLY place hexagons meet — thread them through ports
   ▼ hexagons (Image · Substrate · Secret · Workload · Execution · Topology · Release)
   │   independent; each defines its own ports + owns its invariant once
   ▼ Desired-State model (pure data)        ← the only shared thing; zero logic
   ▲
   └── adapters (podman, keepassxc, http, redis-client) implement ports — outermost, depend inward
```

No hexagon depends on another hexagon, on a shared engine, or on a backend. The
**composition root** is the only place a concrete backend is named (selected by
declared `substrate_class`). Each hexagon is a hexagon by construction: **bisect
at the port.** `NomadExecutor` consuming the same `Workload` would change nothing
inside any hexagon — that is the §2.5 multi-host use-case made a structural test.

## 7. Why this is not just the burger re-stacked

The burger unified *downward* into shared layers (one battery, one converge
path) and duplicated invariants across them. This unifies *by discipline*: the
shape is shared as a **convention**, the invariant lives **once per hexagon**,
and recomposition is **upward into verticals**, never downward into a core. The
only shared artifact is pure data (Desired-State). That is the difference between
a clean system and a ball-of-cheese with a "kernel".

## 8. Relationship to the historical artifacts (supersession)

On ratify, this is the authoritative IaC design; the historical artifacts are
**folded** (behaviour absorbed) and migrated by the insulation ledger (reap →
carve-by-move → isolation-test → fence, one hexagon at a time, **no orphans**).

| Historical artifact | Disposition |
|---|---|
| `RFC-provisioning-bounded-context` | folded; Image/Provision/Verify intents → Image + Substrate hexagons |
| `RFC-declarative-workloads` | folded; render seam → Workload hexagon; the (already retired) WorkloadBackend stays retired |
| `RFC-uniform-workload-members` | folded; uniform members = a Workload + Execution property |
| `RFC-topology-reconciler` | folded; model → Topology hexagon (its §4 open statute resolved by §4 here) |
| `provisioning.md` (50 headings) | split into per-hexagon concept docs |
| `spawner.md` (Spawner+Executor+adapter) | split into Execution (port) + execution-podman (adapter) |
| `r1..d1` phase-letter modules | re-homed into their owning hexagon's verify, invariant co-located with converge |
| roadmap P1 Provisioning / cluster G | the use-case anchor (§2.5); structural-home prose folded, not its layering |

## 9. Open questions for council

- **Q1 — Substrate granularity.** One hexagon (Store/Network/Search aggregates)
  or three. *Lean: one hexagon, three aggregates.*
- **Q2 — Execution absorbs Spawn?** Agent-spawn a distinct hexagon or execution
  of an agent workload. *Lean: folds into Execution.*
- **Q3 — Release as its own hexagon.** Confirm version/provenance distinct from
  Substrate. *Lean: yes.*
- **Q4 — inter-resource ordering.** Declared dependency-DAG vs hardcoded per
  use-case. *Lean: hardcoded per vertical for v1; DAG only if a 2nd backend
  forces it.*
- **Q5 — the outer boundary.** Where IaC ends and the orchestration that
  *consumes* it begins. Candidate clean cut: **at the `Executor` port** — Image +
  Substrate + Secret + Workload-model + the Executor port are IaC; Topology /
  Release / per-brief Spawn are the *control plane* that consumes IaC. Unresolved;
  sizes the whole scope.

## 10. What's missing / risks (think-out-loud)

- **Observability/events have no home yet — the load-bearing gap.** "Observable
  events at every spawn" (§2.5) is agentry's actual asset and it got mangled. It
  is cross-cutting; it must NOT leak into every aggregate. Candidate: a
  **decorator around the verticals** (the recomposition layer, where threading
  already happens) emitting domain events each hexagon returns in its rich
  outcome — keeping hexagons pure. Highest-value unresolved piece.
- **Teardown / lifecycle** (member-guard, teardown-urgency, the agent event-loop,
  Topology's context-bounded *handoff*) is underspecified — deliberately, since I
  refused to ground in legacy. The §11 behaviour-inventory closes this.
- **Partial-apply = forward-converge** (idempotent re-run, no rollback — IaC
  convention). State, don't invent.
- **Secret rotation** likely out of scope v1 — flag, don't silently drop.
- **Host/fleet multiplicity** — single-host v1 vs the #728 multi-host tail.

## 11. Method — the behaviour inventory closes the top-down risk

Designing top-down risks **dropping a required behaviour** only the legacy
encodes. The reconciliation: a **behaviour-inventory pass** lists *what* the
legacy + RFCs do (smoke-fence, three-store isolation, SHA freshness, handoff,
teardown urgency, event emission) as a **coverage checklist**, and each hexagon
must cover its line. The historical artifacts as a *coverage test*, never a
structural template. This runs before the council so the ratified design is
provably complete.

## 12. Decision log (this draft)

- **Decided:** no kernel/shared core; reconciliation is a per-hexagon discipline;
  hexagons independent + port-abstracted + bisect-testable; recompose through
  verticals at the composition root; stateless reconcile; podman one adapter.
- **Decided:** design anchored in roadmap use-cases (§2.5) + folded RFC intents.
- **Decided:** Release surfaced as a first-class hexagon.
- **Deferred to council:** Q1–Q5 + the §10 gaps.
- **Next:** the §11 behaviour inventory, then the agent-team council (§2b) that
  ratifies this into the RFC → per-hexagon `specs/concepts/` + cfdb fences → the
  insulation ledger carves one hexagon at a time.

## 13. Council ledger

_Empty — to be filled by the ratifying agent-team council._
