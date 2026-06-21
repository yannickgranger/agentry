# Context Map

This doc collects cross-context relationships described across specs/concepts/. Per DDD doctrine, each bounded context owns its own concepts; this doc only describes the published_language / conformist / ACL / shared_kernel relationships BETWEEN contexts. Source specs that contributed entries retain a one-line cross-reference stub pointing back to the relevant section here.

Extracted 2026-05-23 from specs/concepts/ H4 sections per the concept-extraction drain (PR #861 worklist, PR #864 methodology).

## Repo Materialization

- **published_language** (primary). Materialization publishes a stable
  `(slug, commit_sha, cache_root)` contract. `intake_validation` and
  `captain_freshness` are downstream consumers that conform to it; neither
  populates the cache nor co-owns the identity. This replaces today's
  arrangement where each consumer computes its own divergent cache path.
- **ACL** toward `anchor_resolver`. The resolver consumes the materialized
  `cache_root` through its own `ResolverContext` translation; it does not
  couple to a shared materialization struct. The resolver translates the
  artifact into its own representation rather than importing the producer's
  type.
- **conformist** toward the Executor port. Materialization adopts the
  `(repo, ref)` identity shape that the Executor port's `WorkspaceRef`
  prescribes (RFC #722 R3 / #727); it does not co-own that identity type.

Distinct from the `TargetRepo` published language (`target_repo.md`):
`TargetRepo` is the routing key (who the repo is); a materialization is the
derived snapshot (what the repo's code looks like at a SHA).

## Target Repo as Published Language

`TargetRepo` is the **Published Language** of the Briefing context.
Every other context is a consumer; none should redefine the concept.

- **Briefing → Intake validation:** Conformist. Intake validation
  reads `Brief::target_repo()` without translation. The structural
  validation (charset, length, non-empty segments) is enforced by
  `TargetRepo::from_str` at brief construction, not by the intake
  adapter.

- **Briefing → Profile:** Conformist. The profile fetcher calls
  `target_repo.owner()` and `target_repo.repo()` to construct the
  forge API URL. No translation layer needed — the Profile adapter
  reads the Published Language directly.

- **Briefing → Anchor resolver:** Conformist. The anchor resolver
  calls `target_repo.slug()` to derive the cfdb keyspace name. One
  call, no re-parsing.

- **Briefing → Permits (shared kernel on owner):** Permit-mint code
  in Permits depends on `target_repo.owner()` to derive
  `forge:write:<owner>/*` scope. The shared-kernel relationship
  means a change to owner-component shape (e.g. introducing
  org/sub-org hierarchy) requires coordinated changes in both
  contexts.

- **Briefing → Configuration (anti-corruption layer):** The
  `ForgeId` component of `TargetRepo` is resolved at intake from
  `cfg.forge.default_host` (Shape A bare input) or parsed inline
  (Shape C `forge:owner/repo` input). The Configuration context's
  `ForgeConfig` is a Configuration concept; the resolution happens
  at the Briefing boundary so downstream consumers see only the
  resolved typed value.

- **Briefing → Registry/Project:** Conformist (light ACL).
  `Project.forges[]` entries will be typed as `Vec<TargetRepo>` after
  a follow-up migration. Until then, the Registry context holds a
  transitional string-form that the adapter parses into `TargetRepo`
  at resolution time. The single-method ACL (`TargetRepo::from_str`)
  is the same parser used everywhere else.

## Brief Lifecycle → Dreaming

Pattern: **published_language**. `brief_lifecycle` publishes the FSM
vocabulary (`BriefState`, `BriefEvent`, `WalkConfig`, `Verdict`) and
the `agentry:verdicts` stream; `dreaming` consumes them read-only and
introduces no new state/event variants. Not `shared_kernel` (no
co-ownership - dreaming defines none of these), not `ACL` (dreaming
runs briefs through the same FSM rather than translating `BriefState`
into a private state type), not `conformist` (the upstream is
controlled and ratified, not uncontrolled). **WHY it matters here:**
having `brief_lifecycle`'s verdict-emit path write `BriefFailed` onto
a dreaming-owned stream would invert the published-language direction
(the upstream would then depend on a downstream stream key). Instead
the dreaming-side `dream_listener` reads the published
`agentry:verdicts` and itself emits the trigger onto
`agentry:dreaming:triggers` - the dependency stays downstream ->
upstream.

## Brief Lifecycle → Registry

Pattern: **partnership** (read-only). `brief_lifecycle` consumes `registry::NodeClass` and `registry::NodeId` at FSM construction time to identify which node in the team topology a `RoleDone` event refers to. The dependency direction is one-way: brief_lifecycle reads registry-owned types but does not write or mutate them; registry is unaware of brief_lifecycle.

The coupling is structural rather than published-language because both contexts live in the same Rust workspace and brief_lifecycle imports the concrete types directly. The bounded-context boundary is preserved by the read-only access pattern and by registry's stable surface (`NodeClass`, `NodeId`, `RoleName`, `RoleRef` are pub re-exports from `orchestrator-types`).

Non-blocking finding from `council/drift-audit-cadence/` DDD r1; documented here to satisfy F2 of #899's follow-up.

## IaC Layer — hexagon edges

Cross-hexagon relationships for the IaC decomposition (`provisioning*`,
`execution-podman`, topology-reconciler). The node detail lives in
`docs/iac-decomposition/HEXAGON-MAP.md`; this section records the **edges**. The
hexagon set is a Pass-1 candidate and the granularity is council-pending — edges
touching a contested boundary (CB-1..CB-4 in the map) are marked
**PENDING-council** and must not be relied on until ratified.

- **Desired-state model → every IaC hexagon: shared_kernel.** `provisioning-model`
  is the lingua franca (the `*Spec`/`Manifest`/`Workload` vocabulary). It owns the
  desired-state types; hexagons consume them without redefining. Co-ownership is
  by design (it is the kernel), so a model change is a coordinated change — the
  reason it is a clean leaf with no deps.

- **`orchestrator-types` → Execution / Agent-Spawn: shared_kernel.** The
  `Executor` port and its value types (`RoleSpec`, `RunSignal`, `RunHandle`,
  `RunOutcome`, `RunningCheck`, `ExecutorError`, `Locality`, `ResourceClass`) live
  in the shared kernel, not in `execution-podman`. This is why Execution is
  `veneer-near`: the port is already abstracted above the adapter. The
  `LocalPodmanExecutor` adapter conforms to the kernel port; it does not co-own it.

- **Render → Desired-state model: published_language (producer).** `render`
  consumes `AgentRole` + `Brief` (`orchestrator-types`) and **produces** `Workload`
  (`provisioning-model`). It is the legality seam translating the role/brief domain
  into the desired-state model — "substitute, never infer". Downstream hexagons
  consume the produced `Workload`; none reach back into role/brief.

- **Workflows are the only cross-hexagon composition: at the binary.** The vertical
  slices (`up`, `redeploy`, spawn, reconcile, verify — HEXAGON-MAP incidence
  matrix) compose hexagon ports at the composition root. A hexagon's **adapter**
  importing another hexagon's adapter is forbidden (the planned per-hexagon cfdb
  dependency-direction fences); cross-hexagon coupling flows through ports only.

- **Substrate-Provision ↔ Substrate-Verify: PENDING-council (CB-1).** Today the
  redis-policy rule is expressed on both sides (`Provisioner::ensure_redis` sets
  it; `RedisConfigResult::evaluate`/`R2` checks it). Whether this is one
  per-resource hexagon owning both, or two layer-hexagons with a shared-kernel rule,
  is CB-1 — unresolved. **Do not treat the current two-crate split as the ratified
  edge.**

- **Image ↔ Substrate-Verify: PENDING-council (CB-4).** `ImageProbe` (I1/I2) is
  shared between the bake-time smoke and the verify-battery smoke. One hexagon owns
  it; the other consumes via the port. Owner unresolved (likely a CB-1 corollary).

- **Topology-Reconciler → Execution / Substrate-Verify: PENDING-council (CB-3).**
  The reconciler consumes `Executor::observe` (actual topology) and verify liveness,
  and emits spawn/scale/retire intents through Execution/Agent-Spawn. Whether the
  reconciler is a new bounded context or a Provisioning facet is RFC-topology-reconciler
  §4's open statute — its edges firm up once that is ratified.

- **Agent-Spawn → Execution: PENDING-council (CB-2).** Either a peer hexagon beside
  Execution, or (post uniform-member dissolve) a thin application service over the
  kernel `Executor` port. The dependency direction (Spawn → Execution) holds under
  either reading; only Spawn's status as a hexagon-vs-service is contested.
