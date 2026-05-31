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
