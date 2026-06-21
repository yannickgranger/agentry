# IaC use-case register (pass 3) — enumerated + cited, all roadmap files

The **enumerated** re-identification of every IaC-touching use-case across all
seven roadmap files. Where [`PASS2-USECASE-CATALOG.md`](./PASS2-USECASE-CATALOG.md)
grouped the stress into six classes at the class level, this register names each
use-case individually, **cites its roadmap section**, and classifies it through
four lenses the operator set as the priority:

1. **Vertical or consumer?** — an IaC vertical (threads hexagons, composed at a
   binary) or a control-plane consumer of the event seam.
2. **Isolation-testable** — which hexagon owns it; can that hexagon be
   bisect-tested alone (fake the port → test the rule with zero infra).
3. **Topology-centric → backend** — does it reduce to "a declared member
   reconciled through the one agnostic backend executor/orchestrator"? If not, it
   is a **stress** — and the reason is recorded.
4. **Event-driven** — what it emits or consumes on the durable stream seam.

**Method.** Seven read-only harvests (one per roadmap), each grounded against the
ratified design (`RFC-unifying-iac.md`), returning `<CODE>-<n>` entries with
`file.md ## section` citations. ~137 use-cases; the IaC-relevant subset (verticals
+ straddles, ~50) is enumerated below with citations; consumers are rolled up by
class (they are confirmed *outside* IaC, consuming the seam). The genuine stresses
become the **new contested-boundary register** (CB-5..CB-11) carried into
[`HEXAGON-MAP.md`](./HEXAGON-MAP.md).

> **Status vs pass 2.** Pass 2 declared the loop *converged* ("not a pass 3"). This
> deeper, per-use-case re-identification finds **no use-case structurally breaks**
> the thesis (topology center, agnostic backend, one reconcile) — but it surfaces
> **eight new contested boundaries** (CB-5..CB-12) the class-level pass folded away,
> dominated by the **event-stream taxonomy** and **multi-tenant isolation**. These
> are boundary questions (council-grade per §2b). **RATIFIED by the Pass-3 council
> (four-lens agent-team, 2026-06-21) — see [`RFC-unifying-iac.md ## 15`](../rfc/RFC-unifying-iac.md)
> for the per-CB rulings.** The council carried a standing mandate to revise the RFC
> _entirely_ and **declined**: the six-hexagon decomposition STANDS, with two
> additive first-class promotions (the event seam + co-tenancy invariant). The leans
> below were ratified, with three sharpenings the council added — `InfraBlocker` is a
> two-referent homonym (substrate-fact → `topology:events`, agent-report →
> `brief:trace`); the B8 WAL is owned by a named **Governance** control-plane context;
> CB-7's verify-gate is ratified at the boundary (Provisioning-owned, **no new I/O
> boundary** — neither a 4th port nor a converge-port method, both ISP violations —
> invariant single-sourced), closing the pass-1 CB-1; the code-form is the coder's.

---

## 1. Roll-up — use-cases per file × class

| Roadmap | Verticals | Straddle | Consumer (A/B/C) | Kernel-data / OOS | Total |
|---|---|---|---|---|---|
| `current-the-agentry-way` (CUR) | 11 | 3 | 9 | 1 | 23 |
| `intelligence-substrate-design` (INT) | 2 | 2 | 8 | 2 | 14 |
| `next-next-admiral-captain-hierarchy` (ADM) | 6 | 9 | 6 | — | 21 |
| `next-next-legacy-rescue-track` (RES) | 5 | 7 | 5 | 4 | 17 |
| `next-self-extending-fleet` (NSF) | 2 | 4 | 8 | 3 | 17 |
| `role-boundary-cut` (RBC) | 12 | 3 | 8 | 5 | 26 |
| `twelve-factor-conformance` (TFC) | 0 | 4 | 12 | 4 | 20 |
| **total** | **38** | **32** | **56** | **19** | **137** |

The shape is decisive: **the roadmap is dominantly control-plane that consumes the
IaC seam.** The IaC verticals cluster in three families — the *provisioning /
substrate* layer (CUR, RBC, RES), the *Executor port + backends* (CUR #728, NSF B7,
RBC spawner-fold), and the *role-instance-as-declared-Member* family (ADM, RES).
`twelve-factor-conformance` has **zero** pure verticals — it is a consumer-side
stress lens on the event seam, which is why it produced the sharpest event-stream
findings.

---

## 2. The IaC verticals — enumerated by hexagon (the map-relevant set)

Every row is a declared-member-via-agnostic-backend vertical (or its realization
leg). These are what populate the [incidence matrix](./HEXAGON-MAP.md). Citation
is `FILE ## section`.

### Topology (core — declared fleet, reconcile loop, cross-member invariants)
| UC | Use-case | Citation |
|---|---|---|
| CUR-2 | three-store isolation invariant (state\|sccache\|test) | current ## P1 Provisioning |
| CUR-4 | standalone substrate bootstrap + self-verify (no daemon, no briefs) | current ## P1 |
| CUR-15 | live declared topologies (`self-host`/`self-dream`/`sleeptime`) — **`SelfHostTopology` H2 spec-gap** | current ## DNA score |
| RBC-12 | three-redis isolation — **promote from CLAUDE.md prose to a fenced Topology invariant** | role-boundary ## §3 G |
| RBC-17 | per-project topology primitive (Phase 3) | role-boundary ## §3 G |
| ADM-5 | per-fleet topology (multi-Captain runs as N independent topologies) | admiral ## multi-Captain |
| RES-16 | Surveyor sub-fleet — headcount > 1, scale via TopologyDiff missing/surplus | rescue ## Integration N1 |
| NSF-16 / ADM-19 | `drifted` TopologyDiff — declared-image-SHA ≠ actual-running-SHA (N8 build-provenance) | self-extending ## N8 |

### Orchestrator — Executor (per-brief dispatch/await/signal/events/observe)
| UC | Use-case | Citation |
|---|---|---|
| CUR-9 | Executor port foundation (#723/724/725/726/727) — landed | current ## P1 #723 |
| CUR-7 / TFC-14 | **NomadExecutor (#728)** — the agnostic-backend proof; multi-host go/no-go | current ## P1; twelve-factor ## I4 |
| CUR-8 / TFC-16 | backend-identical sandbox contract harness (+ daemon-restart case) | current ## P5; twelve-factor ## I4 |
| NSF-9 | **B7 substrate-agnostic Spawner contract suite** — IS the "fake+real adapter" bisect discipline (zero today) | self-extending ## Blockers B7 |
| RBC-14 | Executor port + `LocalPodmanExecutor` + sidecar (`RaQuerySidecarGuard`) — the spawner fold | role-boundary ## §3 G |
| ADM-20 / NSF-6 | N-variant portfolio dispatch — fan-out headcount N, signal/kill the losers | admiral ## N3; self-extending ## N3 |
| ADM-12 / NSF-14 | kill-switch / freeze = signal/retire → declared headcount 0 (B10) | admiral ## B10; self-extending ## N7 |
| INT-14 | watchdog + reaper containment — kill on budget/liveness (act/defer line at the reversible-container boundary) | intelligence ## Council ops-reliability |

### Orchestrator — Provisioner (member converge: `ensure_*`)
| UC | Use-case | Citation |
|---|---|---|
| CUR-1 | the provisioning bounded context (4-crate split = the hexagon cut) | current ## P1 Provisioning |
| RBC-11 | **verify the assembled execution environment whole at bootstrap** (`ProvisionCheck`) — contested: a `verify` GATE port? (CB-7) | role-boundary ## §3 G |
| RBC-5 | the 5 P0 brief-loop seams (binary-provision / secrets / container-cp / allowed_tools / auth-probe) | role-boundary ## §3 A |
| ADM-8 | per-target-repo memory-tier slice provisioning at role-instance creation | admiral ## N1 |

### Orchestrator — FleetObserver / LivenessSource (fleet-wide observe → ActualTopology)
| UC | Use-case | Citation |
|---|---|---|
| CUR-22 | FleetObserver/LivenessSource port — feeds the control-plane `fleet.idle` reducer | current ## P3; ## Sources |
| RBC-2 | `SubstrateProbe` — mid-flight **single-container** liveness (granularity vs fleet-wide — CB-7) | role-boundary ## §3 D/G |
| RBC-4 | runner liveness contract — sealed `DoneToken`, daemon-side backstop | role-boundary ## §3 A |
| RBC-3 | observe-before-reconcile — `AgentExitAttribution` is the `ContainerExited` payload (host-kernel mechanism below the port) | role-boundary ## §3 A |

### Render (role + brief → a Member; substitute, never infer)
| UC | Use-case | Citation |
|---|---|---|
| CUR-6 | dissolve ~33 spawner string literals → declared Member characteristics | current ## P1 |
| ADM-13 | **generic role-runner consuming role JSON (#1092)** — the thesis: dissolve per-family binaries into one Member from declared data | admiral ## generic role-runner |
| ADM-2 | officer sub-fleet — prompt/skills/wake-up as characteristics, "no per-officer infrastructure" | admiral ## Fleet hierarchy |
| RES-6 | per-engagement mounts (writes the target_repo tree) — Render-from-payload | rescue ## Doctrine ownership |
| RES-7 | per-target-repo toolchain images (Rust+PHP+TS) — Image-variability + Render | rescue ## First testbed |
| RBC-9 | `.agentry/profile.toml` per-repo overlay — the substitution parameter source | role-boundary ## §3 C/G |
| RBC-15 | substrate-isolation envelope (image/mounts/permits/entrypoint/binaries) | role-boundary ## §3 G |
| RBC-16 | `BriefWorkspace` — per-brief workspace mount, `:ro` recon → write flip | role-boundary ## §3 G |

### Image (build-time — pinned images members reference)
| UC | Use-case | Citation |
|---|---|---|
| RBC-19 | toolchain-free coder image (#1494) — "the Coder reads, it does not compile" | role-boundary ## §3 F |
| RES-7 | per-target-repo toolchain images (per language profile) | rescue ## First testbed |
| ADM-19 / NSF-16 | image digest carried on `MemberCreated` → provenance/drift observable from the seam | admiral ## N8; self-extending ## N8 |

### Secret (resolve + redact; never a bare value)
| UC | Use-case | Citation |
|---|---|---|
| RBC-20 | least-privilege credentials — ACL split (#1549), fleet-credential through spawner (#1550) | role-boundary ## §3 E |
| CUR-10 | in-sandbox permit / execution grant (candidate Secret characteristic) | current ## P1 #724 |
| RES-14 | per-target-repo write creds, scoped (no cross-tree contamination) | rescue ## Doctrine ownership |

### Release (version/provenance gate — live build IS the declared basis; one daemon)
| UC | Use-case | Citation |
|---|---|---|
| CUR-5 | the redeploy ceremony — SHA fence, atomic, exactly one daemon | current ## P1 |
| RBC-13 | `just redeploy` SHA-fences atomically — **being re-expressed as declared-workload realization** (not reproduced) | role-boundary ## §3 G |
| ADM-19 / NSF-16 | N8 build-provenance / deploy-state telemetry — "is today's deploy the code in tonight's brief?" | admiral/self-extending ## N8 |
| RES-17 | continuous-mode Captain on the **customer's own substrate** — the ultimate backend-agnostic proof obligation | rescue ## Buyer story |

---

## 3. Straddles — vertical realization under a control-plane decision

The recurring shape: the **member realization reduces** (a declared Member through
the agnostic backend), while the **decision/policy/trigger half is control-plane**.
The map keeps these split; the seam is *where* the split falls.

| UC | Realization (IaC) | Decision (control-plane) | Citation |
|---|---|---|---|
| ADM-3 / RES-3,15 | spawn the Captain/officer Member (Provisioner) | Admiral *decides* to spawn + routes escalations | admiral ## N1; rescue ## N1 |
| ADM-7 | coder-container headcount per lane (Topology + Executor) | B11 *reserves/preempts* the lane (QoS) — **CB-8** | admiral ## B11 Capacity |
| ADM-11 / NSF-8 | per-Member network/mount/keyspace isolation (Topology invariant + adapter) | which tenants exist, sign-off policy (N7) | admiral/self-extending ## N7 |
| RES-4 | the engagement-Captain Member (service/context_bounded) | retirement criterion (`cfdb diff` clean N ticks, cadence) | rescue ## Sequencing |
| NSF-2 | the new officer rendered → reconciled (Render→reconcile, one path) | Commandant *authors* the role (intent) — **CB-E** runtime mutation | self-extending ## N1 |
| NSF-17 | the kill-switch *declared* in the deployment manifest (data) | the trust-tier *policy* that fires it (control-plane) — **CB-9** | self-extending ## product council |
| TFC-7 | `PendingTopologyApply` resume *triggers* a topology reconcile | the launch/pause/resume brief-FSM API | twelve-factor ## I3 |

---

## 4. Consumers — confirmed outside IaC, rolled up by class

Every entry here consumes the seam (the ratified boundary holds; none breaks it).

- **Class A (control-plane / intent / pure-data).** brief-lifecycle (CUR-11),
  dreaming spine (CUR-14), the **entire intelligence substrate** (INT-1/3/6/7/8/9/10
  — pure reducers over `agentry:verdicts`), officers/Admiral *function* (CUR-20/21),
  trace UI (CUR-18), N6 observability (NSF-7, RES-11), N2 doctrine loop (NSF-4),
  Captain-CLI (RBC-18), context-window curation (TFC-20), factors 14/15 (TFC-17/18).
- **Class B (scheduling / triggering / QoS — "IaC never models time").**
  MetaCaptain + Trigger taxonomy (CUR-13), `routine.tick`/`fleet.idle`/wake-up
  policy (ADM-9), **B11 QoS lanes** (ADM-6/15, RES-5 — the strongest single
  non-reducible stress), cost + spend-cap standing-orders (CUR-17), B9 portfolio
  intake fence (NSF-13), external/scheduled triggers (TFC-12), mid-flight
  interrupt/steer/queue disposition (CUR-19).
- **Class C (multi-fleet — composition ABOVE per-fleet topology).** Admiral holding
  `Vec<Arc<dyn Executor>>` (CUR-21, ADM-5, RES-3/14/15, RBC-22, NSF-8). **No
  use-case proposes a shared topology across fleets** — the danger is explicitly
  refused (admiral ## multi-Captain "they do not share storage or curation policy").

---

## 5. Genuine stresses → the new contested-boundary register (CB-5..CB-11)

These are the use-cases that do **not** cleanly reduce, surfaced independently by
multiple harvesters. Each is a boundary question (council-grade). **RATIFIED by the
Pass-3 council ([`RFC-unifying-iac.md ## 15`](../rfc/RFC-unifying-iac.md), 2026-06-21)**
— the leans below stand, with the council's sharpenings: `InfraBlocker` is a
two-referent homonym (substrate-fact → `topology:events`, agent-report →
`brief:trace`); CB-7 resolved as a verify-vertical over per-resource observe ports,
which **also resolved the pass-1 CB-1** (the resource owns the converge↔verify
invariant once); the B8 WAL is owned by a named **Governance** control-plane context.
Mirrored in [`HEXAGON-MAP.md ## Contested-boundary register`](./HEXAGON-MAP.md).

### CB-5 — Stream taxonomy: how many durable streams, and which are IaC-owned? *(dominant — INT, ADM, NSF, RBC, TFC)*
Pass-2's P2-BF-7 ratified **two** streams (`agentry:topology:events` +
`agentry:brief:{id}:trace`). The deeper sweep surfaces candidates for more, all
durable, all reduced by some consumer:
- **A governance / amendment write-ahead ledger (B8)** — *signed, ordered,
  immutable, written **before** the transition takes effect* (officer promotion,
  doctrine amendment, memory-tier transition). NSF-1/12 + ADM-10. NSF argues this
  is a **distinct class** (not the lifecycle seam): its WAL + signed semantics are
  ones `topology:events` does not claim. One control-plane transition (promotion)
  writes B8 (the decision) **and** triggers `MemberCreated` on `topology:events`
  (the realization) — two events, must not conflate.
- **`agentry:verdicts`** — the intelligence substrate's sole tap (INT-12). Is it a
  third stream, a reduction of `brief:trace`, or separate control-plane? Unresolved.
- **Per-role / per-officer success-metrics stream (B6)** — NSF-11, a cross-brief
  projection over `brief:trace`.
- **`InfraBlocker`** — RBC-21. An infra/environment fact: emit on `topology:events`
  (separable, reducer-safe) or `brief:trace` (per-brief agent signal)? Spec-less today.
- **Escalation / human-contact (I2)** — TFC-8 **resolves AGAINST** a new stream:
  it folds into the brief/I1 durable log. A clean *answer*, recorded.

The invariant to preserve (TFC-15, the sharpest): streams stay **single-concern**
or stateless-reducer replay is poisoned. The 12-factor "I1/I2/I4 are facets of one
log, not three stores" is the **brief-side** log and **must stay separate** from
`topology:events`. **The question to rule:** is the IaC seam *exactly*
`topology:events` (one stream IaC **owns** and emits), with `brief:trace`, the B8
governance WAL, verdicts, and metrics all being **control-plane streams** the
control plane owns and reducers fold? **resolution: PENDING.**

### CB-6 — Reconciler scope: Topology container-reconcile vs control-plane FSM/registry reduction *(RBC — highest single-file signal)*
`role-boundary-cut`'s "daemon reconciling" Reconciler **fuses** container-headcount
reconcile (the IaC Topology hexagon loop) with brief-FSM repair
(`WallClock`/`StaleTrace`/`NoState`/`FsmAdvancement` — RBC-1), team-registry heal
(#1547/#1548 — RBC-23), and terminal-monotonicity CAS (#969 — RBC-24). The ratified
design **separates** Topology-reconcile (Member headcount/characteristics) from
control-plane reduction (`fold(initial, topology_events) → ActualTopology`). The
roadmap's single Reconciler is **broader** than the Topology hexagon's loop — and
it already pre-splits temporally (reaper-axes now, `FsmAdvancement` post
engine-isolation), evidence the fusion strains. **Is the Reconciler the Topology
hexagon's loop, a control-plane reducer, or one fused engine?** `StaleTrace` reading
`brief:trace` inside the topology loop crosses the CB-5 two-stream line.
**resolution: PENDING.**

### CB-7 — A Provisioner `verify` GATE concern, distinct from per-member `probes` and FleetObserver `observe`? *(RBC)*
Three distinct observe/verify surfaces surfaced: `ProvisionCheck`
(whole-environment, **bootstrap-time GATE before reconcile begins** — RBC-11),
`SubstrateProbe` (mid-flight **single-container** liveness — RBC-2), and
`FleetObserver` (fleet-wide observe → ActualTopology — CUR-22). The ratified seam
names Executor/Provisioner/FleetObserver; `ProvisionCheck` is a **verify gate**,
not the fleet-observe port nor a per-member `probes` characteristic. **Does the
Orchestrator seam need a fourth `verify` concern, or is it a Provisioner method?**
**resolution: PENDING.**

### CB-8 — Container concurrency: headcount (IaC) vs QoS reservation/preemption (control-plane) *(ADM)*
B11's four capacity dimensions are three pure-QoS (token budget, queue slot,
captain attention) **plus one that straddles**: coder-container concurrency
(ADM-7). Headcount per role is a Member characteristic (IaC converges it);
*reserving/preempting* it is QoS (control-plane). Proposed cut: control-plane
decides target headcount per lane, IaC converges it, a preemptive kill goes through
the Executor `signal`/`retire` port. **Who owns "preempt a running container to
free a lane slot"?** **resolution: PENDING** (lean: control-plane decides, IaC
converges, kill via the port).

### CB-9 — Declared control-plane capability: kill-switch / trust-tier in the deployment manifest *(NSF)*
NSF-17 asks a control-plane primitive (the kill-switch, the tiered-trust gate) to
live **structurally IN the declarative deployment manifest, not per-promotion.**
This straddles the ratified boundary: control-plane is *outside* IaC and consumes
the seam — yet a *declared* kill-switch is desired-state data, which is IaC's job.
**Is the kill-switch a topology-level declared field, or just where the operator
wires a control-plane policy?** **resolution: PENDING.**

### CB-10 — `engine-core` placement: below the Topology hexagon, or beside it? *(RBC — map gap, likely out-of-IaC)*
`role-boundary-cut` §3 C makes agentry a generic step-chaining engine (`engine-core`,
zero domain deps, `Step`/`Recipe`/`Rule`/`StepOutcome` — RBC-8). This is the
**same dependency-rule-pointing-inward** as "name no backend," one layer up
("name no domain"). The Topology reconcile loop **runs on** this engine; the design
names neither `engine-core` nor where Topology sits relative to it. Likely
out-of-IaC-scope (it is the control-plane spine), but the **map must note the
seam** so the Topology hexagon's loop is not conflated with the generic FSM engine.
**resolution: PENDING** (lean: engine-core is the substrate the reconcile vertical
composes on, outside the IaC hexagon set — note, do not absorb).

### CB-11 — Substrate compute as a declared member? *(INT — minor)*
The intelligence substrate's one fuzzy step (INT-4, an LLM judge) is the single
place a pure-data consumer might need a **Member** to run. **Does it run in-process
(consumer) or as a declared topology member (Render/Image/Topology)?** Minor;
**resolution: PENDING** (lean: if it executes a model, it is a declared `per_brief`
member like any verifier — already covered by the member model).

### CB-12 — Multi-tenancy: co-tenant cross-member isolation vs composition-above (multi-fleet) *(ADM, NSF, RES — first-class, operator-flagged)*
agentry's **product** is running **multiple projects concurrently, multi-tenant**.
Pass-2's P2-BF-3 ruled "multi-fleet = composition ABOVE per-fleet topology (N
topologies + N backends)" — but that ruling **collapses two distinct isolation
models** the product needs both of:
- **(a) Multi-fleet (settled).** N `target_repo`s → N topologies → N backends;
  Admiral holds `Vec<Arc<dyn Executor>>`; isolation by *separate backend*. Clean
  (ADM-5, RES-15, RBC-22).
- **(b) Co-tenant within one backend (under-specified).** Multiple tenants'
  members on **one** shared backend, isolated by **per-tenant rendered
  characteristics** (network scope, mounts, keyspace, secret-scope) **plus a
  Topology cross-member invariant** — "no member reads/writes another tenant's
  state" (ADM-11, NSF-8 — *"asserted by the B7 spawner contract extension"*). This
  is **directly parallel to three-store isolation**: a cross-member invariant the
  Topology hexagon owns, realized by Render-per-tenant, **bisect-testable** via the
  B7 contract (fake the port → assert the rendered member carries the isolating
  network/mount/keyspace; contract-test the real adapter enforces it).

The data-plane instance is the doctrine isolation — *"a quirk of qbot-core's domain
must not leak into the yg/glean Captain's reasoning"* (ADM-4), per-`target_repo`
cfdb keyspace / lesson slice / memory tier (ADM-4/8/17/21, RES-3/6/14). **The
question to rule:** is tenant isolation (a) only composition-above, or (b) also a
first-class Topology cross-member invariant within a shared topology — and is the
B7 contract the bisect-test for it? **resolution: PENDING** (lean: (b) is a
Topology cross-member invariant keyed on a generic `tenant`/`target_repo` tag,
realized by Render, verified by the B7 contract — the three-store-isolation shape
generalized; co-tenancy on shared infra is the product default, separate-backend
the hardened-isolation upgrade).

---

## 6. Member-characteristic enrichments surfaced *(refines the Member model)*

The deeper sweep grounds the abstract characteristic list (image/mounts/env/
resources/network/probes) against the **real** envelope fields the roadmaps name.
All are *data on a Member* (declare-don't-express); none is a new structural axis.

| Characteristic | Surfaced by | Note |
|---|---|---|
| `lifecycle ∈ {service \| per_brief \| context_bounded}` | ADM-1/18, NSF-15 | confirmed; council members = canonical `context_bounded`; "retires when engagement exits" = `context_bounded` decided by a control-plane event, **not** an IaC timer |
| `headcount` (scale) | RES-16, ADM-20 | sub-fleet / N-variant; drives TopologyDiff missing/surplus |
| `store_endpoint` override (`container_redis_url`) | CUR-6/16, ADM-17 | per-role/per-concern store binding; **generalizes** the three-store invariant with a per-target-repo dimension |
| `image` + `image_digest` | ADM-19, NSF-16, RBC-19 | digest on `MemberCreated` makes provenance/drift observable from the seam; toolchain-free coder image |
| `placement: Option<Locality>` | RES-17, RBC-22 | confirmed (reuse existing `Locality`); foreign-substrate Captain + node-class partition; adapter interprets |
| `resources` | RBC-6, ADM-15 | per-role memory ceiling + PSI sampler; compute-heavy backtester |
| `mounts` incl. `BriefWorkspace` | RBC-16, RES-6 | per-brief `:ro` recon→write flip; per-engagement target_repo tree |
| `entrypoint`, `bootstrap`, `binaries` | RBC-15/19 | **BINDING:** `bootstrap`/binary-provisioning MUST resolve to **Image bake-in**, never spawn-install (`feedback_iac_declare_dont_express`); a Render verb naming an apt/install-at-spawn is the anti-pattern |
| `permits` / allowed-tools | CUR-10, RBC-15 | the execution grant; Secret-adjacent (resolve + redact) |
| `store_role` tag (state\|sccache\|test) | pass-2; RBC-12 | the generic cross-member-isolation key |
| `target_repo` binding | ADM-4, RES-6/7 | **a Render-from-payload input** (clone mount + per-repo index/keyspace), not a new structural field |

---

## 7. New verticals for the incidence matrix

Beyond the five pass-2 verticals (bootstrap / redeploy / spawn-a-brief / reconcile-
fleet / verify-fleet), the sweep names:

| Vertical | Threads | Trigger → outcome | Source |
|---|---|---|---|
| **Portfolio dispatch** | Topology ← Executor (headcount N) | fan-out N per-brief members → signal-select → kill losers | ADM-20, NSF-6 (N3) |
| **Bootstrap-verify gate** | Provisioner (verify) ← FleetObserver | declared env → whole-environment verdict **before** brief work runs (`ProvisionCheck`) | RBC-11 |
| **Kill-switch / freeze** | Topology ← Executor | declared headcount → 0 (drain), SHA-fenced; operator-triggered | ADM-12, NSF-14 (B10) |
| **Engagement rescue** | Render ← Image, Secret; Topology ← Orchestrator | per-target-repo Captain Member on **foreign** substrate, retires at engagement exit | RES-3/6/7/17 |
| **Multi-host failover** | Topology ← Executor(Nomad), FleetObserver | second host → reconcile-by-replay (stateless reducer) | TFC-14 (#728) |

`engagement rescue` and `multi-host failover` are the **highest-leverage
backend-agnostic proof obligations** — they put a declared Member on a substrate
agentry does not host (RES-17) or a second backend (TFC-14): the concrete
"could a `NomadExecutor` consume the same `Member` unchanged?" test.

---

## 8. The event-stream taxonomy — the dominant refinement

The operator named **event-driven architecture** a priority, and it is where the
sweep concentrated. Synthesis of CB-5 across five files:

```
                       DURABLE STREAMS (each single-concern; mixing poisons replay)
  ┌─────────────────────────────────────────────────────────────────────────────┐
  │ agentry:topology:events     IaC EMITS. MemberCreated{image_digest} |          │
  │   (IaC-OWNED — the seam)     MemberLivenessChanged | ContainerExited{attrib} | │
  │                              ContainerSignalled | MemberRetired                │
  │       → reducer: fold(initial, topology_events) → ActualTopology               │
  ├─────────────────────────────────────────────────────────────────────────────┤
  │ agentry:brief:{id}:trace     per-brief agent NDJSON. control-plane.            │
  │   (CONTROL-PLANE)            I1 brief-state + I2 escalation + I4 failover       │
  │       → reducer: fold(initial, brief_events) → BriefState/Verdict              │
  ├─────────────────────────────────────────────────────────────────────────────┤
  │ governance / amendment WAL   CONTROL-PLANE. signed, ordered, write-AHEAD       │
  │   (B8 — CONTESTED, CB-5)     (officer promotion, doctrine amendment, …)        │
  │       → N6 read path / N7 policy hooks                                         │
  └─────────────────────────────────────────────────────────────────────────────┘
   open assignments (CB-5): agentry:verdicts · per-role metrics (B6) · InfraBlocker
```

**The load-bearing claims the sweep established (to be ratified):**
1. **`topology:events` is the only IaC-owned stream** — a Published Language owned
   by the Topology context, in `topology-ports`, consumed inward. IaC *emits*;
   control plane *reduces*. (P2-BF-7, confirmed.)
2. **`brief:trace` is control-plane** — I1/I2/I4 are facets of *this* log, not the
   topology stream (TFC-15). The 12-factor "one log, not three stores" is the
   brief side; it must **not** absorb `topology:events`.
3. **A third, governance WAL exists** (B8) with stronger semantics (signed,
   ordered, write-ahead). Whether its audit contract bleeds onto `topology:events`
   (must member-lifecycle events also be signed/ordered?) is **open** (CB-5).
4. **Cross-cutting signals need explicit homes** — `InfraBlocker` (CB-5/CB-11
   adjacent), `agentry:verdicts`, per-role metrics. Mis-assignment poisons replay.
5. **`MemberCreated` should carry the realized `image_digest`** so deploy-provenance
   drift (N8) is observable from the seam without a side channel (ADM-19/NSF-16).

---

## 9. Multi-tenancy + multi-project — first-class *(operator priority)*

agentry's product is **running multiple customer projects concurrently, multi-
tenant**. This is not a Class-C footnote; it is a primary axis the decomposition
must serve, and the sweep shows it lands in **two distinct isolation models** pass
2 collapsed (CB-12):

- **Separate-backend (multi-fleet).** Per-`target_repo` topology + backend; Admiral
  composes above with `Vec<Arc<dyn Executor>>` (ADM-5, RES-15, RBC-22). Hardened
  isolation; settled.
- **Co-tenant (shared backend).** Many tenants' members on one backend, isolated by
  **per-tenant Render characteristics** + a **Topology cross-member invariant** —
  *"brief A cannot read/write brief B's state, asserted by the B7 spawner contract"*
  (ADM-11, NSF-8). The product default; under-specified.

**Where it lands in the hexagons:**
- **Topology** owns the *tenant-isolation invariant* (generalizes three-store
  isolation, keyed on a generic `tenant`/`target_repo` tag) — **bisect-testable**.
- **Render** parameterizes **per-tenant** characteristics: `target_repo` clone
  mount, per-repo cfdb keyspace, per-repo lesson/memory slice (index/keyspace),
  network scope (ADM-4/17, RES-6).
- **Secret** scopes per-tenant credentials (per-repo forge token; no cross-tree
  reach — RES-14).
- **B7 spawner contract** is the **isolation bisect-test** (fake the port → assert
  the rendered member carries the isolating network/mount/keyspace; the real adapter
  enforces it). This is the single highest-value contract obligation the design has.

The doctrine instance — *"a quirk of qbot-core's domain must not leak into the
yg/glean Captain's reasoning"* (ADM-4) — is the data-plane face of the same
invariant.

## 10. Memory features — stores are members; curation is a consumer

The memory spine (Core hot / Recall warm-Meilisearch / Archival cold; `LessonStore`,
`RedisHandoffStore`, per-repo lesson slices; the Archivist; the intelligence-
substrate valuation layer) splits cleanly across the IaC boundary:

- **Memory STORES = declared members (IaC).** Each tier store is a `service`-
  lifecycle Member behind the **Provisioner** port. NSF-5 states the invariant
  verbatim — *"the memory layer must not be hard-coupled to the orchestration
  substrate; tier ownership stays decoupled from Redis/Meilisearch"* — which **is**
  "agentry names no backend above the port." Per-tenant tier slices are the CB-12
  cross-member isolation invariant + Render parameterization (ADM-8 provisions the
  slice at role-instance creation; ADM-21 RedisHandoffStore + per-repo keyspace).
- **The Archivist = a curator role-member.** Role-*type* (curator) is intent-layer
  only; IaC sees a `service`/`context_bounded` member (ADM-8, CUR-611).
- **Memory CURATION/VALUATION = control-plane consumer (Class A).** Tier transitions,
  novelty, lesson ranking, `BriefOutcome` — the **entire intelligence substrate**
  (INT-1..10) is a *reducer* over the seam + the stores. It **depends on** the
  three-store isolation invariant (INT-11) — a consumer *respecting* a declared-
  member invariant (the port↔consumer adjacency of
  `feedback_port_adapter_not_split_brain`), **not** a split-brain.
- **Memory events split by the CB-5 taxonomy.** A *memory-tier transition* is one of
  the **B8 governance-WAL** transition kinds (NSF-1) — control-plane, **not**
  `topology:events`. A tier *store's* lifecycle (`MemberCreated` for the store
  container) is `topology:events`. Two events, two streams, one feature — the clean
  split CB-5 must preserve.

## 11. Dreaming feature — extensible by design *(operator priority — "may extend later")*

The dreaming spine (post-mortem clusterer → `LessonCouncil` → fence-proposer →
doctrine/code-amendment briefs; "sleep-time consolidation" on fleet-idle;
`CrystallizingDrift`) is the fleet's self-improvement loop (CUR-14, NSF-4, the
intelligence substrate). Its IaC footprint, and why "may extend later" is the
load-bearing constraint:

- **The loop is a control-plane CONSUMER (Class A)** — a reducer over the durable
  streams that emits *intents* (briefs, fences, doctrine amendments) above the seam.
  It owns no hexagon.
- **Its crew are declared members** — Diagnostician / Architect / Transformer /
  Lesson-Council agents are `context_bounded` (council) or `per_brief` role-members
  (role-type intent-only). Idle-triggering is control-plane (IaC never models time).
- **Its outputs ride the B8 governance WAL** — a doctrine amendment is a B8
  transition (NSF-1), not `topology:events`.
- **"May extend later" ⇒ the event seam is the extensibility guarantee.** The
  dreaming feature will grow arbitrarily (self-extending fleet, dreaming-in-rescue
  R0). It can only extend **without re-architecting IaC** if it remains a pure
  *reducer over durable, replayable streams* — which is exactly the CB-5/event-
  driven keystone. **Dreaming is the strongest argument for making the stream seam
  first-class and durable:** every future dreaming capability is another `fold(...)`
  over the same streams. If the seam is right, dreaming extends on the consumer side
  forever and IaC never moves.

## 12. The objectives the next council re-derives against — and its revision mandate

The through-line of objectives across this conversation, in priority order. The
Pass-3 council weighs **every** contested boundary (CB-1..CB-12) and the whole
decomposition against these — **with explicit authority to revise the RFC entirely
(re-derive the hexagon set, ports, and verticals) if a different shape serves them
better.** The existing six-hexagon RFC is the **strong prior, not a settled
constraint.**

| # | Objective | Where it bites |
|---|---|---|
| O1 | **Verticals** — behaviour end-to-end threading hexagons, composed at a binary | §7 incidence matrix; the recompose half of the RFC |
| O2 | **Hexagons testable in isolation** — bisect at the port (the acceptance criterion for "insulated") | every port; B7 contract (NSF-9); CB-7 |
| O3 | **Topology-centric → backend executor/orchestrator** — agentry declares + reconciles, transmits intents, names no backend | Executor/Provisioner/FleetObserver seam; CB-6, CB-8; the #728/foreign-substrate proofs |
| O4 | **Event-driven architecture** — durable streams; IaC emits, control-plane reduces | **CB-5 (the dominant refinement)**; §8 stream taxonomy |
| O5 | **Multi-project / multi-tenant** — co-tenant isolation as a Topology invariant | **CB-12**; §9; the B7 contract |
| O6 | **Memory features** — tiered stores as members; curation as consumer | §10; CB-5 (memory-transition WAL) |
| O7 | **Dreaming feature (extensible)** — a reducer that grows without moving IaC | §11; CB-5 (the seam IS the extensibility) |

**The Pass-3 council** ran CB-1..CB-4 (carried, granularity) + **CB-5..CB-12 (new)**
against O1–O7. It was **council-grade** (§2b, four-lens agent-team), not implementation
detail, and **convened + ratified 2026-06-21** ([`RFC-unifying-iac.md ## 15`](../rfc/RFC-unifying-iac.md)):
holding its standing mandate to revise the RFC entirely, the council **declined** — the
six-hexagon decomposition stands, two additive first-class promotions (event seam +
co-tenancy invariant), no new hexagon; CB-7's resolution also closed the pass-1 CB-1.
This register survives as the invariant evidence base the ruling was derived from.
