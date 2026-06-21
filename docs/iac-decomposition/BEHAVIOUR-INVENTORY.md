# IaC behaviour inventory — the coverage checklist (§11)

The top-down redesign (`docs/rfc/RFC-unifying-iac.md`) risks dropping a behaviour
only the legacy encodes. This is the **coverage test**: *what* the legacy + the
intent docs do (behaviour, never structure), so each clean hexagon covers its
lines and nothing load-bearing is lost. Historical artifacts as a checklist, not
a template.

Harvested by three read-only sweeps (2026-06-21): the `provisioning*` crates, the
`execution-podman` + `orchestrator-runtime` execution/topology modules, and the
RFC + roadmap + `CLAUDE.md` intents. Curated to the **load-bearing** behaviours
(drop it → a named scar recurs); citations are `file:line` or `doc §`.

## Topology *(declared fleet + reconcile + member lifecycle + cross-member invariants)*

| Behaviour | Source | Why load-bearing |
|---|---|---|
| Declare fleet as data: role-set + per-role **headcount** + per-role **lifecycle** (`per_brief` \| `context_bounded`+respawn \| `service`) | RFC-topology-reconciler §2 | nothing converges to a declared shape today; lifecycle is a member data field, not a subtype |
| Observe **actual** fleet (role/headcount/spec-version/liveness) as a fleet-wide surface **distinct from per-brief Executor observe** | §9-H3 | the reaper's label-keyed per-brief read cannot enumerate fleet composition (BF-4) |
| Rich `TopologyDiff` per instance: converged / missing / surplus / mismatched | §2, §9-H5 | surplus (over-count) ≠ undeclared; never a bool |
| Converge by **re-dispatch** (missing) + **retire** (surplus); headcount held by re-dispatch + **handoff**, never infra keep-alive | §2, §9-H4 | a backend restart restarts the *same* context; only re-dispatch hands off to a fresh one |
| Cross-member invariant: three redis **pairwise-distinct** (pure model check before behavioural cross-write) | `provisioning/r3.rs:33`; #1268/#1270 | shared store fills the state AOF → ENOSPC |
| Cross-member invariant: **state / sccache / test three-endpoint separation**; per-role `container_redis_url` override | `CLAUDE.md` Terminal rules; `spawner/env.rs:69` | verifier roles must hit an isolated redis; sccache write volume must never fill state |
| Converge in dependency order: network → stores → search | `converge.rs:22` | stores/search attach to the network + its DNS |
| `substrate_class` selected at composition root, never per-role, never defaulted | `provisioning-model` SubstrateClass | podman is one adapter; Nomad/k3s drop-in (BF-2) |
| Invocation = quiesce → drain → apply → release (`PendingTopologyApply`); idempotent if converged | RFC-topology-reconciler §2 | same primitive as redeploy; Captain-invoked now, autonomous per-fleet later |

## Orchestrator *(the Executor port + backend adapters)*

| Behaviour | Source | Why load-bearing |
|---|---|---|
| Port = `dispatch(RoleSpec)→RunHandle` + `events()` + `signal(Abort)` + `await_outcome` + `observe()→RunningCheck`; `RoleSpec` carries **domain intent only** (role-kind/payload/permit/placement), never execution tokens | `orchestrator-types/executor.rs`; RFC-orchestration-substrate §4 | domain byte-identical across podman/Nomad/k3s; no image-SHA/node/podman above the port |
| `RunHandle` (brief/agent/container) is the **sole reattach key**, serializable, resumable across daemon restart | `executor.rs:85` | without it `events`/`signal`/`await` cannot reconnect to running containers |
| `observe()` returns **raw** `RunningCheck` (spawned/exit_success/listed), not a classified verdict | `executor.rs:108`; #1559 | each consumer applies its own fail-safe (reaper fails closed, boot-reattach fails open) |
| Backend selected at composition root from `substrate_class`; adapters swappable at startup, not runtime | RFC-orchestration-substrate §2 | node/executor-agnostic from day zero |
| Canonical labels (`agentry.brief`/`role`/`agent`) written **atomically** in one `podman run`; spawn→label binding atomic | spawner.md `INV-spawner-canonical-container-labels`, `…-spawn-name-label-atomic` | reaper/dashboard/orphan-recovery key off labels; two-step leaks containers |
| Deterministic `container_name(agent_id)` | `spawner.rs:167` | reattach with no daemon-state lookup |
| Kill is best-effort (missing container ≠ failure), stop-then-kill | spawner.md `INV-spawner-kill-best-effort` | cleanup, not correctness; FSM absorbs kill via event |
| Permit enforced **in-sandbox, pre-tool-call** (signed), never RPC-latency kill | RFC-orchestration-substrate §9 R1 | permit logic leaves the port; backend kill is out-of-band |
| Placement = `Locality` (Bulk/PublicIp/Trusted) domain vocabulary; adapter maps to backend constraints | §9 R6 | no node-naming in the domain |

## Render *(role + brief → member spec)*

| Behaviour | Source | Why load-bearing |
|---|---|---|
| `render(role, brief, workspace) → Batch` is **pure** (no I/O, no Redis fetch inside) | `render.rs`; RFC-decl-workloads §6 | inputs threaded from the composition root; else dependency direction inverts |
| **Substitute declared data, never infer structure** (`INV-provisioning-renderer-substitutes-not-infers`) | `render.rs:39` | kills sidecar-inference + `"coder-"/"reviewer-"` name-prefix profile magic |
| Uniform members: primary + sidecars are uniform `ContainerSpec` realized via **one** member path | RFC-uniform-workload-members §2 | sidecar is not a concept — a non-primary member; bespoke sidecar paths deleted |
| Primary designated **by name**, validated at `BatchSpec` construction (fails loudly) | `provisioning-model:846` | positional designation breaks on JSON reorder |
| `ContainerSpec` construction monopoly: sole constructor `from_declared` (private fields) | `provisioning-model:1036` | no inferred-field construction is representable |
| `profile_class` is a declared field, not name-prefix magic | RFC-decl-workloads §11.3 | profile is data, never naming inference |
| Non-primary members: co-scheduled infra, never self-exit, **excluded from unit completion** (unit completes on primary exit) | `provisioning-model:820` | ra-query sidecar never exits; torn down when primary completes |

## Image *(bake + digest pin, glibc-safe)*

| Behaviour | Source | Why load-bearing |
|---|---|---|
| Full-bake glibc-safe: every binary compiled **inside** the target image-class; post-bake `--version` smoke **inside** the image | RFC-prov-bc §5; #1270 | host glibc 2.43 → old-glibc container is the scar; "a binary that can't link is never installed" |
| Digest pinning: `ImageRef{name, Option<Digest>}` (sha256:hex); rebuild = mint + **commit** digest; redeploy reconciles to pins | §5; `provisioning-model:15` | digest-absent (not yet baked) = Degraded, not Fail |
| Digest-absent serialises as a bare name string (wire-compat with legacy manifests) | `provisioning-model:115` | additive; existing manifests round-trip |
| `BuilderRecipe` optional: unset → single-stage (byte-identical); set → multi-stage, `artifacts` are runtime COPY paths (toolchain dropped) | `provisioning-model:484` | slim runtime ships embedded binaries without a toolchain |
| Build-secret (`GITEA_TOKEN`) via BuildKit `--secret`, never ARG/ENV/`inspect` | `provisioning-model:499` | credential never persists in a layer |
| Bake outcome **located** (Build/Smoke/Mint); only `Baked` commits a digest | `provisioning/lib.rs:906`; `bake.rs:19` | operator needs where-it-failed; all-failed leaves manifest untouched |

## Secret *(apply-time resolution + redaction)*

| Behaviour | Source | Why load-bearing |
|---|---|---|
| `SecretSource` port, **apply-time** resolution (File/Keepassxc); manifest carries `requires_auth: bool`, the **value never** | RFC-prov-bc §6.1 | a literal credential in a committed manifest is the antithesis of IaC |
| `RedactedPassword`: zeroize on drop, redacting `Debug`, no `Clone`, sole read path `expose()` | `secrets.rs:24` | value never reaches a log/panic |
| Password → **0600 mounted redis.conf**, never on argv | `redis_conf.rs:32` | `/proc/<pid>/cmdline` + `podman inspect` leak argv |
| Create/connect **byte-identical**: resolved secret == connect-side encoding; R1 auth round-trip proves agreement (WRONGPASS → AuthRejected → Fail) | `redis_trio.rs:48` | create/connect password divergence is a silent auth break |
| 0600 stat-enforcement (`PermissionsTooOpen` reject) | `secrets.rs:62` | bearer credential must be owner-only |
| `keepassxc-cli` fenced to the `provisioning-secrets` crate | RFC-prov-bc §6.1, §11 | single-point adapter exemption |

## Release *(version/provenance gate)*

| Behaviour | Source | Why load-bearing |
|---|---|---|
| Redeploy = atomic, stop-the-world, **SHA-fenced** ceremony: flock re-entry (#1844), fd-hygiene (#1969), per-binary presence loop (#2037), quiesce → up → verify(hard gate) → dev-up → post-boot verify → release | RFC-prov-bc §6 | every scar-guard preserved; the verify is the gate that aborts launch |
| U1: every `*-runner --version .sha == basis`; **empty glob = Fail**, never silent pass | `runner.rs:59`; #713 | stale/zero runner caught at provision, before spawn |
| D1 pre-launch: instance lock **free** (no daemon running) | `provisioning/lib.rs:613`; #1866 | double-daemon guard |
| D1 post-boot: daemon **marker `.sha == basis`** | `provisioning/lib.rs:686` | proves the live daemon is the staged build (no drift in the verify window) |
| Hard gate: `ProvisionVerdict::Fail` aborts launch; `Degraded` allows graceful degrade | `report.rs:8`; §6/§9 | no silent degradation |
| Pre-spawn runner-SHA freshness: daemon marker vs runner `--version`; mismatch → `ContainerSHAStaleness` refusal (degrade if marker/binary absent) | `spawner.rs:534` | stale runner refused before it wastes a container |
| Runner-liveness: a terminal verdict with **zero trace events is type-impossible** (`DoneToken`); panic-recovery fallback | RFC-runner-liveness §2 | the 698a silent-fail scar |

## Cross-cutting / vertical-level *(NOT a hexagon — these live in the verticals + cross-hexagon contract tests)*

| Behaviour | Source | Home |
|---|---|---|
| **Trace stream as the universal event bus** — all role-runner events (ToolCall/Message/Finding/Done) flow through the agent's stdout NDJSON; **permit enforced at trace-write**; the FSM consumes the read side via `EventSource` | `event_loop.rs:233`; `lifecycle_ports.rs:57` | the spine; the published-language seam between Execution and brief-lifecycle |
| **Outcome-seam observability — the "mangled asset", now a named seam.** Detach path (debug, verdict-from-event, fast) vs sync path (info + `AgentExitAttribution`, external-kill diagnosis); the split makes the control path visible (the 2026-05-27 incident fix). `AgentExitAttribution` classifies a no-`done` exit (Signalled/SelfExit/Unknown) | `event_loop.rs:406-469, 656` | **a decorator around the reconcile/execute vertical** — hexagons stay pure, emit domain events in their outcomes; **this answers the RFC §10 observability gap** |
| **Context-bounded handoff** — headcount held by re-dispatch (fresh `RunHandle` per attempt), not keep-alive; recon→write two-phase: recon **sync-finalize** (await `child.wait`, free the name) then write spawn (deterministic agent_id/name reuse) | `event_loop.rs:44`; #999 | the reconcile vertical (Topology × Execution); temporal sequencing, no heartbeat |
| Create/connect **password handshake** (Secret → Image-bake-writeout → Orchestrator-mount → Verify-R1) | `redis_trio.rs`, `redis_conf.rs`, `r1.rs` | a **cross-hexagon contract test**, not one hexagon |
| Build-secret mounting (Image × Secret) | `provisioning-model:499` | a vertical-level concern (Bake) |
| Verify battery **composition / sequencing** (R/N/M/I order; derive aggregate, never store) | `battery.rs`; `provisioning/lib.rs:151` | the **Verify vertical** |
| Idempotence-as-outcome: Created vs AlreadyConverged is a first-class outcome, not silent success | `provisioning/lib.rs:950` | the reconcile vertical |
| Per-Batch verify W1/W2/W3 — volumes materialised / member probes / intra-unit wiring (the boot blocker, caught at the unit) | RFC-decl-workloads §7; #2004 | the Verify vertical, over Workload members |

## Boundary findings → council questions

- **BF-1 — the reaper/projector fuses two domains.** Today the reaper + lifecycle
  driver mix **IaC-execution** (container-liveness probe, orphan/runaway kill,
  reattach) with **brief-lifecycle** (budget, FSM walk, verdict emission). Clean
  cut: IaC (Topology/Execution) owns container reconcile + liveness + orphan-retire
  + trace events; **brief-lifecycle is *outside* IaC** and consumes the trace
  stream (published language). This is the refined **outer boundary** (old Q5).
  `reaper_ports.rs`, `lifecycle_driver.rs`.
- **BF-2 — two execution adapter crates by lifecycle.** `provisioning-podman`
  (service members / substrate) vs `execution-podman` (per-brief / batch members),
  one Orchestrator-port family, shared `Member`/`Workload` vocabulary. One port both
  implement, or two? RFC-decl-workloads §18.
- **BF-3 — Secret create-side vs Configuration connect-side = Separate Ways.**
  IaC owns apply-time `SecretSource`; the daemon's `Config::load` connect-side is
  **Configuration's**, outside IaC; shared non-secret convention (kdbx path /
  key-file / entry name). §6.1.
- **BF-4 — ActualTopology needs its own observe surface.** Fleet-wide liveness
  (registry) is distinct from per-brief `Executor.observe()` (label-keyed). Topology
  binds a `LivenessSource`, not the per-brief Executor. §9-H3.
- **BF-5 — member-type characteristics.** Redis policy / meili health / DNS as a
  generic `Member` with a typed characteristics enum, or per-type schemas — without
  re-introducing a "Substrate" context by the back door. (RFC Q1.)

## Coverage verdict

Every load-bearing behaviour above maps to a hexagon or to a named
cross-cutting/vertical seam — **no behaviour is orphaned by the clean design.**
The residue is five boundary *questions* (BF-1..BF-5), not dropped behaviour:
they are the council's agenda, carried with citations. §11 is satisfied; the
design is ready for the ratifying council.
