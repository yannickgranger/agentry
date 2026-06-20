# RFC: Executor port — node/executor-agnostic agent execution from day zero

Status: DECIDED — council GO verdict (§9); Executor-port foundation CLOSED (#724/#725/#726/#727 merged). Remaining: multi-host backend (#728, open) and the §6 deletions (FSM variants / `passthru_env` / legacy `PodmanSpawner` path) not yet retired on develop — see §6. (Was: DRAFT for council.)
Author: captain (Claude), 2026-05-20
Decision driver: operator — scalability must be BAKED IN, not migrated to. agentry must be node/executor-agnostic from the first commit. "Today my workstation, tomorrow my homelab, the day after multi-cloud" must be a backend/config swap — never a rewrite. And: do not re-invent a bad Nomad.

## 0. Requirement (non-negotiable framing)

**Where a role-run executes is configuration, not architecture.** The domain (the methodology: brief FSM, message-graph DAG, gate/verdict semantics, dreaming) MUST NOT contain a single token that names *how* or *where* a role agent runs — no podman, no host address, no image SHA, no Nomad, no node. Execution lives entirely behind one boundary: the **Executor port**.

This is an invariant present from day zero, not a destination:
- **Today** — backend = local podman on one workstation.
- **Tomorrow** — backend = the homelab.
- **After** — backend = multi-cloud (OVH, OVH2, …, growable to N), nodes spanning public + NAT'd networks.

Each step changes ONLY which Executor adapter is configured. The domain code is byte-identical across all three. If a topology change forces a domain change, the abstraction has failed.

## 0.1 Governing principle — stand on giants; author only the seam

Every concern below is solved, at scale, by an established project. We adopt those; we do not reimplement them. The **only** thing agentry authors is the thin Executor port — and that is itself a textbook pattern (hexagonal ports-and-adapters, already used in this codebase), not an invention.

| Concern | Giant we stand on | What we therefore REFUSE to build |
|---|---|---|
| Cross-VM scheduling / placement / bin-packing | Nomad or k8s | a scheduler, a bin-packer, raft/consensus |
| Container runtime + per-run isolation | OCI / podman / containerd | a container manager |
| Cross-host + NAT networking | Tailscale / WireGuard (+ Consul Connect) | an overlay / VPN |
| Service discovery | Consul / k8s DNS | a service registry |
| Config + secrets | Consul KV / Vault | a config or secret store |
| Orchestrator wire protocols | Nomad API crate / `kube-rs` / podman API | protocol clients |
| Run event envelope | CloudEvents (optional, for the stream) | a bespoke event format beyond the domain payload |
| The adapter boundary itself | Hexagonal architecture | a novel architecture |

The litmus: **if a line of agentry code does a job that has an industry-standard giant, it is a bug.** The Executor port exists precisely so the giants are swappable — coupling directly to one orchestrator's API everywhere would be *less* "on giants' shoulders," because it locks us to a single one.

## 1. Problem — agentry has NO executor boundary; execution leaks into the domain

A `Spawner` trait already exists (`spawner.rs:101`) — but it is the WRONG SHAPE and already leaks: its sole method is `run_agent(ctx, conn: &mut ConnectionManager) -> AgentOutcome`, i.e. it (a) fuses spawn+tail+permit-kill+wait+verdict into one synchronous call, and (b) takes a Redis connection straight into the signature — infra leaking into the port on day one. So the boundary nominally exists but does not isolate execution; concerns have leaked everywhere, and every recent outage is a symptom:

| Leak | Symptom |
|---|---|
| host loopback Redis addr assumed reachable | container `Connection refused` (post-mortem-clusterer) |
| `host.containers.internal` (single-host only) | no multi-host story AT ALL |
| per-binary build SHA + 15-binary fence | `ContainerSHAStaleness` brick (#713) |
| host-process swap script (now-removed `captain-redeploy.sh`) | installed 2 of 14 runners (#713) |
| ephemeral git worktree owned by the daemon | commit deleted mid-flight (#710) |
| `passthru_env` threading | dropped config (#684) |

None of these are bugs to keep patching. They are the **absence of an executor abstraction** showing through. A node-agnostic system cannot be reached by fixing them one by one; it requires the boundary.

## 2. Decision — introduce the Executor port as a first-class domain boundary

The domain dispatches role-runs through an **Executor port** and consumes results from it. It never names a backend. Backends are pluggable adapters selected by config:

- `LocalPodmanExecutor` — workstation, **today**. (This is `spawner.rs` refactored *behind the port* — same behavior, now an adapter.)
- `NomadExecutor` — homelab / multi-cloud. Delegates scheduling to an installed Nomad cluster over a mesh overlay (Tailscale/WireGuard) so NAT'd homelab + public cloud are one flat network.
- `K8sExecutor` — alternative (kube-rs), if k8s ecosystem is preferred.

Node/executor agnosticism is then true **by construction**, from the first commit — not bolted on later.

## 3. Resolving the three options — they are LAYERS, not alternatives

The operator framed the space as: "either create a solution, or take libs, OR install a multi-VM orchestrator." The correct answer is **all three, at different layers** — and the trap is doing the first one wrong:

1. **CREATE (ours, thin):** the Executor *port* — the abstraction. This is the ONLY thing we build. It is domain-shaped (speaks role / brief / permit / outcome), small, and owns no scheduling.
2. **TAKE LIBS (in the adapter):** inside each backend, use the established client library — the Nomad API crate, `kube-rs`, the podman API. We do not reimplement protocols.
3. **INSTALL ORCHESTRATOR (the multi-VM backend):** the `NomadExecutor`/`K8sExecutor` adapter delegates real cross-VM scheduling to an installed Nomad/k8s cluster. We dispatch; we do not schedule.

> **The rejected interpretation — the bad-Nomad trap:** "CREATE a solution" must NOT mean "build our own multi-VM scheduler." That is precisely re-inventing a bad Nomad. We create the *port*; we *borrow* the lib; we *install* the orchestrator for the actual scheduling. Anyone who finds themselves writing placement/bin-packing/raft/health-gossip inside agentry has crossed the line.

## 4. The port contract (the heart of the RFC)

The port must be expressive enough for a real multi-VM backend yet name nothing backend-specific. Sketch (Rust trait, domain vocabulary only):

```
trait Executor {
    // Dispatch a role-run. RoleSpec is domain: role kind, payload, permit,
    // resource ask, placement *intent* (e.g. Locality::Bulk | PublicIp),
    // workspace ref. Returns an opaque handle.
    async fn dispatch(&self, spec: RoleSpec) -> Result<RunHandle, ExecError>;

    // Live event stream for the run (NDJSON role events). This is what the
    // permit broker + verdict collector consume. Backend-neutral.
    fn events(&self, h: &RunHandle) -> EventStream;

    // Enforce a permit decision mid-run (kill-on-violation). The domain
    // decides; the backend executes the stop.
    async fn signal(&self, h: &RunHandle, sig: RunSignal) -> Result<(), ExecError>;

    // Terminal outcome.
    async fn await_outcome(&self, h: &RunHandle) -> Result<RunOutcome, ExecError>;
}
```

Capabilities the contract REQUIRES every backend to provide (so they stay backend concerns, never leaking into the domain): version/image pinning, config + secret injection, isolation (fresh sandbox per run — agentry's IAM property), resource limits, placement by domain *intent* (not by node name). The council must pin the minimal-yet-sufficient surface (Open Q1).

**The permit broker** (`spawner.rs:545-617` today — tails the live stream, kills on a `ToolCall` permit violation) is reframed cleanly here: it is a **domain consumer of `events()` + `signal()`**, not part of any backend. LocalPodman implements `signal` as `podman stop`; Nomad as `nomad alloc stop`. The capability is in the contract; the policy stays domain. (This was nomad-fit's load-bearing seam — the port dissolves it.)

## 5. Boundary + anti-drift (carries the council's litmus, reframed)

- The domain (`orchestrator-types`, the FSM, the DAG walker) and the daemon's brief loop name **only** `Executor` + domain types. No `podman`, `nomad`, image SHA, host address, or node anywhere above the adapter.
- Execution detail lives ONLY in `executor::<backend>` adapters.
- **arch-check / cfdb ban-rule:** any `podman|nomad|kube|image|sha|host\.containers|loopback|rewrite_url|placement|bin.?pack|raft` token outside `crates/**/executor/<backend>/**` is a violation. (domain-boundary lens to finalize the predicate.)
- The FSM stays domain (it dispatches *through* the port). Redis stays the domain event/state substrate. Config/discovery/secrets become backend concerns behind the port.

## 6. Net-new vs deleted

- **Net-new (small, ours):** the `Executor` trait + `RoleSpec`/`RunHandle`/`RunOutcome`/`EventStream` types + the `LocalPodmanExecutor` adapter (a refactor of `spawner.rs`, not new behavior).
- **Deleted as adapters absorb them:** direct podman coupling in `daemon.rs`; the SHA fence + multi-binary + host-process swap path (carried today by `just redeploy`, previously by the now-removed `captain-redeploy.sh` — a backend's deploy + version-pin concern; local: build; Nomad: digest-pinned image); `rewrite_loopback_redis_url` + `host.containers.internal` (a backend's addressing concern — Nomad+Consul/mesh resolves it); `passthru_env` (a backend's config-injection concern). The `Reason::ContainerSHAStaleness` / `DaemonRestartedDuringExecution` FSM variants were to be deleted with the infra that produced them. **Develop status (2026-06-02): not yet deleted** — `lifecycle.rs` still defines both variants, `passthru_env` is still threaded in `spawner.rs`, and the legacy `PodmanSpawner` path coexists with the new `Executor` port (#725 landed `LocalPodmanExecutor` but did not retire the old path). These deletions remain outstanding.

## 7. Sequencing — no migration, no one-way door, domain never moves

1. Define the `Executor` port + domain types. (pure, testable, zero behavior change)
2. Refactor `spawner.rs` into `LocalPodmanExecutor` behind the port. Daemon dispatches through `Executor`. **Ships on the workstation today; identical behavior; proves the boundary.** This alone retires the direct-coupling class.
3. Add `NomadExecutor` (Nomad lib) + a mesh overlay (Tailscale) when first deploying to homelab/cloud. Selected by config. **Domain untouched.**
4. Add nodes (OVH, OVH2, …) = register Nomad clients on the mesh. No code change.

There is no "single-host phase to escape." Step 2 is already executor-agnostic; steps 3-4 are config + a second adapter. The risky operational cost (Nomad on rootless podman across NAT — see ops-migration lens) is paid only when you actually deploy multi-host, and it is contained to ONE adapter, behind a tested port.

## 8. Open questions for the council (re-tasked under THIS framing)

1. **Port surface.** Minimal `Executor` trait that is backend-neutral yet expressive enough for Nomad placement constraints, resource limits, and image pinning. What's in, what's out?
2. **Workspace.** Is the per-brief git worktree (#710) a domain concept or a backend capability (Nomad artifact/volume, k8s PVC)? Where does it sit relative to the port?
3. **Permit broker via the port.** Is `events()`+`signal()` sufficient for kill-on-violation across backends, or does Nomad's log-stream latency degrade enforcement vs the local inline tail? Acceptable?
4. **Placement intent vocabulary.** How does the domain express "bulk → homelab, public-IP → cloud" as backend-neutral *intent* (not node names)?
5. **Anti-drift predicate.** Finalize the cfdb ban-rule that keeps execution tokens out of the domain.
6. **Tool inside the multi-VM adapter.** Nomad vs k3s for the orchestrator the `NomadExecutor`/`K8sExecutor` talks to (this is now an *adapter-internal* choice, not an agentry-architecture choice — which is the point: it's swappable).

## 9. Council resolutions (decided — supersede the sketch above where they conflict)

Four lenses deliberated. Decisive resolutions:

**R1 — Permit enforcement moves INTO the sandbox; it is NOT an `events()`+`signal()` concern.** (Resolves the decisive objection that "domain byte-identical" is impossible for kill-on-violation.) Today the kill is an *inline* stdout-tail loop that `podman stop`s sub-second (`spawner.rs:545-617`); splitting it across a stream + RPC inserts log-shipping latency (Nomad `alloc logs -f` → seconds) and turns a security guarantee into a race. Fix: the role-runner self-enforces its **already-signed permit** pre-tool-call, *inside* the sandbox, inline, on every backend. `signal()` is reduced to the out-of-band operator/abort path (latency-tolerant). This is what makes the domain genuinely backend-identical — enforcement leaves the port entirely. **This is a hard precondition; pin the latency contract before freezing the trait.**

**R2 — Build the MINIMAL port from the real LocalPodman shape first; let the real `NomadExecutor` reshape it.** Do NOT freeze the general 4-method async port against zero remote backends — the existing `Spawner` trait is proof of that trap (it leaked `conn` from one impl). BUT: `RunHandle` must be a **serializable, backend-reconstructible ID** (container name / alloc ID), not an in-process child handle — because daemon-restart resume (`daemon_resume::reattach_brief`) must re-attach `events()`/`signal()` to an already-running role. Even LocalPodman needs this today. So the minimal port = `dispatch → serializable handle`, `events(handle)`, `signal(handle)` (out-of-band), `await_outcome(handle)`, all re-resolvable from the persisted handle. Remove the `conn: &mut ConnectionManager` leak.

**R3 — Workspace: domain owns the allocation *decision* + lifecycle (opaque `WorkspaceRef`); backend owns the *substrate*.** The disagreement-park commit (#710) must be **pushed to the remote forge branch** before the done event — not just committed locally. On multi-host, re-dispatch after `CaptainAccepted` lands on a *different node* with no local worktree; the durable anchor is the remote branch (same pattern the shipper/ci-watcher already use). `WorkspaceRef` = a local path (LocalPodman) OR `(repo_url, branch_ref)` (any multi-host backend). **Note: PR #721's local-worktree-reuse fix is correct for LocalPodman but does NOT survive multi-host — the NomadExecutor requires push-to-remote.**

**R4 — `RoleSpec` carries domain INTENT only; backend resolves to native.** Role *kind* (`"coder-claude"`), NOT image/digest (backend resolves the digest). `ResourceClass::{Bulk,Realtime}`, NOT `cpu="500m"`. `Locality::{Bulk,PublicIp,Trusted}`, NOT node names/constraints. `WorkspaceRef`, NOT host path. Permit. **Sharpest crack: `RoleSpec.image`/`version`** — someone will add an image field "just for local, temporarily" and every backend inherits it. Structural guard: `RoleSpec` lives in `orchestrator-types` and must compile with **zero** references to `orchestrator_runtime::executor::*` (compiler-enforced); every `RoleSpec` field's type must have a `specs/concepts/` entry (no spec ⇒ not domain).

**R5 — Anti-drift cfdb predicate (finalized).** Match execution tokens (`podman|nomad|kube|image_sha|container_sha|host_containers|loopback|rewrite_url|passthru_env|placement|bin_pack|raft|alloc_id|job_spec`, case-insensitive) on Items in `orchestrator_types::*` (zero exceptions), `orchestrator_runtime::*` **except** `orchestrator_runtime::executor::*` (the only carve-out, by qname not path-glob), and `agentry_role_runtime::*` (zero exceptions). Name-matching is gameable (`image_ref: Option<String> // backend hint` slips through) — so the compiler guard in R4 is the durable enforcement; the cfdb rule is the cheap tripwire.

**R6 — Placement intent → Nomad mapping (adapter-internal).** Tag nodes at agent config (`node.class`, `node.meta.public_ip`); adapter maps `Locality::Bulk → affinity` (soft, prefer-bulk-spill-to-edge), `Locality::PublicIp → constraint` (hard, correctness). Domain ships `Locality`, never sees a constraint stanza.

**R7 — Topology / quorum discipline.** Mesh overlay (Tailscale hosted; headscale as self-host exit) is the substrate floor — it *deletes* the loopback/`host.containers.internal` class (redis = MagicDNS name everywhere). Raft servers on the public, always-on, **rootful** nodes (OVH/OVH2/…) — never the NAT'd homelab; homelab/workstation are clients only. **Run 1 server until a 3rd always-on public node exists, then 3 — never 2.** Rootful on the server/heavy nodes erases most of the rootless-podman cgroups/socket cost; reserve rootless for trusted-local bulk clients.

**R8 — The go/no-go gate is the port contract across TWO real hosts over the tailnet** (workstation rootless client + one OVH rootful server): `dispatch(Locality::PublicIp)` lands on OVH not locally; `events()` streams back; `signal()` kills mid-run within the permit window (measured, not assumed — R1); `await_outcome()` terminal; reaches redis by MagicDNS name; survives an OVH reboot + a workstation relogin. The binary install is NOT the gate.

**Deferred:** Nomad-vs-k3s as the first multi-VM backend is adapter-internal and swappable; decide when the second backend is real (k3s's larger LLM-training-corpus is a genuine asset for an LLM-debugged fleet — a real, non-decisive factor).

**Verdict: GO on the Executor port.** The two decisive objections (permit-kill latency; premature abstraction from one backend) are both *answered* — by in-sandbox enforcement (R1) and build-minimal-from-the-real-backend (R2) respectively — not waved away. Proceed with R1–R2 as hard preconditions and R3–R8 as the contract.

---

## 10. Crate home + operational seam reconciliation (2026-06-20) — the `execution-podman` adapter + the widened port

A four-lens field-council (DDD / Clean-Arch / SOLID / rust-systems, agent-team) audited
**every** podman occurrence in the tree (ground evaluation) and then designed the
architecturally-correct insulation toward the IaC-ideal. This section records the converged
decisions that touch this RFC. Source: `council/podman-audit/ground-ledger.md` (the diagnosis)
and `council/podman-audit/phase2/target.md` (the design). The Executor port (R2/§4) is
unchanged in spirit; this **finishes** the realisation it left "outstanding" (§6).

### The defect this closes
The per-brief Execution podman adapter **has no crate identity.** Its realisation is forked
across three homes — `provisioning-podman/{agent_lifecycle,workload}.rs` (a *substrate* crate it
does not belong to; landed by the operational-lifecycle slice), `orchestrator-runtime/src/spawner/*`
(the literal-bearing `podman run`/`stop`/`kill`/`rm`/`port`/`inspect`, inside the high-level daemon
crate), and `orchestrator-runtime/src/executor/localpodman.rs` (a *module*, not a crate). §6's
"`LocalPodmanExecutor` adapter (a refactor of `spawner.rs`)" + the legacy `PodmanSpawner`
coexistence "not yet deleted" is exactly this unfinished keystone — the "§722 S3 / Phase 2" move
the tree confesses in three places (the literal-fence's TRANSITIONAL spawner exemption; the kernel
and runtime `executor.rs` "moves in Phase 2" docs) and has drawn zero times. Consumers reach the
adapter by **concrete crate name** (`provisioning_podman::terminate_container` from the dashboard /
reaper / `bin/orchestrator`), so literal-containment was achieved but **dependency-inversion was
not** — a `NomadExecutor` cannot satisfy a call that names a `*-podman` crate.

### D-1 — The Execution adapter is its own crate, `execution-podman`
The Execution context's podman adapter homes in a **NEW crate `execution-podman`**, folding by
**MOVE, not rewrite**: `LocalPodmanExecutor` + the whole `spawner/*` tree **out of
`orchestrator-runtime`**, and `agent_lifecycle.rs` + `workload.rs` **out of `provisioning-podman`**
(they have zero substrate callers). `provisioning-podman` **narrows to substrate-only** — its name
becomes honest, no rename. **NOT `provisioning-podman`** as the relocation target: the obsolete
`RFC-provisioning-bounded-context §7`'s "move into `provisioning-podman`" re-commits the
substrate-vs-Execution context blur. The §6 deletions land **as** this crate absorbs them. Two
podman adapter crates, split by **reason-to-change** (substrate-converge vs per-brief-spawn), not
by the shared `podman` mechanism. This is the §722-S3 keystone — drawn **once**; the three
relocation confessions delete.

### D-2 / R9 — The per-brief operational seam rides the (widened) `Executor` port, never a crate name
So the daemon/dashboard stop naming the concrete adapter (the F5 DIP defect), the `Executor` port
gains the per-brief **operational** verbs the operational-lifecycle slice left as crate-level free
functions: a **run-scoped liveness observe** (`observe(handle) -> Liveness{Live|Gone|Uncertain}`,
fail-closed-on-`Uncertain` per #1559), a **retire signal** alongside `Abort`, and a **brief-set
enumerate** (`list_runs(scope) -> Vec<RunHandle>`, scope = one brief's `agentry.brief` label or
"all" — the reaper and operator `abort --all`). All are **Execution-context**, `RunHandle`-keyed
(the `agentry.brief`/`agentry.agent` labels reconstruct the handle even for daemon-untracked
containers, `INV-spawner-cleanup-independent-of-fsm`). **The exact method signatures are the
coder's** — this RFC frames the contract; the spec carries prose, never a pinned type. The
dashboard/reaper/`bin` reach every per-brief op through the injected `Arc<dyn Executor>`; the only
crate that names `execution-podman` is the composition root (`build_executor`). The dashboard's
direct `provisioning-podman` dep drops. A `NomadExecutor` satisfies the seam by implementing the
same trait (`observe = nomad alloc status`, `signal(Retire) = nomad alloc stop`,
`list_runs = nomad job allocs`) — zero new daemon/engine/kernel edges.

**Homonym callout (R9, load-bearing — NOT a reversal of `RFC-topology-reconciler`):** the per-brief
`Executor` operational verbs are **distinct from** the topology-reconciler's fleet-set observe
(`ActualTopology` / §9-H3 — keyed by `agentry.fleet`/`agentry.role`, no brief, headcount-out). They
are a homonym ("observe a running thing") over **two oracles / two contexts** — `RFC-topology-reconciler
§8` made fleet-composition a separate bounded context precisely because the running-SET read is
outside the Execution context's verb closure (§9-H3 verbatim: "the reaper is per-known-brief
liveness, **NOT** a running-SET read"). The fleet path uses a brief-free **`RunRef`** (it may
address a surplus instance with no brief) and `RunSignal::Retire`; the per-brief path uses the
brief-keyed `RunHandle`. A future slice MUST NOT fold the per-brief reap onto the reconciler's
fleet-observe port (it would invert ownership + conflate the label vocabularies). Both ports'
podman realisation lands in `execution-podman` off one shared `podman ps` helper; the reconciler
crate stays backend-neutral.

### D-3 / R5 carve-out — update the anti-drift carve-out to the crate
The R5 anti-drift predicate's sole carve-out moves from `orchestrator_runtime::executor::*` (a
module) to the **`execution-podman` crate** qname — the execution adapter is now a crate, not a
daemon module.

### D-4 / R10 — Port-prose neutrality is a first-class invariant
The kernel and engine **ports** speak no podman, in type OR prose. The leaks (kernel `executor.rs`
migration-plan doc; the `ReaperSink` contract "kill any running **podman** containers"; engine
`DnsResolution::NetworkMissing` / `NetworkProbe` "the **podman** network") reconcile **DOWN** to the
already-neutral spec prose (`provisioning.md` already reads "the container network") — a
transcription fix (two-way rule, the spec is the correct side), not a redesign. Enforced by a NEW
**doc-token fence** on `podman|nomad|kube` (literal OR doc-comment) on **PORT items in the
kernel/engine crates** (`orchestrator-types`, `provisioning`), carving out the two `*-podman`
adapter crates — legitimate adapter-realisation prose (`podman ps`/`kill` in `execution-podman`,
`podman network` in `provisioning-podman`) is NOT a leak.

### Cargo + fences (the cut lands with)
`execution-podman → {orchestrator-types, provisioning, provisioning-model}`, a leaf depended on
only by the daemon root; the back-dep fence extends verbatim: `execution-podman ↛
orchestrator-runtime` (the daemon's needs — verifying key, workspace root, redis conn — are
constructor parameters injected at the root, never imports). `orchestrator-runtime →
provisioning-podman` and `orchestrator-dashboard → provisioning-podman` are removed. The literal
fence's `spawner*` TRANSITIONAL exemption collapses to one `execution-podman/src/` regex. One rule
per PR, zero existing violations.

**Status:** the council converged unanimously (four lenses, zero open forks). This supersedes §6's
implicit `provisioning-podman` adapter home and the obsolete `RFC-provisioning-bounded-context §7`
"option B (partial)"; it reverses none of R1–R8 and none of `RFC-topology-reconciler`.
