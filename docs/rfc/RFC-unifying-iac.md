# RFC: The Unifying IaC — decompose the burger into bounded contexts, recompose on a Reconciliation kernel

> **Status: DRAFT — Captain design input, awaiting council ratification.**
> Designed top-down from the domain intent, **not** by reforming the existing
> code or RFCs. On ratify, this supersedes the historical IaC RFCs and the two
> megaspecs (§7). The migration is tracked by `docs/iac-decomposition/`.
>
> The historical artifacts (`RFC-provisioning-bounded-context`,
> `RFC-declarative-workloads`, `RFC-uniform-workload-members`,
> `RFC-topology-reconciler`, `provisioning.md`, `spawner.md`, the
> `provisioning*` / `execution-podman` crates) are **historical intents** — the
> record of escaping podman-baked-everywhere, and evidence of *what behaviours
> are required*. They are the **migration source**, never the structural
> template.

## 0. Summary

Infrastructure-as-code is **one** pattern, not four phases: *declare the desired
world as data → observe actual → diff → converge → verify.* The current layer
sliced that loop **horizontally by phase** (an "all-converge" layer, an
"all-verify" battery of phase-letter checks `r1..d1`, a 1013-line `lib.rs`
fusing four contexts, two 50-heading megaspecs). Horizontal slicing forces every
resource's invariant to be written twice — once to *set* on converge, once to
*check* on verify — and makes nothing testable alone.

This RFC re-cuts the layer **vertically by bounded context.** Each context owns
one resource-kind's *entire* reconciliation loop with its **invariant defined
once** in the aggregate; all contexts conform to a shared **Reconciliation
kernel** (the recompose). Podman becomes one adapter behind ports, never a
concept above them. Each context is a hexagon by construction: you can bisect at
its port and test its rules with zero infrastructure.

## 1. Motivation — the burger, honestly

The layer works, but it is **un-modifiable**, and an un-modifiable substrate is
the gate on reviving the fleet (the fleet spawns *through* it).

The three burger symptoms:

- **Sliced by technical phase, not by concept.** `provisioning/` modules are
  named `r1 r2 r3 n1 m1 u1 i1 i2 d1` — a horizontal verify *battery*. "All the
  checks" in one place; "all the converge" in another; the model, the verify,
  the converge, and secrets all fused in one `provisioning/src/lib.rs`.
- **Invariant duplication → latent split-brain.** A redis instance's
  durability/eviction *policy* is set by the converge side and re-checked by the
  verify side — the **same rule expressed in two layers.** Any horizontal slice
  has this property for every resource.
- **The backend leaked everywhere first.** Podman was baked across the layer;
  the burger + the podman-insulation pass were the *necessary first move* to
  extract the adapter. That move is largely done — which is exactly why the
  contexts are now *visible* and can be cut cleanly.

The historical RFCs encode that escape (Image/Provision/Configure/Verify layers;
the WorkloadBackend unification that was then retired; the sidecar dissolve; the
topology-reconciler open statute). They are the record of the journey. The clean
target is designed below from the **domain**, not from them.

## 2. First principle — one pattern, vertical contexts

**IaC is the Reconciliation loop over a declared world.** Everything the fleet
needs — a store, a network, a search index, an image, a runnable workload, a
fleet of roles, a deployed build — is a **resource** with: a declared spec
(desired), an observed actual, a diff, a converge action, and invariants it must
hold.

Two moves:

- **Decompose** — one bounded context per resource-kind. Each owns its
  *declare + observe + diff + converge + verify* end to end, and **defines its
  invariant once.** Converge consults it to *set*; verify consults the *same*
  rule to *check*. The split-brain cannot form.
- **Recompose** — every context conforms to a shared **Reconciliation kernel**
  (§3): the same loop vocabulary and rich-outcome contract, naming no resource
  kind and no backend. The kernel is what makes nine contexts feel like one
  system instead of nine bespoke silos.

The test of a clean context: **bisect at its port.** Fake the port → test the
aggregate's invariant with no infra; contract-test fake + real adapter together.
Where you cannot bisect, the port is a veneer over legacy, not a context yet.

## 3. The Reconciliation kernel (the recompose)

The shared contract every context realises. Carried as **prose**, not signatures
— the kernel names a *vocabulary*, the contexts own the code:

- **Declared / Actual / Plan.** A context exposes its *declared* desired state
  (from the Desired-State model) and *observes* its actual; the kernel's `Plan`
  is the **rich diff** — per resource, one of *converged | absent | drifted |
  surplus* — never a `bool`. An empty plan **is** convergence.
- **Converge.** Apply the plan toward desired, **idempotently**: re-running a
  converged resource is a no-op (`AlreadyConverged`). Converge is *observe →
  diff → apply-if-diff*, never blind apply. Outcome is a rich enum
  (`Created | AlreadyConverged | Failed{located cause}`), never a `bool`.
- **Verify.** Observe actual and judge against declared, producing a rich
  `Verdict` (`Pass | Fail{expected, actual} | Degraded{reason}`). Verify is the
  **observe half of the same loop** — it consults the *same* invariant converge
  uses; it never re-derives it.
- **Stateless.** Actual is **always observed, never stored.** There is no
  `tfstate`; the declared world + a fresh observation is the only truth each
  pass (this is the historical "ActualTopology re-read each pass, never
  authoritative", generalised).
- **Backend-neutral, resource-neutral.** The kernel mentions no podman, no
  redis, no nomad. Continuous low-level plumbing convergence is *delegated* to
  the backend (a podman restart policy; a k3s loop) behind the port — the kernel
  never reimplements an orchestrator.

> **Open (Q1):** is the kernel a **literal generic trait/engine** (each
> aggregate implements a `Resource` contract) or a **shared vocabulary** each
> context realises in its own types? Over-unification is a real risk — Image is
> *build-once-pin*, Store is *ensure-running*, Topology is *headcount-converge*;
> forcing them into one generic mold may be speculative generality. The kernel
> is presented here as the **minimum shared vocabulary + outcome contract**; the
> council decides how much is literal code. See §8.

## 4. The bounded contexts (the decompose)

| Context | Ubiquitous language | Aggregate(s) | Port(s) | Invariant owned (once) |
|---|---|---|---|---|
| **Desired-State** *(shared kernel, pure data)* | the declared world | `DesiredState` + every spec | — | declarations well-formed |
| **Reconciliation** *(core, behaviour kernel)* | declare→observe→diff→converge→verify | `Plan`, `Verdict`, outcomes | — | idempotence; empty diff = converged |
| **Image** | base, packages, digest, smoke | `Image` (manifest→built+pinned) | `ImageBuilder` | a binary that can't link there is never installed |
| **Substrate** | store policy, isolation, reachability, health | `Store`, `Network`, `Search` | `StoreControl` / `NetworkControl` / `SearchControl` (+ observe) | store policy; store isolation (separate stores); DNS; health |
| **Secret** | reference, resolution, redaction | `Secret` (ref→resolved) | `SecretStore` | never carry a bare value |
| **Workload** | container-unit, mounts, env, entrypoint, probes | `Workload` (intent→runnable) | — (render is pure) | substitute, never infer (legality) |
| **Execution** | run, await, signal, observe | `Run` (workload instance) | `Executor` | a run is observable + abortable |
| **Topology** *(apex control loop)* | declared fleet (role×count×lifecycle), actual, diff, intents | `Topology` | `LivenessSource` (+ Execution) | headcount held by re-dispatch, not infra keep-alive |
| **Release** *(version/provenance gate)* | deploy basis, runner-SHA, daemon marker, single-instance | `Release` (basis→verified-live) | (reads marker + lock) | the live build *is* the declared basis; exactly one daemon |

Per-context notes:

- **Desired-State** is the lingua franca: pure data, zero logic, the one thing
  every context shares. Resource identity/naming is declared or derived here
  deterministically (so observe can match actual to declared) — not scattered as
  adapter constants (the burger's `ContainerNaming`).
- **Image** is *build-time*, lifecycle build-once + version-bump. Its verify
  (digest match + in-image smoke) is the observe half of the same context, not a
  separate "battery" entry.
- **Substrate** groups the durable backing services. Whether it is **one
  context with three aggregates** or **three contexts** is council's call (Q2).
  The clean lean is one context (shared "durable backing service" language),
  three aggregates each owning their own invariant.
- **Secret** is a supporting context consumed by Substrate + Workload converge;
  the resolved value is a redacted token, never a bare string, never in the
  declared model.
- **Workload** is the *render* seam — the anti-corruption translation from the
  role/brief domain into a runnable unit. Pure (no I/O). Substitute declared
  data; never infer structure. Its verify is volumes-materialised /
  member-probes / intra-unit-wiring.
- **Execution** runs a `Workload` on a backend via the `Executor` port.
  **Agent-spawn is execution of an agent workload** — it folds here unless the
  council finds a distinct invariant (Q3).
- **Topology** is the Reconciliation loop at *fleet* scope: declared roles ×
  headcount × lifecycle → observe actual from liveness/registry (not the
  Executor — it is not fleet-aware) → diff → dispatch/retire intents to
  Execution. Headcount is held by *re-dispatch*, never an infra keep-alive.
- **Release** is the version/provenance gate hidden in the burger as the "U1/D1
  prelaunch checks": is the live build the declared basis (runner-SHA +
  daemon-marker), and is exactly one daemon up. Distinct from Substrate — code
  version, not backing services (Q4 confirms it as its own context).

## 5. The verticals (the use-cases)

Each vertical is an application service that runs the Reconciliation loop over
one context's aggregates via ports — **the same verb at different granularity.**

| Vertical | Drives ← consumes | Trigger → outcome |
|---|---|---|
| **Bake** | Image | declared image-classes → built-inside-target + smoke + minted+pinned digest |
| **Provision** | Substrate ← Secret | declared substrate → converge (network → stores → search), idempotent |
| **Verify-substrate** | Substrate | declared substrate → observe → verdict (policy / isolation / DNS / health) |
| **Render** | Workload ← Image, Secret | intent (role+brief) → substituted `Workload` (+ volume/probe/wiring verify) |
| **Execute** | Execution ← Workload | `Workload` → run on backend → await / observe / signal |
| **Reconcile-topology** | Topology ← Execution, Liveness | declared fleet → observe → diff → dispatch/retire intents (the loop) |
| **Redeploy** | Release ← Bake, Provision, Verify | atomic version bump → bake-if-changed → converge → verify substrate + release → relaunch |

Verify is **both** the observe-half of a converge vertical *and* a standalone
use-case (an operator can verify without converging). Cross-vertical
preconditions exist — Execute requires the Workload's Image present; Redeploy
sequences Bake → Provision → Verify (Q5/§9).

## 6. The dependency flow + the hexagon property

```
        composition root (binary) — selects backend by substrate_class, wires adapters
                 │ instantiates
   ┌─────────────┼───────────────────────────────────────────────┐
   ▼ verticals (Bake / Provision / Verify / Render / Execute / Reconcile / Redeploy)
   │   orchestrate aggregates through PORTS only
   ▼ domain contexts (Image, Substrate, Secret, Workload, Execution, Topology, Release)
   │   each defines its PORTS (ImageBuilder, *Control, SecretStore, Executor, LivenessSource)
   ▼ Reconciliation kernel + Desired-State model      ← innermost; names no backend
   ▲
   └── adapters (podman, keepassxc, http, redis-client) implement ports — outermost, depend inward
```

The dependency rule points strictly inward. The **composition root** (the
binary) is the only place that names a concrete backend; it selects by the
declared `substrate_class`. Every context is a hexagon: **bisect at the port.**
Podman is one `Executor` / `*Control` adapter; a `NomadExecutor` consuming the
same `Workload`/`RoleSpec` would require no change inside any context.

## 7. Relationship to the historical artifacts (supersession)

On ratify, this RFC is the authoritative IaC design. The historical artifacts
are absorbed, not deleted in place — the migration is the insulation ledger's
job (reap → carve-by-move → isolation-test → fence, one context at a time,
**no orphans**).

| Historical artifact | Disposition |
|---|---|
| `RFC-provisioning-bounded-context` | superseded; Image/Provision/Verify intents absorbed into Image + Substrate contexts |
| `RFC-declarative-workloads` | superseded; render seam → Workload context; WorkloadBackend (already retired) stays retired |
| `RFC-uniform-workload-members` | absorbed; "every member a uniform container" is a Workload + Execution property |
| `RFC-topology-reconciler` | superseded; its model becomes the Topology context (Q4 open statute resolved by §4) |
| `provisioning.md` (50 headings) | split into per-context concept docs (Image, Substrate, Secret, Workload, Reconciliation) |
| `spawner.md` (Spawner+Executor+adapter) | split into Execution (port) + Execution-podman (adapter); spawn folds into Execution |
| `provisioning/` phase-letter modules `r1..d1` | re-homed into their owning context's verify, invariant co-located with converge |

## 8. Open questions for council

- **Q1 — kernel: literal trait or shared vocabulary?** How much of Reconciliation
  is enforced generic code vs a conformance contract each context realises.
  Over-unification risk is real (§3). *Lean: minimum shared vocabulary +
  outcome contract; not a god-trait.*
- **Q2 — Substrate granularity (was CB-1).** One context (Store/Network/Search
  aggregates) or three contexts. *Lean: one context, three aggregates.*
- **Q3 — Execution absorbs Spawn? (was CB-2).** Is agent-spawn a distinct context
  or execution of an agent workload. *Lean: folds into Execution.*
- **Q4 — Release as its own context.** Confirm version/provenance is distinct from
  Substrate. *Lean: yes, own context.*
- **Q5 — inter-resource dependency + ordering.** Does the order
  (network→stores→search; bake→provision→verify) live as **declared
  dependencies** (a DAG, terraform-style) or **hardcoded in each use-case**?
  *Lean: hardcoded in the use-case for v1; declared dependencies only if a second
  backend forces it.*
- **Q6 — cadence/actuation.** Per context: one-shot (Bake, Provision at boot),
  standalone-invokable (Verify), or continuous/event-driven (Topology). Who
  triggers each, and is Topology a standing loop or Captain-invoked?
- **Q7 — the outer boundary.** Where IaC ends and the daemon/orchestration that
  *consumes* it begins — Render (consumes role+brief) and Execute/Spawn (feeds
  brief lifecycle) straddle the seam. The RFC must draw the line cleanly.

## 9. What's missing / risks (think-out-loud)

Captured candidly so the council inherits the gaps, not a false "complete":

- **Observability/events have no home yet — and this is load-bearing.** The
  burger's one real asset was *crystallised fences + directives + observable
  events at every spawn*, and it "got mangled." The clean design must place
  event/trace emission as an explicit **cross-cutting concern** (a decorator
  around the verticals, or domain events the kernel collects) — *not* leak it
  into every aggregate. This is probably the highest-value missing piece.
- **Partial-apply semantics.** When a converge half-applies (network up, store
  failed), the model is **forward-converge** (idempotent re-run), no rollback —
  IaC convention. Needs stating, not inventing.
- **Cross-vertical preconditions.** Execute needs the Image present;
  Reconcile-topology needs Substrate up; Redeploy sequences several. Are these
  modelled as explicit preconditions (typed gates) or left to the use-case's
  ordering? (relates to Q5.)
- **Resource identity/naming ownership.** Observe-matches-declared requires a
  stable identity per resource. Asserted here as a Desired-State concern
  (declared/derived deterministically); needs a concrete rule.
- **Secret rotation.** Resolution is modelled; rotation (a changed secret →
  reconverge the store) is likely out of scope v1 — flag, don't silently drop.
- **Host/fleet multiplicity.** Single-host v1 vs the multi-host backend (the
  historical #728 tail) and per-fleet topology. Scope decision for the council.
- **The unmodeled-premise check.** Per `feedback_self_confirming_assumption`:
  the Reconciliation-kernel premise (a universal declare/observe/diff/converge
  pattern) is grounded in the IaC domain definition + the ratified actuated
  control-loop model — *not* imported by analogy from k8s/terraform. If any
  context's lifecycle resists the loop (Q1), that is a signal to weaken the
  kernel, not to force the context.

## 10. Decision log (this draft)

- **Decided:** IaC is one Reconciliation loop, sliced vertically by bounded
  context; invariant owned once per aggregate; kernel names no backend;
  stateless reconcile (no stored actual); podman one adapter behind ports.
- **Decided:** Release is surfaced as a first-class context (was buried as
  U1/D1).
- **Deferred to council:** Q1–Q7 + the §9 gaps.
- **Method:** this is the Captain's clean design input; the council (agent-team,
  §2b) hardens it into the ratified RFC; the ratified RFC then transcribes to
  per-context `specs/concepts/` + cfdb fences; the insulation ledger carves one
  context at a time.

## 11. Council ledger

_Empty — to be filled by the ratifying agent-team council (challenge → refute →
converge; contested-item resolutions recorded here)._
