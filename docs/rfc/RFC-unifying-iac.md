# RFC: The Unifying IaC — topology-centric: declare a topology, converge it by interacting with an orchestrator

> **Status: DRAFT — Captain design input, awaiting council ratification.**
> Designed top-down from **what agentry must do** (the roadmap use-cases),
> folding the **behavioural intents** of the historical RFCs — not reforming the
> code, not taking the RFCs as structure. On ratify, supersedes the historical
> IaC RFCs + the two megaspecs (§8). Migration tracked by `docs/iac-decomposition/`.
>
> **Two anti-patterns are designed out:**
> 1. **No shared core.** An earlier draft proposed a "Reconciliation kernel" —
>    the ball-of-cheese where every context mixes. Killed. Reconciliation is a
>    **discipline each hexagon follows on its own** (§3), never a module.
> 2. **No conflation of substrate-provisioning with container-orchestration.**
>    agentry IaC is **topology-centric** (§2): one declared topology of roles,
>    converged by interacting with an orchestrator. A "Substrate" context
>    separate from "Topology"/"Execution" was the conflation — dissolved.

## 0. Summary

**agentry IaC = declare a desired *topology* of roles, and converge the running
topology to it by interacting with an *orchestrator*.** Every container — a redis
service, a coder agent, a verifier — is a **member** of that topology: a role
with declared **characteristics** (image, mounts, env, resources, network,
probes) and a **lifecycle** (service | per-brief | context-bounded+respawn). The
orchestrator (Nomad/Swarm/k8s; podman degenerate) **manages the members'
lifecycle and characteristics**; agentry is the **controller** that declares and
reconciles, never the imperative container-manager.

The current layer buried this under a horizontal burger (a phase-letter verify
*battery* `r1..d1`, a 1013-line `lib.rs`, two megaspecs) **and** under a false
split between "provisioning a substrate" and "orchestrating containers." This RFC
re-centers on the topology and re-cuts the layer into **independent hexagons**
that each own one concern behind **port abstractions**, recomposed by the
**reconcile-the-topology** vertical.

## 1. Motivation — the burger + the conflation, honestly

The layer works but is un-modifiable, and that gates fleet revival (the fleet
*is* the topology being converged).

- **Sliced by technical phase, not concept** — `r1..d1` battery; converge
  elsewhere; model+verify+converge+secrets fused in one `lib.rs`.
- **Invariant duplication** — a store's policy is *set* by converge and
  *re-checked* by verify: the same rule in two layers.
- **The conflation** — "provision the substrate (redis/net/meili)" was modelled
  as a different activity from "execute a container" from "manage the fleet." In
  an orchestrator they are **one activity**: declaring members of a topology and
  letting the orchestrator realize them. The split is the burger one altitude up.
- **The backend leaked everywhere first** — podman baked across the layer; the
  burger + podman-insulation extracted the adapter. Largely done — which is why
  the topology is now visible as the real center.

## 2. First principle — the topology is the center

**One declared topology; one reconciliation; one orchestrator seam.**

- **The topology is the desired state.** A set of **members**, each a **role** =
  a declared container with **characteristics** + a **lifecycle** + a
  **headcount**, plus topology-level resources (the network) and cross-member
  invariants (the three stores are isolated). Authored as **data** by the
  Captain — agentry is a runner, not a composer.
- **A member's realization is the orchestrator's job.** agentry issues
  backend-neutral **intents** (ensure / scale / retire) and **observes** actual,
  both through one **Orchestrator port**. Nomad/k8s manage lifecycle natively;
  podman is the degenerate single-host adapter. agentry **names no backend above
  the port** and reimplements no orchestrator.
- **Reconcile is the verb.** Declared topology vs observed actual → rich diff
  (per member: *converged | missing | surplus | drifted*) → intents. Bootstrap,
  spawn-a-brief, scale, retire, redeploy are all **triggers of the same
  reconcile**, differing only in what changed in the declared topology.
- **No substrate/execution/topology split.** redis + meili are
  **service-lifecycle members**; agent roles are **batch / context-bounded
  members**. Same management path; the difference is a **lifecycle
  characteristic**, not a context.

Decompose into independent hexagons (each owns one concern, behind ports);
recompose through the reconcile vertical at the composition root. The
reconciliation *shape* is a shared **discipline** (§3), never a shared module.

**The test of a hexagon: bisect at its port.** Fake the port → test the rule
with zero infra; contract-test fake + real adapter.

### 2.5 Intent provenance — where the design is anchored (not thin air)

Every hexagon/vertical traces to a **roadmap use-case** (the WHAT) and folds the
**behaviour** of the historical RFCs (mined for behaviour, never structure).

| Vertical (use-case) | Roadmap intent |
|---|---|
| Reconcile topology (bootstrap / spawn / scale / retire) | `current-the-agentry-way.md` P1 *standalone substrate bootstraps + self-verifies, no daemon, no briefs*; RFC-topology-reconciler §2 *Captain-invoked apply now, autonomous per-fleet later* |
| Redeploy | P1 *the redeploy ceremony* — SHA-fenced, atomic |
| Verify topology | P1 *a deep behavioral verify battery as a hard gate* |
| Spawn (= reconcile a per-brief member) | the fleet *spawns through* the substrate, *observable events at every spawn* |
| Multi-host | P1 #728 NomadExecutor — the acid test that the Orchestrator port is backend-agnostic |

| Hexagon | Folded RFC behavioural intent |
|---|---|
| Topology | RFC-topology-reconciler §2 — `DeclaredTopology`/`ActualTopology`/`TopologyDiff`; headcount by re-dispatch; lifecycle a per-member data field |
| Orchestrator (Executor) | RFC #722 / spawner.md / RFC-orchestration-substrate — backend-agnostic intents + observe; *stand on giants, name no backend*; #728 multi-host |
| Render | RFC-declarative-workloads §6 + RFC-uniform-workload-members — substitute-never-infer; every member a uniform declared container |
| Image | RFC-prov-bc §5 — glibc-safe bake; "a binary that can't link is never installed"; digest pinning |
| Secret | RFC-prov-bc §6.1 — apply-time resolution; `requires_auth` declared, value never; never a bare value |
| Release | RFC-daemon-marker-promotion + U1/D1 — the live build *is* the declared basis; exactly one daemon |
| (member invariants) | RFC-prov-bc §9 — store policy, **three-store isolation**, DNS, health: characteristics/invariants of service-members, verified in reconcile |

## 3. The reconciliation shape (a discipline, not a module)

Each hexagon realises the same steps **in its own types**: declare (read its
slice of the topology) → observe (through its observe port; **never stored** —
re-observed each pass, no `tfstate`) → diff (rich, never `bool`; empty = converged)
→ converge (through its port, **idempotently**) → verify (judge actual vs
declared, consulting the **same** invariant converge used).

Shared: the *shape*, the *laws* (idempotence, statelessness, rich-not-bool,
backend-neutrality), and per-context graph-specs enforcement. **Not** shared: any
code. Each hexagon owns its own outcome types; they rhyme by discipline, never
couple through a common enum or engine. That refusal is the whole point — a
shared core is where unlike lifecycles melt into cheese.

## 4. The hexagons (independent, port-abstracted, testable)

| Hexagon | Role | Aggregate(s) | Port(s) — its only I/O | Invariant owned once |
|---|---|---|---|---|
| **Topology** *(the core)* | the declared fleet + reconcile loop | `Topology`, `Member` (role: characteristics + lifecycle + headcount), `TopologyDiff` | the **Orchestrator** port (below) | a declared topology converges to a rich diff; headcount by re-dispatch, not infra keep-alive; cross-member invariants (store isolation, the three-endpoint separation) |
| **Orchestrator** *(the seam — "Executor orchestrates containers")* | issue intents + observe actual, backend-agnostic | — | implemented BY adapters: `ensure`/`scale`/`retire`/`observe` | backend-neutral; a `NomadExecutor` consuming the same `Member` changes no hexagon |
| **Render** | role + brief → a topology `Member` | `Member` spec (pure) | — (render is pure) | substitute, never infer |
| **Image** *(build-time)* | produce the pinned images members reference | `Image` | `ImageBuilder` | a binary that can't link there is never installed |
| **Secret** | resolve + redact member secrets | `Secret` | `SecretStore` | never carry a bare value |
| **Release** | the version/provenance gate | `Release` | (reads marker + lock) | the live build *is* the declared basis; exactly one daemon |

Notes:
- **Topology** owns the member model. A **member's lifecycle** (`service` |
  `per_brief` | `context_bounded`) is a **data field**, not a subtype hierarchy —
  redis (`service`) and a coder (`per_brief`) are the same kind of member with
  different lifecycle data. **Service-member type-characteristics** (redis policy,
  meili health endpoint) + **cross-member invariants** (store isolation, the
  state/sccache/test three-endpoint separation, DNS) live here and are verified
  during reconcile. This is where the old "Substrate" dissolves.
- **Orchestrator** is the port the Topology converges through; podman /
  Nomad / Swarm / k8s are adapters. It is the *only* infra seam. It both **acts**
  (intents) and **observes** (actual topology) — a real orchestrator is
  fleet-aware; the podman adapter lists by label.
- **Render / Image / Secret / Release** are independent supporting hexagons the
  reconcile vertical consumes; none depends on another or on the orchestrator.

Still council's: whether **Render** folds into Topology or stays a peer (it is
pure → cheap to keep separate + testable); whether **Release** is its own hexagon
(lean: yes); the exact member-type characteristic schemas.

## 5. The verticals (recomposition — reconcile-the-topology + supports)

| Vertical | Threads (← consumes) | Trigger → outcome |
|---|---|---|
| **Reconcile topology** *(the central verb)* | Topology ← Orchestrator (+ Render for new members) | declared topology → observe → diff → ensure/scale/retire intents. **Bootstrap = reconcile from empty; spawn-a-brief = reconcile + a per-brief member; scale/retire = headcount change.** |
| **Verify topology** | Topology ← Orchestrator | declared topology → observe → verdict (members realized; policy/isolation/DNS/health) |
| **Bake** | Image | declared image-classes → built-inside-target + smoke + minted+pinned digest |
| **Render** | Render ← Image, Secret | role + brief → substituted `Member` (+ volume/probe/wiring verify) |
| **Redeploy** | Release ← Bake, Topology, Verify | atomic version bump → bake-if-changed → reconcile (members drift on new image/basis) → verify topology + release → relaunch, SHA-fenced |

The roadmap's separate-looking use-cases collapse into **modes of one reconcile**
— the clean expression of decompose + recompose: many triggers, one verb, one
orchestrator seam.

## 6. The dependency flow + the hexagon property

```
        composition root (binary) — selects orchestrator adapter by substrate_class, wires ports
                 │
   ▼ verticals (Reconcile / Verify / Bake / Render / Redeploy)  — recompose here, via ports only
   ▼ Topology (core) ── consumes ──> Orchestrator port ;  consumes Render / Image / Secret / Release
   │   each hexagon independent; owns its invariant once; depends on NO other hexagon's adapter
   ▼ declared topology = pure data (Member specs)        ← the only shared thing; zero logic
   ▲
   └── adapters (podman / Nomad / Swarm / k8s ; keepassxc ; image-builder) implement ports — outermost, inward deps
```

The composition root is the only place a backend is named (by declared
`substrate_class`). `NomadExecutor` consuming the same `Member` changes nothing
inside any hexagon — the §2.5 multi-host use-case as a structural test.

## 7. Why this is not the burger re-stacked

The burger unified *downward* into shared layers (one battery, one converge path)
and split *sideways* (substrate vs execution vs topology). This unifies *by
discipline* (shape shared as convention; invariant once per hexagon) and
*around the topology* (one declared fleet, one reconcile, one orchestrator seam),
recomposing *upward* into the reconcile vertical. The only shared artifact is
pure data. That is the difference between a clean system and a ball-of-cheese.

## 8. Relationship to the historical artifacts (supersession)

On ratify, this is authoritative; the historical artifacts are **folded**
(behaviour absorbed) and migrated by the insulation ledger (reap → carve-by-move
→ isolation-test → fence, one hexagon at a time, **no orphans**).

| Historical artifact | Disposition |
|---|---|
| `RFC-topology-reconciler` | **promoted to the core** — Topology hexagon; its §4 open statute (new context vs facet) resolved: topology *is* the center of IaC |
| `RFC-provisioning-bounded-context` | folded; substrate → service-members of the topology; Image §5 → Image hexagon; verify §9 → member-invariant verification |
| `RFC-declarative-workloads` | folded; render seam → Render hexagon; `Workload` → a `Member` spec; WorkloadBackend stays retired |
| `RFC-uniform-workload-members` | folded; uniform members = the member model itself |
| `provisioning.md` / `spawner.md` megaspecs | split into per-hexagon concept docs |
| `r1..d1` phase-letter modules | re-homed as member-type verifications inside reconcile |

## 9. Open questions for council

> **RATIFIED 2026-06-21 (§13).** The council resolved BF-1..BF-5 across all four
> lenses with no residual dissent. The genuine boundary questions below are
> closed; the non-BF design points (Render hexagon-vs-facet; reconcile
> cadence/invocation) carry forward to transcription, not as pass-1 blockers.

- **Q1 — member-type characteristics.** How service-member specifics (redis
  policy, meili health, DNS) are modelled as `Member` characteristics +
  verified — one generic `Member` with a typed characteristics enum, or
  per-type member schemas. (Avoid re-introducing a "Substrate" context by the
  back door.)
- **Q2 — Render: hexagon or a facet of Topology?** *Lean: peer hexagon (pure,
  cheaply isolated + tested).*
- **Q3 — Release as its own hexagon.** *Lean: yes — version/provenance is
  distinct from member realization.*
- **Q4 — reconcile cadence/invocation.** Captain-invoked now vs a standing loop;
  per-fleet autonomy later (the topology-reconciler §2 invocation seam).
- **Q5 — RESOLVED:** the boundary is **not** "cut at the Executor port." Topology
  is the center of IaC; the Orchestrator/Executor is the interaction seam *within*
  IaC; substrate dissolves into members. (The conflation is closed.)

The behaviour inventory sharpened the agenda — the full council list is
`docs/iac-decomposition/BEHAVIOUR-INVENTORY.md ## Boundary findings` (BF-1..BF-5).
Most important, **BF-1 refines Q5's other edge:** the per-brief **reaper +
lifecycle driver** today *fuses* IaC-execution (container liveness, orphan/runaway
kill, reattach) with **brief-lifecycle** (budget, FSM walk, verdict). The clean
cut: IaC owns container reconcile + liveness + orphan-retire + the trace events;
**brief-lifecycle sits *outside* IaC and consumes the trace stream** (published
language). That is where the outer boundary actually runs.

## 10. What's missing / risks (think-out-loud)

- **Observability/events — RESOLVED by the behaviour inventory.** The "mangled
  asset" is the **outcome-seam**: the split between the detach path (debug,
  verdict-from-event) and the sync path (info + `AgentExitAttribution`,
  external-kill diagnosis), over the **trace stream as a universal event bus**
  with permit enforced at trace-write. Its clean home is a **decorator around the
  reconcile/execute vertical** — hexagons stay pure and return domain events in
  their outcomes; the seam emits + attributes. See
  `docs/iac-decomposition/BEHAVIOUR-INVENTORY.md ## Cross-cutting`.
- **Member identity + drift detection.** Observe-matches-declared needs a stable
  member identity and a definition of "drifted" (image digest changed? env
  changed?). A Topology concern; needs a concrete rule.
- **Lifecycle realization per orchestrator. — RATIFIED → §16 (§2b council pass-4).** Lifecycle is a
  *hint* on the one reconcile mechanism (how to interpret an exit), not a process:
  `per_brief` = run-once, no re-dispatch; `context_bounded` = controller re-dispatch
  of a context-carrying successor (the handoff, not a backend restart); `service` =
  long-running. Transitions of the declaration are the control-plane's, outside IaC.
- **Partial-apply = forward-converge** (idempotent re-run, no rollback).
- **Secret rotation** likely out of scope v1 — flag, don't drop.

## 11. Method — the behaviour inventory closes the top-down risk

Designing top-down risks dropping a behaviour only the legacy encodes. The fix: a
**behaviour-inventory pass** — list *what* the legacy + RFCs do (smoke-fence,
three-store isolation, the three-endpoint redis separation, SHA freshness,
context-bounded **handoff**, teardown urgency, **observable events**, headcount
re-dispatch, `container_redis_url` override) as a **coverage checklist**; each
hexagon must cover its line. Historical artifacts as a *coverage test*, never a
template.

**DONE (2026-06-21)** — three read-only sweeps (provisioning crates / execution
+ topology modules / RFC + roadmap intents) folded into
`docs/iac-decomposition/BEHAVIOUR-INVENTORY.md`. **Verdict: no behaviour is
orphaned by the clean design** — every load-bearing behaviour maps to a hexagon
or a named cross-cutting seam. The residue is five boundary *questions*
(BF-1..BF-5), the council's agenda — not dropped behaviour.

## 12. Decision log (this draft)

- **Decided:** agentry IaC is **topology-centric** — declare a topology, converge
  by interacting with an orchestrator; containers are members (roles) whose
  lifecycle/characteristics the orchestrator manages; the Executor is the
  orchestrator-interaction port. Substrate dissolves into service-members.
- **Decided:** no kernel; reconciliation is a per-hexagon discipline; hexagons
  independent + port-abstracted + bisect-testable; recompose through the reconcile
  vertical; stateless; podman one adapter.
- **Decided:** Q5 (boundary) resolved; design anchored in roadmap use-cases +
  folded RFC behaviour.
- **Deferred to council:** Q1–Q4 + §10 gaps.
- **Ratified (§2b council pass-4, 2026-06-22):** the §10 lifecycle gap → **§16**
  (lifecycle is a *hint* on the single reconcile mechanism, not a process; transitions are
  the control-plane's); and cost governance → **§17** (spend ceilings + per-member LLM
  bounds are declared data IaC carries and verifies; the control-plane fires at the cap;
  `ac-verifier ≤ ~€3/month` done-gate). Both unanimous ACCEPT; precisions + the
  contested-item ruling in §18.
- **Next:** the §11 behaviour inventory (running), then the agent-team council
  (§2b) → per-hexagon `specs/concepts/` + cfdb fences → the insulation ledger.

## 13. Council ledger — ratified (pass 1, agent-team, 2026-06-21)

Four-lens agent-team (`ddd-boundary`, `clean-arch`, `solid`, `rust-systems`) over
a shared task list, cross-challenged via the Mailbox. First pass of the loop
(exit: every roadmap use-case resolves cleanly).

### Rulings

**BF-1 — brief-lifecycle is OUTSIDE IaC. RATIFIED (ddd + clean-arch + solid).**
IaC owns container reconcile + liveness + orphan-retire + the trace events;
`RunHandle` is the IaC aggregate root (reattach key). Brief-lifecycle (budget,
FSM, verdict) is a **conformist consumer of the trace stream** — it holds a
`RunHandle` as an opaque token, never a concept it owns ("budget/FSM/verdict" is
not IaC vocabulary).
- **Concrete violation (clean-arch):** `orchestrator-runtime/src/reaper_ports.rs:24`
  imports `execution_podman::spawner::container_name` (dep edge `Cargo.toml:34`)
  — an app-layer crate reaching into an adapter crate. **Fix:** move
  `container_name` (a pure `format!("agentry-{agent_id}")`) onto `RunHandle` in
  `orchestrator-types`; the reaper builds `RunHandle` from domain data. Severs the
  coupling with no semantic loss.
- **SRP corollary (solid):** `event_loop.rs`'s `timed_out` budget check +
  `compute_verdict` are brief-lifecycle concerns to extract; the event-loop's IaC
  job is run-container / pipe-events / attribute-exit. The verdict *from* events
  belongs to the consumer.

**BF-2 — one seam, narrow traits by concern. RATIFIED (synthesis of the one
contested item).** clean-arch argued ONE port (don't split Executor by
lifecycle); solid argued TWO+ (Executor + Provisioner have 0% method co-usage,
different change axes). **Resolution:** the "Orchestrator" is **one conceptual
backend seam, realized as narrow traits split by CONCERN, never by lifecycle** —
`Executor` (per-brief dispatch/await/signal/events/observe), `Provisioner`
(member converge: `ensure_*`), `FleetObserver` (fleet-wide observe, BF-4). One
podman adapter implements all three; a Nomad adapter implements each
independently. Honors clean-arch (lifecycle stays a `Member` data field — no
`ExecutorService`/`Batch` split) **and** solid (ISP-narrow, 0%-co-usage; no fat
port). Port purity confirmed clean (clean-arch: `Executor` signatures carry only
kernel/domain types). Acid test (solid): a Nomad adapter implements `Executor`
(dispatch→Job) without being forced to implement `Provisioner` (`ensure_redis`,
which Nomad may delegate to a service catalog) — the concern-split is what makes
the seam backend-agnostic.

**BF-3 — Separate Ways. RATIFIED (ddd).** Create-side (IaC `SecretSource`,
apply-time credential VALUE) and connect-side (`Config::load` connection
parameters) are linguistically distinct: no shared type, no shared port; they
reference the same kdbx artifact through independent paths — a **shared
non-secret convention** (path + keyfile + entry name = data, not code).
Connect-side is the Configuration context, OUTSIDE IaC.

**BF-4 — a `FleetObserver` port on Topology. RATIFIED (ddd + solid).**
`Executor.observe(handle)` is per-brief; `list_runs(scope)` is brief-scoped —
neither answers "how many instances of role X run?" A **`FleetObserver` /
`LivenessSource`** port returns `ActualTopology` (per-role counts + spec
versions), implemented by a label-registry adapter (podman label-scan; Nomad
job-status). Distinct from `Executor` — different question, different
granularity.

**BF-5 — generic `Member` + typed `MemberCharacteristics` enum. RATIFIED (solid;
ddd back-door concern addressed; rust-systems compile-cost).** `Member {
lifecycle, characteristics: MemberCharacteristics }`, the enum being
`Redis(RedisPolicy) | Meili(MeiliConfig) | Network(NetworkSpec) | Batch(BatchSpec)
| …`. New member type = a new variant (OCP), not a type hierarchy; the existing
`RedisPolicy`/`MeiliManifest`/`NetworkSpec` structs become the arms (structural
migration, no new types). **Back-door-Substrate guard:** Topology may
pattern-match on `MemberCharacteristics` **only for reconcile-ordering**
(network→stores→search); type-specific **realization** stays in `Provisioner`.

### Roadmap clean-resolution verdict (loop exit, pass 1)

All five P1 IaC use-cases resolve cleanly under the rulings (#6):
(1) standalone bootstrap — clean (needs BF-4); (2) SHA-fenced redeploy — clean
(Release owns the fence); (3) spawn-a-brief — clean (needs BF-1); (4) multi-host
NomadExecutor #728 — clean **iff BF-5 generic** (the structural proof BF-5 must
be generic); (5) verify topology — clean (needs BF-4). **One tension, resolved
in-pass:** the three-redis pairwise-distinct invariant (`r3.rs:33`) is
re-expressed as a topology-level predicate over members tagged with a declared
**`store_role` characteristic (state|sccache|test)** — a generic constraint, not
redis-specific knowledge; Substrate stays dissolved. **Verdict: pass 1 converges
clean for the IaC (P1) roadmap use-cases — no residue carried forward.** The
deltas are the ratified shapes above and the carve findings
(`docs/iac-decomposition/INSULATION-LEDGER.md`).

### Cross-check refinements (post-deliberation addenda)

- **BF-2 → consensus + an ISP follow-on.** clean-arch retracted its "one port"
  reading; the precise position (with solid + rust-systems) is one seam → narrow
  traits by concern. rust-systems confirmed object-safety in production
  (`Arc<dyn Executor>` at 14 call sites) and that merging would force
  `provisioning-podman` to take an `orchestrator-infra` dep it must not.
  **Follow-on (additive, not a gate):** the 6-method `Executor` has three caller
  profiles (observe-only: reaper/boot-resume; dispatch+await: execution driver;
  list_runs+signal: abort-sweep) — an observe-only `ContainerLivenessProbe`
  sub-trait removes the observe-only callers' coupling to five unused methods.
- **BF-1 → the adapter import is structurally *unnecessary* post-cut.** Once the
  reaper drives cleanup through the `Executor` port (`observe(&handle)`,
  `signal(&handle, Abort)`) using `RunHandle` values from the trace stream /
  `list_runs`, it never constructs a raw container name. Moving `container_name`
  onto `RunHandle` is the immediate severance; the deeper truth is that the
  derivation is a `RunHandle` property and the import was the scar of the fusion,
  not a need.
- **BF-4 → `LivenessSource` lives in Topology's own port family, NOT the shared
  kernel.** New sub-point in cross-check: rust-systems preferred
  `orchestrator-types` (ergonomics); clean-arch argued the kernel is shared by all
  hexagons, so a Topology-private port there invites accidental cross-hexagon
  coupling. **Ruling (clean-arch, bounded-context purity):** `LivenessSource`
  belongs to the Topology hexagon's port family; `Executor` stays a shared-kernel
  port (multi-consumer), `LivenessSource` is Topology's own (single consumer).
- **BF-5 → the enum is DATA in `provisioning-model`; Topology stays generic.**
  `MemberCharacteristics` lives in the model leaf (where `RedisPolicy` /
  `MeiliManifest` / `NetworkSpec` already live) — declared data, not a context.
  Topology consumes only the declared lifecycle + a generic `store_role`/kind tag
  for reconcile-ordering + cross-member invariants; **type-specific realization
  stays in the `Provisioner` adapter** (ddd-boundary's "generic at Topology
  altitude" satisfied). `SubstrateSpec`'s flat fields dissolve into `Vec<Member>`.

### Dissent register

- **BF-4 crate placement** — rust-systems preferred the kernel for ergonomics;
  ruled to Topology's port family on bounded-context purity. Non-blocking.
- **BF-5 open-set** — rust-systems: a typed enum forces a `provisioning-model`
  fork if member types ever become open-ended/third-party; the per-type schema
  would scale better there. Accepted as a bounded-set risk, not triggered by the
  current (closed) vocabulary; the exhaustiveness checker makes OCP a compile
  error meanwhile.
- No dissent on BF-1 / BF-3. BF-2 reached consensus after clean-arch's retraction.

### Spec-authoring notes (carried to transcription) — pass 1

- **`MemberCharacteristics` enum:** concrete named arms only — NO generic
  parameters or associated types (they break any vtable-returning trait). Carry
  the constraint in the `## MemberCharacteristics` concept doc.
- **`LivenessSource` port + `ActualTopology` / `MemberStatus` types** (none exist
  yet) pre-land in a **`topology-ports` crate** (Topology's own port family) that
  depends on `orchestrator-types` for kernel types. Dep chain
  `fleet-observe-podman → topology-ports → orchestrator-types` is acyclic
  (ADP/SDP clean). `Executor` stays in the kernel (multi-consumer);
  `LivenessSource` is Topology-private (single consumer). rust-systems' initial
  kernel-placement preference was retracted on cross-check — converged, no
  residual dissent.
- **BF-1 is a 5-site adapter-leak map** (3 fix categories); the full map + the
  carve sequence (C1–C5) lives in
  `docs/iac-decomposition/INSULATION-LEDGER.md ## Council-surfaced carve findings`.

## 14. Council ledger — pass 2 (roadmap stress-test)

Loop pass 2 stress-tests the ratified design against **every roadmap use-case**
(all seven files), framed by the agnostic-backend test: *does each use-case reduce
to a declared member reconciled through the one agnostic backend?* The use-case
catalog + the six stress classes are in
`docs/iac-decomposition/PASS2-USECASE-CATALOG.md`; the council rules **P2-BF-1..7**
below.

Four-lens agent-team (`ddd-boundary-2`, `clean-arch-2`, `solid-2`,
`rust-systems-2`), binding agnostic-backend test on every ruling. **Verdict: the
thesis (topology center, agnostic backend, one reconcile) holds across the entire
roadmap — no use-case structurally breaks it. The loop converges at pass 2.**

### Rulings

**P2-BF-1 — all Class-A consumers OUTSIDE IaC. RATIFIED (unanimous).** Every
control-plane / intent / pure-data consumer (brief-lifecycle, dreaming, officers,
admiral, kill-switch/replay, intelligence-substrate valuation, memory tiers,
escalation, the Captain→spec→code seam) speaks a different ubiquitous language
and is a **conformist consumer of the event seam**. **Conditional on P2-BF-7**
(clean-arch-2 sequencing): until the seam is explicitly typed, consumers couple
to per-brief agent events, not a typed IaC contract.

**P2-BF-2 — triggering/scheduling/QoS is control-plane; IaC never models time.
RATIFIED (unanimous after revision).** The topology declares *what*;
*when*/*who-dispatches*/*resource-arbitration* is control-plane; member lifecycle
is IaC. **The scheduler is *never* a declared Member** (clean-arch-2 revised,
accepting solid-2's SRP/ISP challenge: a `schedule` field would drag the
control-plane "when" into the innermost IaC layer, and a scheduled intent would
grow the `Executor` port a temporal dimension — losing backend-agnostic purity).
Two valid placements, both leaving the Member model with **zero temporal fields**:
orchestrator-native periodic job (Nomad periodic / k8s CronJob — the backend
schedules a `service` member), or a daemon cron-thread in the control plane
(podman fallback) that fires a reconcile by writing the declared topology. The
earlier `MemberCharacteristics::CronJob(schedule)` option is **withdrawn**.

**P2-BF-3 — multi-fleet = composition ABOVE per-fleet topology. RATIFIED
(unanimous).** The IaC unit stays one-fleet / one-topology / one-agnostic-backend;
N fleets = N independent topologies + N backends. The Admiral is a
**backend-opaque control-plane actor** holding `Vec<Arc<dyn Executor>>`, depending
only on the kernel `Executor` trait, never on a per-fleet adapter; each fleet's
composition root wires its own concrete adapter (orphan-rule + ADP clean,
object-safety confirmed at 14+ `Arc<dyn Executor>` sites). Multi-host failover
resolves **through the event seam** (Admiral observes "fleet down" via events),
never direct backend inspection.

**P2-BF-4 — parameterized members + placement: additive modeling depth.
RATIFIED.** Per-target-repo images + per-engagement mounts = **Render-from-payload**
(`VolumeSource::GitClone` already carries `target_repo`/`sha`/`branch`); pure
substitution, no new structure. Placement is the one genuinely-additive element:
**reuse the existing `Locality` enum** (`orchestrator-types/role_spec.rs:17`) as an
optional `placement: Option<Locality>` on the member spec (Option A — lower churn;
promote to a richer `PlacementSpec{locality, affinity}` only if Nomad/k8s affinity
surfaces). Placement is an **optional field the adapter interprets** (podman
ignores with a warning; Nomad honors) — ISP-clean (only the adapter consumes it),
**not** a `MemberCharacteristics` arm (it is cross-cutting, orthogonal to member
type). Render threads `Member.placement → RoleSpec.locality`.

**P2-BF-5 — runtime topology mutation handled natively. RATIFIED (unanimous).**
The declared topology is data; `PendingTopologyApply` (exists) is the control-plane
quiescence for safe application; IaC reconciles whatever is declared,
authorship-agnostic. No IaC change — "who changed it?" is irrelevant at IaC
altitude.

**P2-BF-6 — NO role-type on `Member`; role-type is intent-layer only. RATIFIED
(unanimous — the genuinely-open question, closed).** ISP/SRP/LSP/OCP (solid-2) +
the linguistic test and no-reconcile-ordering-gate (ddd-boundary-2) + dispatch-by-
image (rust-systems-2) all converge: lifecycle + characteristics already carry
every IaC-resolvable distinction (restart semantics → a `RestartPolicy` on
lifecycle; bridge exposure → a characteristics field). worker/curator/evaluator/
bridge are fleet-orchestration vocabulary owned by the control plane (`officer.md`
+ `seed/roles/*.json`). The gauntlet — *cite one IaC operation gated by role-type
rather than lifecycle* — went unmet.

**P2-BF-7 — first-class, two-stream event seam. RATIFIED (unanimous; keystone).**
IaC **emits**, control-plane **reduces**. **Two separate streams:**
`agentry:topology:events` (IaC: `MemberCreated | MemberLiveness | MemberExited |
MemberSignalled | MemberRetired`) separate from `agentry:brief:{id}:trace`
(per-brief agent NDJSON) — mixing them **poisons stateless-reducer replay**. The
`TopologyEvent` enum + a `TopologyEventWriter` (emit) port + a `TopologyEventReader`
(consume) port live in **`topology-ports`**, NOT the kernel. **Ownership principle
(the converged rationale):** the kernel holds *unowned* shared coordination
primitives (the agent `Event`, `RunHandle`, `Executor`); a **Published Language is
owned by ONE context** (IaC/Topology) even though many consume it, so it lives in
the owner's crate (`topology-ports`) and consumers depend inward on it — putting it
in the kernel would strip the ownership signal and invite non-IaC extension.
Symmetrically, brief-lifecycle's own `BriefEvent`/`BriefState` are **evicted from
the kernel** to a brief-lifecycle module. A new fleet-wide stream
`agentry:topology:events` (const `STREAM_TOPOLOGY_EVENTS` in `orchestrator-infra`,
on the appendonly state redis) carries `TopologyEvent`, distinct from the per-brief
`agentry:brief:{id}:trace`. The **pass-1 observability decorator** (RFC §10) is the single emit point;
hexagons stay pure (return domain events in their outcomes). **Stateless-reducer
failover** (UC-23): `fold(initial, topology_events) → ActualTopology`, replayed via
Redis `XREAD 0-0` over the appendonly state redis — no new infrastructure.

### The loop verdict

All ~23 roadmap use-cases (seven files) resolve cleanly. The stresses were
**boundary-drawing** (Classes A/B/C/E — the IaC↔control-plane line, now crisp) +
**additive modeling depth** (Class D — placement via the existing `Locality`) +
**two first-class additions** (the two-stream event seam; the no-role-type ruling).
**No structural break — the loop converges.** Residue is transcription
(per-hexagon `specs/concepts/` + cfdb fences) and the carves, not a pass 3.

### New carve / spec implications (→ INSULATION-LEDGER, transcription)

- **C6 — the two-stream event seam:** `topology-ports` gains `TopologyEvent`
  (`MemberCreated | MemberLivenessChanged | ContainerExited | ContainerSignalled |
  MemberRetired`) + `TopologyEventWriter` (emit) + `TopologyEventReader` (consume),
  beside `LivenessSource`. A new fleet-wide stream `agentry:topology:events` (const
  `STREAM_TOPOLOGY_EVENTS` in `orchestrator-infra`, on the appendonly state redis),
  distinct from `agentry:brief:{id}:trace`. The pass-1 observability decorator is
  the single emit point. `BriefEvent`/`BriefState` are **evicted from the kernel**
  to a brief-lifecycle module. Two cfdb fences land with the carve:
  `arch-ban-topology-event-in-kernel` + `arch-ban-brief-lifecycle-types-in-kernel`.
- **C7 — placement:** `placement: Option<Locality>` on the member spec (reuse the
  existing `orchestrator-types` enum — not a new type); the adapter interprets
  (podman warns, Nomad/k8s honor); Render threads it to `RoleSpec.locality`.
- **Spec-authoring (pass 2):** role-type stays OUT of `Member` (`officer.md` owns
  it); the `Member` model carries **no temporal field** (the scheduler is never a
  member — orchestrator-native or a daemon cron-thread).

### Dissent register (pass 2)

The council **fully converged — no residual dissent on any BF.** Two positions
sharpened into rulings during cross-check: (P2-BF-2) solid-2's "scheduler is never
a Member" became the ruling, clean-arch-2 withdrawing the `CronJob` characteristic
option; (P2-BF-4) Option A (reuse `Locality`) over Option B (a richer
`PlacementSpec`) — A-first, B only if Nomad/k8s affinity surfaces. P2-BF-7's
`topology-ports`-vs-kernel placement converged on `topology-ports` via the
ownership principle (a Published Language is owned by one context, even if many
consume it).

## 15. Council ledger — pass 3 (use-case re-identification, agent-team, 2026-06-21)

Pass 3 convened the four-lens agent-team (`clean_arch`, `ddd_boundary`, `solid`,
`rust_systems`) on the **enumerated, cited use-case register**
(`docs/iac-decomposition/PASS3-USECASE-REGISTER.md`, ~137 use-cases across all
seven roadmaps) — the deeper re-identification that re-opened the boundaries the
pass-2 class-level catalog had folded away (**CB-5..CB-12**). The council carried a
**standing mandate to revise the RFC entirely** if a shape aligned better with the
register's objectives O1–O7. It deliberated through the mailbox + a shared task
board, grounded every ruling against the real crate/spec tree, and **converged with
no residual dissent** (one realization sub-point left to the coder, below).

### Revision verdict

**The six-hexagon decomposition STANDS** (Topology core + the Orchestrator seam +
Render / Image / Secret / Release). No hexagon merged, added, split, or re-derived.
The clean-arch spine — topology center, one orchestrator seam, name-no-backend,
reconcile-as-discipline-not-module — survived the pass-3 stress untouched. The
mandate to revise was **exercised and declined on a sharp, unanimous argument:**
promoting either the event seam or tenancy to a *new* hexagon mints a crate with
**no independent adapter to bisect at** (a Tenancy hexagon has no adapter; an
event-stream hexagon's "adapter" is the `redis XADD` `orchestrator-infra` already
owns) — failing the methodology's bisect-at-the-port acceptance test (O2). The
Topology-owns-the-seam shape is the minimal acyclic decomposition; the two
promotions are **additive, realized within Topology**, not structural.

### Rulings (CB-5..CB-12)

**CB-5 — Event-stream taxonomy. RATIFIED (unanimous; the keystone of the pass).**
The IaC seam is **exactly `agentry:topology:events`** — the one stream IaC owns and
emits (member-lifecycle vocabulary only: `MemberCreated{image_digest}` |
`MemberLivenessChanged` | `ContainerExited{attrib}` | `ContainerSignalled` |
`MemberRetired`), a Published Language living in `topology-ports` (NOT the kernel —
the kernel has no import fence, so kernel placement would let non-IaC code extend
the IaC vocabulary). Emit/consume are two ISP-narrow ports (`TopologyEventWriter` /
`TopologyEventReader`, 0%-co-used by different actors). **Every other durable stream
is another context's, folded inward by consumers; IaC reads none of them:**
- `agentry:brief:{id}:trace` — control-plane (the `brief_state_stream` context); I1
  state + I2 escalation + I4 failover are facets of this one log.
- **The B8 governance / amendment WAL — a distinct `Governance` bounded context's
  Published Language** (signed, ordered, write-ahead: officer promotion, doctrine +
  memory-tier transitions). A *third* stream, control-plane-side; its signed-WAL
  contract must NOT bleed onto `topology:events`. One promotion writes B8 (the
  decision) **and** triggers `MemberCreated` on `topology:events` (the realization) —
  two events, two streams, never conflated.
- `agentry:verdicts` — control-plane (a reduction the intelligence substrate taps,
  already live). Per-role metrics (B6) — a control-plane cross-brief projection.
- **`InfraBlocker` — a HOMONYM split by referent** (the joint `ddd_boundary`+`solid`
  refinement; the register/roadmap conflated two things under one un-spec'd name).
  Discriminator = *which reducer changes*: (a) a substrate **FACT** (store
  unreachable / network gone) folds into `ActualTopology` → it is a `topology:events`
  event, IaC-owned; (b) the agent's **REPORT** ("my brief is blocked on infra") folds
  into `BriefState` → it rides `brief:trace`. The existing `EventKind::infra_blocker`
  (emitted from the role runtimes, budget-neutral) is referent **(b)** → `brief:trace`.
  Transcription: each referent is its **own type in its own crate** — the substrate
  fact as a `TopologyEvent` variant (e.g. `ContainerExited`/`MemberLivenessChanged`) in
  `topology-ports`, vs `EventKind::infra_blocker` in the brief-lifecycle module —
  fenced by the type+crate boundary, **never one type** (the same fence shape as
  `TenantId`/`target_repo`).

The single-concern invariant (TFC-15) is the dependency rule applied to streams:
each stream one concern, or stateless-reducer replay (`fold(initial, topology_events)
→ ActualTopology` via Redis `XREAD 0-0` on the appendonly state redis) is poisoned.

**CB-6 — Reconciler scope. RATIFIED (unanimous; the SRP keystone).** The Topology
hexagon's reconcile loop owns **container-headcount / characteristics convergence
ONLY.** The roadmap's fused "daemon reconciling" Reconciler welds four change-axes
(container reconcile + brief-FSM repair + registry-heal + terminal-monotonicity CAS)
— but this is a **homonym already separated at the spec layer**: `reconciler.md`
declares the brief-FSM Reconciler "part of the `brief_state_stream` bounded context,
NOT a new context." Brief-FSM / registry-heal / terminal-CAS are control-plane
reducers OUTSIDE IaC (the BF-1 line). `StaleTrace` reading `brief:trace` is correct
*for the brief reconciler*; wiring it into the Topology loop would give the topology
crate a Cargo-level dependency on the brief stream and collapse the CB-5 two-stream
line — **forbidden; a cfdb fence belongs here** (Topology reconcile crate ↛
`brief_state_stream`/`brief:trace`). The cut is free today — `topology:events` is
unbuilt, nothing to untangle.

**CB-7 — verify gate. RATIFIED (unanimous, code-adjudicated; also resolves the
pass-1 CB-1).** The binding ruling is the **boundary**, carried as prose intent (the
spec owns no code form): the whole-environment verify is **Provisioning-context-owned**
and owns **no new I/O boundary** — neither a fourth port nor a method on the converge
`Provisioner` (`provisioning/lib.rs:988` is converge-only `ensure_*`; a method would
fan the 5–6 per-resource probe observe-deps into the converge aggregate — an ISP fat
fan-in; a fourth port would proliferate the seam). It composes the **existing
per-resource observe ports** (`RedisProbe`/`NetworkProbe`/`MeiliProbe`/… →
`ProvisionCheck` → `derive_outcome` → `ProvisionVerdict`); the precise **code-form is
the coder's per `dialect.md`**. The shared converge↔verify invariant (redis-policy, …)
is **single-sourced** as a pure predicate in `provisioning-model`, set by `ensure_redis`
and judged in the probe-result `classify`/`evaluate` — RFC §3's "verify consults the
same invariant converge used" with no RFC §1 duplication. `FleetObserver` (fleet-wide →
ActualTopology) and `SubstrateProbe` (mid-flight single-container) stay distinct observe
surfaces. **This resolves the pass-1 CB-1 (layer-vs-resource):** the shared rule lives
with the RESOURCE (member-type); converge and verify consume it — not a separate
"all-verify" layer hexagon, not a duplicated rule.

**CB-8 — concurrency. RATIFIED.** Headcount is a Member characteristic (IaC converges
it — one responsibility); reservation/preemption is QoS (control-plane decides the
target headcount per lane). A preemptive kill goes through the existing `Executor`
`signal`/`retire` port; adding a temporal/QoS dimension to the port would lose
ISP-narrowness (the P2-BF-2 "no schedule on the port" mirror). No new method.

**CB-9 — declared kill-switch. RATIFIED.** The kill-switch is a topology-level
**declared field** (desired headcount → 0 is desired-state data; OCP — extend by
data, not code). The trust-tier **policy that fires it** is control-plane. Declared
capability = IaC; firing policy = control-plane.

**CB-10 — engine-core. RATIFIED.** `engine-core` is **outside the IaC hexagon set** —
the generic step-chaining substrate the reconcile vertical composes ON (the "name no
domain" mirror of "name no backend"). Note the seam, do not absorb — absorbing it
re-introduces the kernel anti-pattern §0 designed out. Grounding: `engine-core` has
zero code AND zero drafts today, so the note marks a boundary *before* it is ever
built.

**CB-11 — substrate compute. RATIFIED.** The intelligence substrate's one LLM-judge
step runs as a declared `per_brief` member like any verifier — covered by the member
model (BF-5/BF-6), no new structure.

**CB-12 — multi-tenancy. RATIFIED (unanimous; first-class, O5).** Co-tenant-on-one-
backend isolation is a **first-class Topology cross-member invariant** — the
three-store-isolation predicate generalized from a `store_role` tag to a generic
`tenant`/`target_repo` tag ("∀ members m1,m2 with distinct tenant tags, m1 cannot
read/write m2's state"). Realized by Render-per-tenant characteristics (target_repo
mount / cfdb keyspace / memory slice / network scope), credentials scoped by Secret,
**bisect-tested by the B7 spawner contract** (the single highest-value contract
obligation in the design). NOT a separate `Tenancy` bounded context (it owns no
aggregate or ubiquitous language — a context would split one cross-member-invariant
concern across two owners and be the back-door Substrate the RFC killed, one tag
over) and NOT a new crate (zero new types on any vtable-returning port — a generic
`TenantId` newtype, NOT `String`/`target_repo`, + a pure predicate over `Vec<Member>`).
**Render is the sole `brief.target_repo → member.tenant` translation point, locked by a
cfdb ban-rule** (the `target_repo` brief-input-vs-member-characteristic homonym fence).
Separate-backend isolation (multi-fleet, P2-BF-3) stays the composition-above
**hardened upgrade**; co-tenant is the **product default**. Both true, no tension.

### Transcription deltas (additive spec-layer sharpenings — carried to the cascade)

1. **Promote the event seam** to a first-class named concern: `topology:events` as
   Topology's Published Language + `TopologyEventWriter`/`TopologyEventReader` in
   `topology-ports` (the pass-2 C6 carve, still unbuilt — specs pre-exist the slices).
2. **Promote co-tenancy** to an explicit Topology cross-member invariant (predicate
   over `tenant`-tagged members; B7 contract = its bisect-test).
3. **Name `Governance`** as the distinct control-plane bounded context owning the B8
   WAL — so it is never pulled into IaC as a third IaC stream.
4. **Split the `InfraBlocker` homonym** into two spec'd events by referent — the
   substrate-fact on `topology:events`, the agent-report on `brief:trace`.
5. **Homonym fences** (concept-doc "Distinct from" callouts + cfdb where expressible):
   Topology-reconcile (Member/headcount) **vs** `brief_state_stream`-Reconciler
   (brief-FSM) — never share a type/module, Topology crate ↛ `brief:trace`;
   verify (Provisioning gate) **vs** observe (`FleetObserver`, fleet-wide) **vs**
   probe (`SubstrateProbe`, per-member mid-flight liveness);
   `target_repo` (brief input) **vs** `member.tenant` (`TenantId` characteristic) —
   Render the sole translation point, cfdb-locked.
6. **CB-7 single-source guard:** the shared converge↔verify invariant is single-sourced
   (the realization — vertical+`provisioning-model` predicate, or `Provisioner::verify`
   method — is the coder's, but the no-duplication outcome is binding).

### Crate-graph (rust_systems, grounded)

The only new crate the design needs is **`topology-ports`** (acyclic: `topology-ports
→ orchestrator-types → provisioning-model`; adapters depend inward, confirmed against
`execution-podman`/`provisioning-podman` Cargo.toml). No kernel eviction beyond C6
(`BriefEvent`/`BriefState` evict to a brief-lifecycle module). Object-safety holds —
event types are plain data; the Writer/Reader ports return domain types, no generics
or associated types. Forward-carve note: `topology-ports`, `STREAM_TOPOLOGY_EVENTS`,
`DeclaredTopology`/`ActualTopology`/`TopologyDiff` are unbuilt (drafts only);
`engine-core` is zero-code/zero-drafts.

### Dissent register (pass 3)

**No residual dissent on any boundary ruling or on the revision verdict.** Two
genuine cross-lens splits were resolved during deliberation, not papered over: (1)
`InfraBlocker`'s home — resolved **against the tree** (`EventKind::infra_blocker`
already lives on `brief:trace`) and sharpened into the two-referent split above;
`solid` conceded its `topology:events` lean on its own single-concern test. (2) CB-7
verify shape — `ddd_boundary` cycled "a 4th port" → "a `Provisioner::verify()` method"
→ the final three-way landing (a **vertical over per-resource observe ports**, the
resource owning its invariant once); fully converged on the code check, and it
**resolved the pass-1 CB-1** (layer-vs-resource) as a corollary.

## 16. Lifecycle orchestration — DECIDED, §2b council pass-4 (2026-06-22)

> **Status: RATIFIED** by the §2b agent-team council (clean_arch, ddd_boundary, solid,
> rust_systems) — unanimous ACCEPT; the hint thesis is unchanged, the transcription
> precisions are folded in below (### Council precisions), and the deliberation +
> contested-item ruling are in §18.

Resolves the §10 gap *"Lifecycle realization per orchestrator"* and the §9 lifecycle
question. Derived from the ratified rulings (§5 *"headcount by re-dispatch, not infra
keep-alive"*; §15 CB-8 *"no temporal dimension on the port"*; CB-9 *"firing policy =
control-plane"*), **not** imported from a k8s/controller analogy.

### The fork, and the ruling

**A member's lifecycle is a HINT, not a first-class process.** The
`service | per_brief | context_bounded` field is **not** a per-member state machine
the IaC drives; it is a hint that tells the **one** reconcile mechanism (declared vs
actual headcount → diff → ensure/scale/retire) **how to interpret a member's exit**
(its actual dropping below declared):

| lifecycle | an exit means | reconcile does |
|---|---|---|
| `service` | a fault | restore headcount (re-ensure the member is up) |
| `per_brief` | completion | drop that member's declared headcount to 0 — **do not** re-dispatch (the brief is consumed) |
| `context_bounded` | a **handoff** point | restore headcount by dispatching a **successor that carries the predecessor's context forward** |

The first-class-process model is **rejected**: it would pull transition/trigger/
temporal logic *into* IaC, which CB-8 forbids and which re-merges the control-plane
concern into IaC — the exact conflation this RFC dissolves. Keeping it a hint
preserves **one** convergence mechanism (§5); only the exit-interpretation differs
per member.

### Who drives what (the boundary)

- **Detecting exhaustion** is the member's own signal — an event on the trace stream
  (Published Language), not an IaC probe.
- **Interpreting the exit** (handoff vs completion vs fault) is the lifecycle hint.
- **Realizing the handoff** is ordinary `missing → ensure` convergence; the
  **carried context is an input to Render** (render the successor from the
  carried-forward state), *not* a special reconcile mode and *not* a backend restart
  policy — agentry the controller dispatches the successor (this is what §5's
  *"re-dispatch, not keep-alive"* means concretely for `context_bounded`).
- **Changing the declaration itself** — declare / undeclare / scale a member, change
  per-instance config — is the **control-plane's** (QoS scheduler, operator, the
  Admiral/Captain firing policy), entirely **outside IaC**. IaC never decides *when*;
  it converges *what is declared*.

### Why the roadmap shapes do not force a richer field

The shapes the roadmaps carry beyond the three values all reduce to the control-plane
**re-declaring**, never to a new lifecycle value or an in-IaC trigger:

- **Captain-instance engagement lifecycle** (weeks-to-months, per-instance config) =
  a `service` member the Admiral declares at engagement start and undeclares at end;
  per-instance config is member characteristics.
- **Dreaming in the QoS-reserved idle lane** = the QoS scheduler scales dreaming
  members' declared headcount up when idle-capacity is reserved, down when busy.
- **Operator-initiated rescue** = the operator declares the rescue members.

In every case the richness is in **who/when re-declares** (control-plane), not in the
lifecycle field. The field stays the three values; the trigger taxonomy lives wholly
outside IaC.

### Backend realization (closes the §10 sub-point)

`service` → a backend long-running unit (podman: restart-on-fault container; Nomad:
service job). `per_brief` → a backend run-once unit (podman: container that exits;
Nomad: batch job). `context_bounded` → **controller re-dispatch**, never a backend
restart policy — the backend runs each container once; agentry dispatches the
context-carrying successor. A `NomadExecutor` consuming the same declared `Member` +
lifecycle hint changes no hexagon.

### Council precisions — §2b pass-4, RATIFIED (2026-06-22)

The four lenses (clean_arch, ddd_boundary, solid, rust_systems) **ACCEPT** the hint
thesis with no structural change. Binding precisions for transcription:

1. **The exit signal is on `agentry:topology:events`, never `brief:trace`.** A member
   exit is a `ContainerExited` `TopologyEvent` (CB-5) on IaC's own Published Language;
   the control-plane reads it as a conformist consumer (P2-BF-1). IaC reading
   `brief:trace` to detect exhaustion would violate the CB-6 fence (Topology reconcile
   crate ↛ `brief:trace`). (clean_arch.)
2. **Carried context is brief-lifecycle's, not Topology's — it rides the BRIEF, not
   `topology:events`** (T1, contested then resolved). On a `context_bounded` exit the
   control-plane re-declares the successor by constructing its **brief** carrying the
   predecessor's context (the existing `TeamContext`, `orchestrator-types/role_spec.rs`);
   IaC reconciles the re-declaration (missing → ensure) and **Render is unchanged**
   (`{role, brief} → Member`; the brief is the carrier). IaC carries **no** context
   token and authors **no** brief. *Rejected as a BC leak:* a `context_token` on
   `topology:events` (a sixth `MemberHandoff` variant or an `Option` on
   `ContainerExited`) with the reconciler writing the successor brief — that pulls
   brief-context into Topology's Published Language and brief-authoring into the
   reconciler. `topology:events` stays single-concern (substrate facts only, CB-5); the
   control-plane already owns the context because it owns brief-lifecycle. (ddd_boundary +
   rust_systems; §18.)
3. **Homonym fence (T2):** the `context_bounded` succession concept is **Distinct from
   `SessionHandoff`** (brief-lifecycle: `RedisHandoffStore` / `next_session_brief`,
   outside IaC). The concept doc carries the callout; no shared type; IaC mints no
   "Handoff" type — it emits only `ContainerExited`. (ddd_boundary.)
4. **ISP guard (concept-doc invariant):** exit-interpretation is a pure domain function
   `interpret_exit(lifecycle, actual) → intent`, zero I/O — no port reference in the
   match arm. (solid.)
5. **Placement:** the `MemberLifecycle` enum is a plain-data field on `Member` in
   `provisioning-model` (acyclic, no trait/vtable). (rust_systems, grounded in the crate
   graph.)

## 17. Cost governance — DECIDED, §2b council pass-4 (2026-06-22)

> **Status: RATIFIED** by the §2b council — unanimous ACCEPT, with one structural
> refinement (`cost_bounds` placement) and the precisions folded in below; §18 records it.

A first-class invariant, grounded in the roadmaps (QoS scheduler B11 — reserves/caps
capacity; cost & usage attribution #2046 — per-brief/per-model tokens) and the §15
boundary (CB-8 reservation/preemption = QoS; CB-9 kill-switch = declared field, firing
policy = control-plane). Forced by the scar: the prior fleet billed **€54 in twenty
days** on a single `mistral-small` verifier — a verifier is a **~€3/month** job, ~20×
over, because the *work* was unbounded though the *model* was cheap.

### The ruling — declared + verified by IaC; fired by the control-plane

Cost mirrors the kill-switch (CB-9) exactly — **declared as data, fired by the
control-plane:**

- **Spend ceilings are declared topology characteristics** (per-fleet, per-tenant) —
  data, like the kill-switch. IaC carries and verifies them; it does not decide *when*
  to stop.
- **Per-member cost bounds are member characteristics.** Any LLM-bearing member
  declares caps on its LLM step: bounded **input** (no whole-repo context), a
  verdict-sized **output** (hard token cap), bounded **frequency** (once per brief, not
  per retry). Carried in Topology like the redis policy / meili health endpoint (§4),
  and **verified at reconcile**: a member whose LLM step is unbounded **fails verify**,
  the same way a store without isolation does. This is where `ac-verifier ≤ ~€3/month`
  becomes *structural*, not hoped-for.
- **Enforcement is control-plane firing.** The QoS/firing policy observes accumulated
  spend against the declared ceiling and, at the cap, withholds or retires members
  through the Executor `retire` intent (→ IaC converges). IaC never polices spend; it
  carries the ceiling and converges what is declared (CB-8 *"no temporal dimension on
  the port"*).
- **Deterministic-first is a verify-vertical composition rule.** The verify vertical
  runs the **free** deterministic gates (compile, lint, fences, cfdb, mechanically-
  checkable AC) first; the LLM member is the **last, smallest, bounded** step, invoked
  only on what survives. Paying an LLM to do `grep`'s job is the scar's root cause.

### The done-gate (negative test, with a number)

A member/slice is **not done** if its cost is unbounded — exactly as it is not done if
its coupling is unfenced. The negative acceptance test is `per-member/per-fleet spend ≤
declared ceiling`, and for the verifier specifically `ac-verifier ≤ ~€3/month`. The
prior fleet fails it by ~20×; the new design passes by construction (bounded
characteristics + control-plane cap).

### Boundary (no conflation)

IaC owns the **declared** cost data (ceilings as topology characteristics, bounds as
member characteristics) and **verifies** it at reconcile. The control-plane owns
**observing** spend and **firing** at the cap. This is the CB-8/CB-9 split applied to
cost — not a new IaC responsibility for spend policy.

### Council precisions — §2b pass-4, RATIFIED (2026-06-22)

**ACCEPT**, with one structural refinement (placement) and two precisions:

1. **`cost_bounds: Option<CostBounds>` on `Member` directly — NOT a `MemberCharacteristics`
   arm** (the structural refinement). Cost bounds are **cross-cutting**: a service-lifecycle
   evaluator can be LLM-bearing, not only batch members — so an arm would force which-arm
   churn and poison non-LLM members with irrelevant fields. `Option<CostBounds>` on the
   member spec follows the P2-BF-4 `Option<Locality>` precedent (orthogonal field); a redis
   member simply carries `None`. `CostBounds { max_input_tokens, max_output_tokens,
   max_calls_per_brief }` is a new struct in `provisioning-model`; OCP-clean (a new LLM
   capability adds a field, not an enum arm). (rust_systems; subsumes ddd_boundary's
   exhaustiveness concern — `None` on non-LLM members.)
2. **Verify is structural, zero I/O.** "Verified at reconcile" checks that `cost_bounds`
   is **declared and statically valid** — a pure predicate over declared `Member` data,
   exactly like the store-isolation check. It does **not** query accumulated spend. The
   control-plane **observes** accumulated spend (a reducer over `agentry:topology:events`,
   P2-BF-1) and **fires** at the cap via the existing `Executor` signal/retire path (BF-2).
   No new port. (clean_arch, rust_systems, solid.)
3. **`spend_ceiling` and the CB-9 `kill_switch` are the same PATTERN, distinct TYPES.**
   Same shape (declared data, control-plane fires) but different fire conditions and
   components (QoS/cost-attribution vs trust-tier/operator). The concept doc carries a
   "Distinct from" callout; no shared type. (ddd_boundary.)

## 18. Council ledger — §2b pass-4 (lifecycle + cost validation, agent-team, 2026-06-22)

§16 and §17 were first authored solo and stamped DECIDED — a process violation: a
Topology-core model and a new first-class invariant are council-grade (RFCs are
council-produced, not solo-authored). Convened the §2b agent-team council (clean_arch,
ddd_boundary, solid, rust_systems) to validate; they deliberated via mailbox + a shared
task board, bounded rounds, wound down at convergence.

### Verdict

**Both proposals ACCEPT — the hint thesis (§16) and the declared-data / control-plane-fires
cost model (§17) stand unchanged.** No lens found a structural break; rust_systems confirmed
against the real crate tree (`provisioning-model`, `orchestrator-types`, the acyclic graph).
The precisions (in §16/§17 above) are transcription-level — they name the types the solo
prose left implicit; none changes a boundary. This validated convening: solo authoring had
left the `topology:events`-vs-`brief:trace` boundary loose and the carried-context owner
unnamed.

### Contested item — resolved (Option B)

**Where the `context_bounded` carried context transits — the one real cross-lens split.**
- **Option B** (clean_arch + rust_systems, and ddd_boundary's FINAL): the context rides the
  **brief**. `ContainerExited{attrib}` stays exactly as CB-5 defined it (substrate fact, exit
  attribution only). The control-plane reads it as a conformist consumer, checks
  `Member.lifecycle` in the declared topology it already holds, constructs the successor brief
  from its **own** session state (`brief:trace` / `RedisHandoffStore`, the existing
  `TeamContext`), and re-declares; reconcile `ensure`s the successor with the **same** Render
  call. IaC never threads context.
- **Option A** (solid; an early ddd_boundary message it then retracted): a context-bearing
  variant (`MemberHandoff` / `MemberSuccessionRequired{context}`) on `topology:events`, the
  reconciler threading the token to Render.

**Captain ruling: Option B.** The decisive test (clean_arch): *what IaC operation consumes the
predecessor's context?* None — the successor's `Member` spec (image, mounts, env, network) is
identical to the predecessor's (same declared role → same Render output, instance 1 or instance
5), so the context never needs to enter IaC. Option A would carry agent **session state on
IaC's Published Language** — the CB-5 single-concern violation the two-stream ratification
(P2-BF-7) exists to prevent. Late post-shutdown messages re-raised Option A; the ruling held on
the same test.

### §17 placement

Evolved in deliberation from "LLM bounds under the batch-member arm" (ddd_boundary,
exhaustiveness) to **`Option<CostBounds>` on `Member`** (rust_systems, cross-cutting per
P2-BF-4) — the latter subsumes the former's concern (`None` on non-LLM members) and handles
LLM-bearing service members. Council aligned.

### Dissent register

No residual dissent on either thesis (all four ACCEPT). Two positions were revised mid-
deliberation: ddd_boundary's initial batch-arm placement for cost bounds (→ `Option<CostBounds>`
on `Member`, P2-BF-4 precedent), and its initial succession-variant for T1 (→ the brief-payload
path). The Option-A minority (solid, a late ddd message) was resolved by the Captain on
clean_arch's decisive test — not papered over.

## 19. Open completeness backlog — §2b council pass-4 sweep (2026-06-22)

The pass-4 council (clean_arch, ddd_boundary, solid, rust_systems) swept this RFC against
the use-case ledger (`docs/iac-decomposition/PASS3-USECASE-REGISTER.md`) and the real crate
tree for what the RFC does not yet cover. **~19 gaps consolidated by content — ≈15
load-bearing, ≈4 nice-to-have** (the four lenses produced overlapping registers; counts are
approximate, content is the point). Every entry cites a ledger use-case or a concrete RFC/tree reference; none re-opens a DECIDED
item (§16/§17, §4 boundaries, the six hexagons); no gold-plating (a gap counts only if a
ledger use-case or an internal reference makes it real). Tree-grounded: the RFC's
`ImageBuilder` is `Baker` in the tree (`provisioning/src/lib.rs:945`); `Digest` and
`BakeOutcome` already exist (`provisioning-model/src/lib.rs:31`, `provisioning/src/lib.rs:914`)
and the RFC never references them; `topology-ports`, `MemberCharacteristics`, `MemberLifecycle`,
`CostBounds`, `TenantId`, `TopologyDiff`, `ActualTopology`, `MemberStatus` are **zero-hit** —
the Topology core is entirely unbuilt.

This is the **OPEN backlog the resume cursor works through** (CLAUDE.md `## IaC`, §9 pointer
below), feeding Pass-4 transcription. Most are transcription-completeness (define a referenced
type, name a fence, reconcile a tree name); the design calls (G-4 drift predicate, G-10
secret-port split, G-15 Render ruling) take their own decision/council. **Type names below
are illustrative concepts, not mandated signatures** — per doctrine the spec carries intent
as prose and the coder owns the final signature (transcription tree-verifies each name).

### A — Undefined core types (the data every port is written around)

| # | Gap | Proposed addition (prose) | Grounding |
|---|---|---|---|
| G-3 | `topology-ports` crate contents unspecified — `TopologyEvent`/`ActualTopology`/`MemberStatus`/`TopologyDiff`/`DeclaredTopology` zero-hit; no field vocabulary; dep-cycle risk unnamed | A `topology-ports` inventory section: each type named with minimum fields (`ActualTopology` = per-role counts + spec versions; `MemberStatus` = observed state + image digest; `TopologyDiff` = converged\|missing\|surplus\|drifted with payloads); the 5 `TopologyEvent` variants + payloads; the warning that `topology-ports` must **not** depend on `provisioning` (cycle) | CUR-22, CUR-4, RES-16, NSF-16, TFC-14 |
| G-4 | Member model absent (`Member`/`MemberCharacteristics`/`MemberLifecycle`/`CostBounds`/`TenantId` zero-hit); **drift predicate unowned** (§10 open, never closed); stable **`MemberId`** identity key undefined (no `AgentId` in the tree — closest is `BriefId`); `TenantId` `pub` newtype needs a `## TenantId` heading for graph-specs | Define all in prose (§4/§19) in `provisioning-model`; a `MemberId` newtype is the drift-match key; close §10 with `evaluate_drift(declared, actual) -> DriftReason` as a pure domain fn (image-digest mismatch = first-class drift signal; env/mounts advisory); add the `## TenantId` concept heading | NSF-16, ADM-19, RES-16 |
| G-8 | `partial_apply` failure semantics undefined (§10) | Close §10 in prose: reconcile is **single-pass, no retry state**; a failed `ensure_*` leaves the member `missing` next observe cycle (no event emitted on failure — CB-5); the loop's per-member outcome is **rich, not bool** (converged/ensured/scaled/retired/failed). RFC names the *intent*, not the type — the coder owns the signature | CUR-4, RES-16 |

### B — Port contracts (rich-not-bool, ISP, object-safety)

| # | Gap | Proposed addition (prose) | Grounding |
|---|---|---|---|
| G-1 | `Executor`/`Provisioner`/`Baker`/`SecretStore` method contracts never instantiated ("rich not bool" asserted, never shown); `ContainerLivenessProbe` (ratified §13) absent from §4 canonical table; `Baker` vs `ImageBuilder` not disambiguated | Per-trait prose contract (method, domain-type inputs, return-enum name, one invariant); promote `ContainerLivenessProbe` to §4; reconcile `ImageBuilder`→`Baker` (spec-first two-way, tree is truth) | CUR-7/TFC-14, NSF-9, ADM-20 |
| G-5 | Verify vertical port composition undefined; `ProvisionVerdict` unowned; **Provisioner-as-port vs Provisioning-as-hexagon** conflated; §4 "Orchestrator—Provisioner" vs CB-7 "Provisioning context" naming mismatch (graph-specs violation) | Name the probe ports the verify vertical threads (`RedisProbe`/`NetworkProbe`/`MeiliProbe`/`ImageProbe`/`RunnerProbe`); `ProvisionVerdict` in `provisioning-model`; distinguish the Provisioner **port** from the Provisioning **hexagon** that also hosts verify (CB-7: not a Provisioner method); reconcile the §4 naming | RBC-11, CUR-4, RBC-2, CUR-22 |
| G-10 | RFC names `SecretStore`; the tree has **`SecretSource`** (`provisioning/src/secrets.rs:108`) already carrying a "Distinct from `SecretResolver`" callout (:106). Two callers on different axes (resolve at reconcile vs redact at emit) want an ISP split | Reconcile the RFC to `SecretSource` (don't mint a 3rd name — spec-first two-way); cite the existing `SecretResolver` distinction; name the resolve-vs-redact ISP split | RBC-20, CUR-10, RES-14 |
| G-11 | Redeploy SHA-fence ownership unassigned (composition root? reconcile vertical? — two owners = split-brain) | Release hexagon owns `check_release_freshness` → `FreshnessVerdict` (matched\|mismatched\|absent\|stale), pure/zero-I/O; Redeploy vertical invokes it once, before any `ensure`; stale → halt before the reconcile loop. Release types (`BuildProvenance`, `MARKER_KEY`, `PendingRedeploy`) already in `orchestrator-types` — no new crate | CUR-5, RBC-13 |
| G-2 | Composition-root **binary/crate unnamed** (`SubstrateClass` *already exists* — `provisioning-model/src/lib.rs:241` — the type is **not** the gap); which binary reads it, selects adapters, wires ports, and launches the topology-centric reconcile loop is unspecified (distinct from the brief-focused `orchestratord.rs`) | Name the composition-root binary/crate; list the canonical wired ports; state no hexagon names a backend; keep `substrate_class` a declared datum | CUR-7, CUR-8/TFC-16 |

### C — Unnamed fences & enforcement (fences mandatory — `feedback_no_tech_debt_for_speed`)

| # | Gap | Proposed addition (prose) | Grounding |
|---|---|---|---|
| G-7 | CB-6 enforcement incomplete: the brief-lifecycle **receiving crate** is unnamed (so neither fence can be written); the Topology↛`brief:trace` fence has no name | Name the receiving crate (e.g. `brief-lifecycle-types`, a leaf depending only on `orchestrator-types`); add `arch-ban-topology-reconcile-reads-brief-trace.cypher` to the §15 transcription deltas; cite `orchestrator-types/src/lifecycle.rs` as the `BriefEvent`/`BriefState` source | CB-6 ruling, RBC-1 |
| G-18 | `MemberCharacteristics` match-guard (§13 BF-5: match only for reconcile-ordering) is prose-only, no fence | Add `arch-ban-membercharacteristics-match-outside-topology.cypher` to the fence roster | CUR-1, RBC-11 |
| G-12b | object-safety invariant + `TopologyEvent` closed-enum constraint stated once in §13 notes, never a concept-doc invariant | `topology-ports` concept doc carries: "all traits `Arc<dyn>`-safe — no generics/associated types"; "`TopologyEvent` is closed at the IaC boundary — a new variant is an RFC amendment, not a consumer extension" | CUR-22, ADM-20 |

### D — Bounded-context ownership & homonyms

| # | Gap | Proposed addition (prose) | Grounding |
|---|---|---|---|
| G-13 | **Governance** context (CB-5) named but ownerless — no aggregate, no stream key, no "Distinct from" fences (IaC could accidentally consume the B8 WAL) | Governance prose section: WAL stream key, signed+ordered invariant, "Distinct from `topology:events`/`brief:trace`", import-direction rule (IaC is conformist consumer at most, never imports WAL types); fence `arch-ban-iac-imports-governance-wal` | NSF-1/12, ADM-10, CUR-14 |
| G-14 | `agentry:verdicts` stream listed (CB-5) with **no owning context** | Assign to the intelligence-substrate context; state reducer inputs (conformist consumer of `brief:trace`/`topology:events`); "Distinct from both other streams" | INT-12 |
| G-16 | "Reconciler" homonym ratified (CB-6) but no distinct type names (unlike the `InfraBlocker` split) | Name `TopologyReconciler` (Topology hexagon loop, returns `ReconcileResult`) vs the brief-FSM `Reconciler` in `reconciler.md`; "Distinct from" callout; distinct crates | RBC-1/23/24 |
| G-17 | `TopologyEvent` mixes "Member" (3) and "Container" (2) prefixes, unexplained | Vocabulary note: "Container" prefix = substrate-level attribution (`{attrib}`, host-kernel origin) is load-bearing; "Member" = logical fleet semantics; future variants choose by this rule | all `topology:events` consumers |
| G-15 | Render Q2 is a "lean", never a RULING — spec-authoring needs a firm owner for `## Render` | Close §9 Q2 as **RULED: Render is a peer hexagon** (a Topology facet would give Topology deps on Image+Secret, violating independence); update §4/§5 notes | CUR-6, ADM-13, ADM-2, RES-6/7, RBC-9/15/16 |

### E — observability seam & tenant-isolation contract (ddd lens, late additions)

| # | Gap | Proposed addition (prose) | Grounding |
|---|---|---|---|
| G-19 | The **observability decorator** is named 4× (§10, §15 C6, CB-5) as the single emit point for `topology:events` but has **no structural home** — implementers will put it inside the Topology hexagon (breaks purity) or invent a place | It lives at the **composition root** (outermost ring — the only place that legally knows both the vertical's output types and `TopologyEventWriter`): wraps the reconcile/execute vertical, maps returned domain events → `TopologyEvent` variants, emits via `TopologyEventWriter` | CUR-22, NSF-16/ADM-19, TFC-14 |
| G-20 | **B7 spawner contract** is named (CB-12) as the co-tenant-isolation bisect-test (the highest-value obligation) but its **predicate is undefined** (NSF-9: zero today) | State it: two rendered `Member` specs with distinct `tenant` tags have pairwise-distinct mount paths, redis keyspace prefixes (`container_redis_url` scope), and network scope ids. Two test shapes — fake-port (Render twice, assert isolation on output specs, no infra) + real-adapter (containers cannot reach each other's keyspace/mounts) | NSF-9, ADM-11 |

### Nice-to-have (no transcription blocker)

| # | Gap | Proposed addition (prose) | Grounding |
|---|---|---|---|
| G-6 | `Digest` *already exists* (`provisioning-model/src/lib.rs:31`) — the type is resolved; remaining gap is only the **"Distinct from `image_digest` on `MemberCreated`"** callout (build-time bake-output vs runtime-observed digest) + the Bake smoke-fence step (no-side-effect probe before the digest is minted; cite `BakeOutcome`) | Add the callout + the smoke-step prose; reference the existing `Digest`/`BakeOutcome` | RBC-19, RES-7, ADM-19/NSF-16 |
| G-9 | `SelfHostTopology` — seed-data vs Rust-type unconfirmed; path convention absent | State it is declared **seed data** (e.g. `seed/topologies/self-host.toml`), authored at the composition root — not a Rust type ("declare, don't express") | CUR-15 |
| G-12 | `interpret_exit` crate home + `STREAM_TOPOLOGY_EVENTS` global-vs-per-tenant key unruled | `interpret_exit` in `provisioning-model` (dep direction); rule the stream key global-with-per-event-tenant-tag (preserves port purity) vs per-tenant | CUR-15, CB-12 |

### Dissent / process

No residual dissent on any entry across three rounds. `ddd_boundary` initially did not answer two pings (drift placement, SecretStore split); its later response **confirmed** both (drift predicate = pure domain fn in the Topology hexagon's innermost leaf — agreeing with the SOLID reading), adding no conflict. The two numbering schemes the lenses produced (clean_arch's G-1..G-17, solid's parallel set) are consolidated here by content. **These are proposals — each is realized through the normal spine** (Captain-direct transcription for the definitional/fence items; a decision or sub-council for the design calls G-4/G-10/G-15), never stamped wholesale.

## 20. Evolution — the strangler cutover (build clean, reap the monolith)

> **Status: the build-phase method.** This section is the *cursor's guide* for the
> build phase (`CLAUDE.md ## IaC`, resume step 2): it defines the move, the
> per-slice green-gate, and the dependency-ordered wave sequence. It is **derived
> from the ratified design** (§4 boundaries; §12/§16/§17 decisions), not a new
> ratified decision — the wave **order is computed, never frozen**: the live cursor
> is *the first not-green slice*, and this sequence only predicts which that will
> be. Grounded against the real tree (the cutover map, 2026-06-22).

### 20.0 Ground truth — what is net-new vs what already exists

The clean design is **not** uniformly unbuilt; the evolution turns on that:

- **The Topology core is net-new — zero to move.** `Member`,
  `MemberCharacteristics`, `MemberLifecycle`, `CostBounds`, `TenantId`,
  `TopologyDiff`, `ActualTopology`, `DeclaredTopology`, `MemberStatus`, the
  `topology-ports` crate, `FleetObserver`/`LivenessSource`, `TopologyEvent` + the
  `topology:events` stream are **all zero-hit in `crates/`**. There is no reconcile
  loop; the daemon dispatches briefs imperatively. **Built clean from the RFC.**
- **The five supporting hexagons already exist as ports + adapters.** Render
  (`provisioning/render.rs:55`, a pure fn), Secret (`SecretSource`,
  `provisioning/secrets.rs:108` + the `provisioning-secrets` adapter), Image
  (`Baker`/`ImageProbe` + `provisioning-podman`), Release (`BuildProvenance`/
  `PendingRedeploy` in `orchestrator-types`), the Provision/Verify battery
  (`Provisioner` + `run_r1..d1`). The Executor seam port is already in the kernel
  (`orchestrator-types/executor.rs:73`) with its `LocalPodmanExecutor` adapter.
  `SubstrateClass`/`Digest`/`BakeOutcome` already exist — **reuse, never rebuild.**
- **The "monolith to reap" is an *extraction*, not a demolition** (§21 is the
  module-by-module ledger). `execution-podman` (~4.4k LOC) **is** the
  Orchestrator/Executor adapter — LIFT/FOLD, with its fused verdict/budget policy
  EVICTed. `orchestrator-runtime` (~24.9k LOC) is **overwhelmingly the brief-lifecycle
  control-plane** — which BF-1 places *outside* IaC — so it **EVICTs** (survives,
  relocated to a `brief-lifecycle` crate), it is **not deleted**. Only the
  imperative-dispatch solder (§20.3 Groups A–E) is REMOVEd.

### 20.1 The move — two, distinguished by solder, never one

The resume protocol's *"build clean from the RFC — never move soldered code"* and
§8's *"carve-by-move"* are **not in conflict** once a unit is classified by whether
it carries solder:

- **LIFT-AND-FENCE — the clean leaves.** A unit already a port + adapter on opposite
  sides, fusing **no** role/brief/substrate concern (Render, Secret, Image, Bake,
  the Executor port). The lift is legitimate: relocate the existing port + pure
  domain + adapter into its own hexagon crate, add the in-isolation test, add the
  dependency-direction fence. **Lift, do not rewrite** — there is no solder to
  carry, so a move carries nothing it shouldn't.
- **BUILD-CLEAN-AND-REAP — the fused nodes.** A unit inside `orchestrator-runtime` /
  `execution-podman` where role/brief/substrate concerns are tangled (any Group A–E
  solder point). **Never relocate the tangle — the move carries the solder.** Build
  the clean replacement (the Topology core, the narrowed ports, the IaC↔brief-
  lifecycle split) from the RFC, prove it green in isolation, **then delete the
  fused source** in the same slice. A relocation would smear the solder into the new
  crate; the rebuild leaves it behind.

**The classifier:** does the unit fuse role + brief + substrate (a Group A–E site)?
Fused → build clean. Clean leaf → lift. When unsure it is fused — the standing bias
is to *under-count* solder (`feedback_claude_coder_biases`).

### 20.2 The committed-green boundary — per slice, no half-states

A slice is **green only when all of these land in the one PR** (the resume
protocol's boundary, made concrete):

1. **The in-isolation test passes** — the hexagon tested alone, its ports faked
   (the bisect); or, for a vertical, the BDD slice against real Podman.
2. **The monolith source it replaces is DELETED** — not deprecated, not
   feature-flagged. A hexagon built while its monolith twin still runs is **two
   systems doing one job** — the burger this RFC exists to kill. Not green.
3. **The fence landed** — a cfdb rule / dependency-direction ban that makes the
   deleted shape un-regrowable (`feedback_no_tech_debt_for_speed`: every debt fix
   ships its fence). One rule per PR, zero existing violations (## Methodology).
4. **The cost-test landed, if the slice touches a billed path** — any vertical that
   spawns an LLM member carries its `CostBounds` verification (§17; the
   `ac-verifier ≤ ~€3/month` numbered done-gate). A slice whose spend is unbounded
   is **not done — exactly as a slice whose coupling is unfenced is not done** (the
   €54 scar).

No partial credit: a half-built hexagon is the blank page the next session reinvents
from (resume step 4 — *or revert*).

### 20.3 The wave order (dependency-derived; a guide, not a mandate)

The cursor is *the first not-green slice*; this is the predicted sequence, grounded
in the cutover dependency graph. **Specs pre-exist each slice** (the RFC→spec→code
pipeline): a wave is preceded by transcribing its governing `specs/concepts/` surface
(the §19 items on it) — light for the leaves (already specced in `provisioning.md`),
front-loaded for the net-new core.

**Wave 0 — leaf lifts (independent, lowest-risk, proves the green-gate machinery).**
Lift Secret · Render · Image · Bake into their own hexagon crates + isolation test +
dependency fence. Realizes the §19 spec-rulings these lifts need: **G-10** (reconcile
RFC `SecretStore` → the tree's `SecretSource`) and **G-15** (rule Render a peer
hexagon — a Topology facet would give Topology deps on Image+Secret, breaking
independence). **Pilot: the Secret hexagon** — adapter crate already exists
(`provisioning-secrets`), spec already exists (`provisioning.md ## SecretSource`),
smallest surface. The **Render double-invocation solder** (`spawner.rs:398` +
`localpodman.rs:178` → one call) collapses when reconcile owns the single call
(Wave 5).

**Wave 1 — sever app ↛ adapter (C1; Group A; the highest-value cut).** The five BF-1
sites where `orchestrator-runtime` reaches into `execution-podman` internals: move
`container_name` onto `RunHandle`; put `teardown`/`kill` behind `Executor` port
methods; move `check_container_sha_freshness` inside `Executor::dispatch`. Makes the
Executor a **real, bisectable port** (today the app imports the adapter). Fence: ban
`orchestrator-runtime` importing `execution-podman` internals.

**Wave 2 — split IaC from brief-lifecycle in the fused nodes (C5/C6; Groups D/E;
build-clean).** Separate the **IaC liveness owner** (container reconcile,
orphan-retire, exit attribution — `AgentExitAttribution` is correctly IaC) from the
**brief-FSM reducer** (budget/verdict — `event_loop.rs:705 compute_verdict`, the
reaper's `is_orphan`/`is_trace_orphan`/`is_non_terminal`). Evict
`BriefState`/`BriefEvent` from the kernel (`orchestrator-types/lifecycle.rs`) to a
`brief-lifecycle` crate so `topology:events` stays single-concern. Fence:
`arch-ban-topology-reconcile-reads-brief-trace` (G-7; the CB-6 boundary).

**Wave 3 — narrow the Orchestrator port + the fleet-observe seam (C2/C4; net-new
ports).** Split the wide `Executor` into `Executor` + `Provisioner` + a **new
`FleetObserver`** returning `ActualTopology`; the new `topology-ports` crate is
`Arc<dyn>`-object-safe and **must not depend on `provisioning`** (cycle guard —
G-3/G-12b). `TopologyEvent` is closed at the IaC boundary (a new variant is an RFC
amendment, not a consumer extension).

**Wave 4 — the Member model dissolving `SubstrateSpec` (C3; build-clean).** `Member`
+ `MemberCharacteristics` + `MemberLifecycle` + `CostBounds` + `TenantId` (+ a stable
`MemberId` drift key) in `provisioning-model`; close §10 with the **drift predicate**
`evaluate_drift(declared, actual) -> DriftReason` (image-digest mismatch = first-class
drift; env/mounts advisory — G-4). Touches the four `SubstrateSpec` match sites;
deletes its flat-field shape.

**Wave 5 — the Topology core + the verticals (net-new, last).** The
`TopologyReconciler` loop (declared → observe → diff → ensure/scale/retire), the
**Reconcile / Verify / Redeploy** verticals (bootstrap = reconcile-from-empty;
spawn-a-brief = reconcile + a per-brief member; redeploy = reconcile on a new basis,
SHA-fenced), the **observability decorator at the composition root** (G-19 — the only
ring that legally knows both the vertical's domain events and `TopologyEventWriter`),
and the **new topology-centric composition-root binary** (G-2, distinct from the
brief-focused `orchestratord.rs`). The `run_r1..d1` battery **re-homes as member-type
verifications inside reconcile** (§8), not a separate layer — single-sourcing the
converge↔verify rule first (CB-7) so the split-brain dies rather than moves. The §17
cost-governance verification lands here, on the verticals that spawn billed members.

**At reap-completion** (the disposition is §21): the IaC slice has been FOLDed/LIFTed
out of the two crates into the hexagons; `orchestrator-runtime`'s brief-lifecycle bulk
has EVICTed to its own crate (a peer control-plane, outside IaC — *not* deleted); the
imperative-dispatch solder is REMOVEd. The reconcile loop is a **new** composition root
(G-2); the evicted brief-lifecycle daemon dispatches *through* the Executor port and
consumes `topology:events`. `provisioning-model`/`-podman`/`-secrets` + the lifted leaf
crates remain.

### 20.4 Guardrails — binding on every wave

- **Captain-direct, no fleet.** The fleet spawns *through* the substrate being
  rebuilt — dispatching this work is circular (`feedback_no_fleet_during_iac`). Each
  slice is a feature branch → PR vs `develop`, Captain-hand-coded.
- **No `just redeploy` to validate.** That is the legacy imperative rollout against
  the live hand-built substrate — the exact ceremony this supersedes
  (`feedback_no_just_redeploy_fleet_infra`). Validate **the IaC way**: the verify
  battery + standalone bootstrap + a live `podman run` smoke against the *declared*
  image/workload.
- **Declare, don't express** (`feedback_iac_declare_dont_express`): a member's
  `bootstrap`/`binaries` resolve to **Image bake-in**, never spawn-install; the
  topology is seed data (`SelfHostTopology` = `seed/topologies/*.toml`, G-9), not a
  Rust type.
- **Never name a backend above the adapter** (`feedback_no_hardcoded_podman_default`):
  podman is one Orchestrator adapter, selected from `substrate_class` at the
  composition root only. The structural test: a `NomadExecutor` consuming the same
  `Member` changes no hexagon (the multi-host roadmap use-case, #728).

### 20.5 The first red (the next item, left open per the resume protocol)

The first not-green slice is **Wave 0 / the Secret hexagon lift**: a new hexagon crate
holding `SecretSource` + the `RedactedPassword` redaction invariant + the
resolve-vs-redact ISP split (G-10), its adapter re-homed from `provisioning-secrets`,
an in-isolation redaction test (fake source), and the dependency-direction fence. Its
governing spec already exists (`provisioning.md ## SecretSource`); only the G-10
name-reconcile + ISP-split prose precedes it. Pilot here — not at the highest-value C1
cut — because it proves the §20.2 green-gate (test + delete + fence) on the smallest
clean unit before any fused node is touched; pull C1 (Wave 1) forward once the
machinery is proven.

### 20.6 The retirement guarantee — the legacy dies, provably (not "build alongside")

The failure this forecloses: building the clean hexagons and then **never cutting
over** — continuing to wire new work into the legacy because it is what runs and
"evidently the code to plumb." That is a strangler-fig rotting into two permanent
systems. Process-discipline alone drifts here (`feedback_claude_coder_biases` —
architectural drift is not caught in review), so the guarantee is **structural,
not a promise**:

- **Per replacement slice, the twin is deleted *and fenced*.** §20.2 clause 2
  deletes the monolith source in-PR; the slice **also lands a cfdb fence** banning
  references to the deleted legacy symbol, taken to zero by the deletion itself.
  Thereafter any new reference is a CI failure — the legacy surface **shrinks
  monotonically and cannot re-accrete.** The "wire to the evident old code" path
  becomes a compile/CI error, not a temptation.
- **The fleet is OFF during the build** (`feedback_no_fleet_during_iac`): no live
  traffic runs the legacy, so the usual strangler hedge — *"keep the old path live
  for its callers"* — **has no basis**; that hedge is exactly what becomes
  permanent. The legacy is dead scaffold being demolished as the new structure
  rises, not a running system to preserve.
- **Net-new slices are isolation-tested, never wired-live-early.** The Topology
  core (Waves 3–5) has no twin to delete during the build; it accrues as a **clean,
  port-tested, *unwired* subsystem** — proven in isolation, never plumbed into the
  running composition root prematurely. A net-new hexagon built-but-unproven, or
  wired before tested, is not green. This is what stops the new code from being
  decorative.
- **The cutover is one explicit, atomic slice (the last).** By then the brief-lifecycle
  bulk has already EVICTed (Wave 2) and `execution-podman`'s fused policy has split out
  (C5); the flip **repoints the IaC composition root** from the imperative `dispatch_brief`
  path to the reconcile loop and **removes the residual imperative-dispatch solder** in
  that PR. No `legacy_mode` flag, no fallback, no dual-run. The fleet returns **only** on
  the new substrate.
- **The end-state is verifiable, not asserted.** Reap-complete ⇔ the REMOVEd solder
  symbols are zero-hit (`rg` returns nothing outside their deletion) and every fence
  holds; the FOLDed legacy shapes (`SubstrateSpec`, the in-adapter Render calls, the
  fused reaper) are gone; the EVICTed brief-lifecycle lives — relocated, clean — in its
  own crate (§21). No piece is left unaccounted (§21.9 no-orphans).

**The standing prohibition behind all of it: never wire new work into the legacy.**
When a slice needs behavior the monolith already has, the slice **builds the hexagon
for it** — that *is* the slice — it never plumbs the old path. *"It's evident, just
call the existing code"* is the drift this section exists to make impossible.

## 21. The disposition ledger — every existing piece folded, lifted, or removed

> **The legacy-teardown map (the inverse of §20.3's build-forward waves).** §20 says
> what to *build*; this says what happens to *every existing piece*, so nothing is left
> orphaned or silently kept alive as "the evident code to plumb." Regrounded successor
> to the superseded `INSULATION-LEDGER.md`, cut to the RFC's final shape. Grounded
> module-by-module against the tree (2026-06-22); names illustrative — the coder owns
> signatures.

### 21.1 Five dispositions — every legacy item gets exactly one

- **REUSE** — already clean + IaC-correct; consumed unchanged.
- **LIFT** — a clean leaf (port+adapter, no fused concern); relocate to its own hexagon
  crate, no rewrite.
- **FOLD** — behaviour absorbed into a new structure; the **old shape dissolves**
  (deleted, behaviour reconstituted clean elsewhere).
- **EVICT** — it is **control-plane, not IaC**; it **survives** but moves OUT of the IaC
  boundary to a brief-lifecycle home (G-7). Not IaC's to delete.
- **REMOVE** — pure solder / imperative-dispatch glue, no clean successor; **deleted** at
  cutover, its function replaced by the reconcile loop or a port method.

### 21.2 The headline — the "monolith" is mostly EVICT, not REMOVE

The grounded sweep overturns the loose "delete the 29k-LOC monolith" framing:

- **`orchestrator-runtime` (~24.9k LOC) is overwhelmingly the brief-lifecycle
  control-plane**, which BF-1 (ratified §13) places **outside the IaC boundary** as a
  conformist consumer of the event/trace streams. Dominant disposition: **EVICT** — it
  relocates, intact, to a `brief-lifecycle` crate (G-7's unnamed receiver). **The IaC
  migration does not delete it; it separates it.** Only imperative-dispatch solder is
  REMOVEd; only the container-liveness fragments are IaC (FOLD/LIFT).
- **`execution-podman` (~4.4k LOC) is the inverse** — it *is* the Orchestrator/Executor
  podman adapter (LIFT/REUSE), with brief-lifecycle policy (verdict, budget, permit,
  recon-gate) fused in that **EVICTs** (the C5 carve).

The migration is an **extraction**, not a demolition: pull the IaC slice out of two
crates (fold/lift it into the hexagons), evict the brief-lifecycle bulk to its own clean
crate, remove the thin solder. The reconcile loop is a **new** composition root (G-2);
the evicted brief-lifecycle daemon is a **peer** that dispatches through the Executor
port and consumes `topology:events`.

### 21.3 REUSE — consumed unchanged (the clean kernel)

| Item | Consumed by |
|---|---|
| `Executor` port + `RunningCheck`/`EventStream`/`ExecutorError` (`orchestrator-types/executor.rs:73`) | both the new reconcile loop and the evicted reaper |
| `RunHandle`/`RunOutcome`/`RunSignal`/`RoleSpec`/`Locality`/`ResourceClass`/`TeamContext` (`role_spec.rs`) | kernel value types behind the port; `Locality`→`placement` (C7), `TeamContext`→`context_bounded` handoff (§16) |
| `SubstrateClass` (`provisioning-model:241`), `Digest` (:31), `BakeOutcome`/`BakeStage` | composition-root selection datum + Image/Bake outputs |
| `build_executor` substrate-class selection (`orchestratord.rs:169`) | rewired as the new reconcile-root's adapter selection (no hardcoded podman) |

### 21.4 LIFT — clean leaves relocated to their hexagon

| Item | → Hexagon |
|---|---|
| `LocalPodmanExecutor` + `impl Executor` (`execution-podman/localpodman.rs`) | **Orchestrator** (podman adapter) |
| `pump_events`/`finalize`/`AgentExitAttribution`/`sync_exit_attribution` (`spawner/event_loop.rs`) | **Orchestrator** — run-container, pipe-events, the `ContainerExited{attrib}` substrate fact |
| `check_container_running`/`reap_brief_containers`/`list_runs` (`agent_lifecycle.rs`) | **Orchestrator** — the `observe`/`ContainerLivenessProbe` impl |
| `SecretSource`/`RedactedPassword` + `KeepassxcSecretSource` | **Secret** (G-10 reconcile `SecretStore`→`SecretSource`) |
| `render` pure fn (`provisioning/render.rs:55`) | **Render** (G-15 peer hexagon) |
| `Baker`/`ImageProbe`/`BakeOutcome` + `PodmanBaker` | **Image** |
| `Provisioner` + probes + `ProvisionCheck`/`derive_outcome` + `run_r1..d1` | **Provision/Verify** (battery re-homes as member-verifications inside reconcile, §8) |
| `BuildProvenance`/`MARKER_KEY`/`PendingRedeploy` (`orchestrator-types`) | **Release** |

### 21.5 FOLD — behaviour absorbed, old shape dissolves

| Item | Absorbed into |
|---|---|
| `SubstrateSpec` flat fields (`provisioning-model:421`) | `Vec<Member>` — the **Member** model (C3); 4 match sites repoint |
| `Spawner`/`PodmanSpawner` (`spawner.rs`) | a thin app-service over the `Executor` port (CB-2 — not a peer hexagon) |
| `container_name` (`spawner.rs:167`) | `RunHandle::for_agent` on the kernel handle (C1) |
| `teardown_container`/`ContainerTeardownUrgency`/`kill_container_argv` | a new `Executor::teardown` port method + adapter-internal helpers (C1) |
| `spawner/env.rs` (redis endpoint + `container_redis_url` override), `mounts.rs`, `provisioning.rs`, `command.rs`/`workload.rs`, `member.rs` | **Render** — env/mount/member substitution; the sidecar dissolves into the uniform Member |
| `workspace.rs` worktree/clone allocate + mount | **Render** `VolumeSource::GitClone` + reconcile member realization *(GC/sweep half EVICTs — §21.8)* |
| reaper/`daemon_resume` **container-liveness** halves (`ContainerLiveness`, `container_alive`, orphan detection) | the reconcile loop's liveness + orphan-retire (the IaC half of BF-1) |
| `check_container_sha_freshness` (`spawner.rs:534`) | inside `Executor::dispatch`; *concern* → Release `check_release_freshness` (G-11) |

### 21.6 EVICT — survives, leaves IaC (→ `brief-lifecycle` crate, G-7)

The brief-lifecycle spine — not deleted, relocated intact as a peer control-plane
consuming `topology:events` + `brief:trace`:

- **Kernel types (C6, fenced):** `BriefState`/`BriefEvent`/`Reason`/`BriefStateRecord`/
  `RetryBudget`/`Decide`/`WalkConfig` (`orchestrator-types/lifecycle.rs`).
- **FSM core:** `brief_execution_driver`, `lifecycle_driver`, `lifecycle_ports`,
  `lifecycle_redis`, `brief_sequencer`, `daemon`, `outcome_processing`,
  `dispatch_on_landing`, `orchestration_ports`, `rework_dispatch`, `precondition`,
  `fsm_merge_status`, `walker_claim`.
- **Reaper/resume control-plane halves:** `reaper_ports` (`is_orphan`/`is_trace_orphan`/
  `BriefInventory`/`ReaperSink`/budget loop), `reaper_redis`, `daemon_resume`
  (resume/mark-failed). *(`kill_containers` effect FOLDs to the Executor port.)*
- **Verdict/budget/permit fused in execution-podman:** `compute_verdict`, the
  `max_wall_seconds` budget, permit enforcement (`event_loop.rs`), the two-pass recon
  gate (`localpodman.rs`).
- **Intake/resolution:** `intake_validation`, `dispatch_preflight`, `submit_shape_check`,
  `team_validator`, `topology_resolution` *(homonym — brief team-topology, **not** the
  IaC `DeclaredTopology`; G-16)*, `anchor_resolver`, `captain_freshness`,
  `captain_ground`, `auth_probe`, `repo_resolution`, `materialization`, `permit`.
- **Schedulers/triggers:** `meta_captain_dispatcher`, `dream_listener`,
  `fleet_idle_tracker`, `routine_tick_scheduler`, `captain_tick_scheduler`,
  `chain_trigger` *(control-plane "when" — P2-BF-2: IaC never models time)*.
- **CLIs + seeding:** `bin/orchestrator`, `bin/captain`, `bin/agentry-workspace`, the
  `bin/orchestratord` brief-FSM daemon root, `cli_abort`/`cli_decide`/`cli_agents`/
  `cli_roles`/`cli_teams`, `seed`, `role_dir_loader`.

### 21.7 REMOVE — deleted at cutover (solder only)

Small, by design — the mass EVICTs:

- `bin/orchestrator.rs::abort_all_containers` direct-`LocalPodmanExecutor` construction
  → already rewired through the Executor port (`1a09be1c`).
- `delivery.rs::record` (fire-and-forget PR/CI sidecar) → subsumed by the brief-lifecycle
  reducer over `brief:trace`.
- the `#[doc(hidden)]` exported solder surface of `kill_container_argv`/
  `kill_stderr_is_already_gone` → survives adapter-internal; the export deleted (C1).
- the imperative `dispatch_brief` glue reaching into `execution-podman` internals (the 5
  BF-1 sites, Group A) → severed (C1), replaced by the Executor port.

### 21.8 Contested — surfaced, decided at carve (not forced)

Per FRAME-REVIEW discipline (surface tension, don't pre-decide):

1. **`localpodman.rs::dispatch` two-pass split** — does the recon/write pass-planning
   EVICT cleanly, or does `dispatch` move up to the reconcile vertical? Executor-realizes-
   one-container is clean in principle; the recon gate is interleaved. The deepest tangle
   — resolved in the C5 carve PR.
2. **`workspace.rs` (1294 LOC)** — volume-realization FOLDs to Render (IaC); the
   GC/orphan-branch-sweep is brief-lifecycle EVICT. Per-item split at carve.
3. **`auth_probe.rs`** — probes *Claude* auth at intake (EVICT today); if substrate-
   credential health later becomes a member-verify invariant it partially FOLDs to Verify.
4. **`redeploy_preflight`/`instance_lock`/`write_build_provenance_marker`** — concern is
   the IaC Release/Redeploy vertical, but the code reads `BriefState`; EVICT-with-Release-
   handoff, not pure LIFT (G-11 puts `check_release_freshness` fresh in Release).

### 21.9 No-orphans guarantee

Every module in both reap-crates received a disposition (the sweep enumerated all 11
`execution-podman` + 53 `orchestrator-runtime` files; each appears above). The mechanical
confirmation before any carve is a **cfdb no-caller sweep** — reap dead `pub` first (the
"reap first" invariant) — so a slice never carves a corpse. A module with no disposition
is a carve-blocker, never a silent skip.
