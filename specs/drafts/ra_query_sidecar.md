---
status: draft
code_landing_pr: null
council: ratified 2026-06-09 (ra-query-sidecar-council, 4 lenses: clean-arch,
  rust-systems, solid-architect, ddd-specialist) — RFC
  docs/rfc/RFC-ra-query-sidecar-semantic-index.md (#1697)
promotes_into: specs/concepts/spawner.md (## PodmanSpawner — #### RaQuerySidecar)
realizing_slice: Slice C (per-brief ra-query sidecar spawn)
---

> **Draft, gate-ignored (`specs/dialect.md ## Drafts`).** This document
> pre-stages the one new top-level `pub` type the ra-query sidecar introduces —
> `RaQuerySidecarGuard` — so that its `##`-heading (hard-coupled to the type
> under graph-specs) can land in the **same PR as the type** (Slice C),
> promoted into `specs/concepts/spawner.md`. The surrounding prose, the optional
> `McpServer.url`/`always_load` fields, and the `INV-spawner-sidecar-unavailable`
> invariant are field/invariant/prose changes (invisible to the graph-specs rust
> reader) and already pre-land in the precursor transcription PR — see
> `registry.md ## McpServer` and `spawner.md #### RaQuerySidecar`.

# ra-query sidecar — RaQuerySidecarGuard

## RaQuerySidecarGuard

The RAII handle that owns a per-brief `ra-query` sidecar container's lifetime.
Returned (paired with the resolved URL) by `spawn_ra_query_sidecar` in
`orchestrator_runtime::spawner`; held as a local binding in
`LocalPodmanExecutor::dispatch` spanning the coder's pass loop. Its `Drop` does
a best-effort blocking `std::process` `podman kill` of the named container —
drop-safe by construction (never `block_on` from `Drop`); the reaper's
`agentry.brief` label sweep is the timeout/abort backstop.

Construction (in `spawn_ra_query_sidecar`) spawns the container on
`agentry-net`, then **awaits the sidecar's HTTP port** (the index is ready once
the eager-loaded single workspace serves) before returning `Ok`. A readiness
failure is surfaced by the caller as `InfraBlocker` per
`spawner.md #### SidecarUnavailable` — the guard constructor returns the typed
failure rather than a partially-started sidecar.

Bounded-context owner on promotion: `spawner.md ## PodmanSpawner` (container
lifecycle). It is **distinct from** `ContainerHandle` (the coder's own
registry-tracked handle — the 1:1 `BriefId→ContainerHandle` registry has no slot
for the sidecar, which is why the guard is held locally) and from
`ra_query.md ## RaQueryClient` (the local-binary invocation path; the sidecar is
the remote MCP-over-HTTP deployment).

> **Promotion note for the realizing slice (Slice C):** move the `##
> RaQuerySidecarGuard` heading + prose above into
> `specs/concepts/spawner.md` (under `## PodmanSpawner`, adjacent to `####
> RaQuerySidecar`) in the same PR that adds the `pub struct
> RaQuerySidecarGuard`, then delete this draft. `spawn_ra_query_sidecar` is a
> `pub fn`, not a top-level `pub` type, so it needs no `##` heading — its
> contract is described in prose under `#### RaQuerySidecar`.
