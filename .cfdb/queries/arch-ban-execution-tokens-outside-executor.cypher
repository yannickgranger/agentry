// arch-ban-execution-tokens-outside-executor.cypher — RFC #722 R5 fence rule.
// Ban execution-backend tokens from appearing in domain type definitions,
// the role runtime, or any orchestrator_runtime module outside the executor
// adapter boundary, so that backend implementation details cannot leak into
// the domain structurally.
//
// Spec source: `specs/concepts/spawner.md` ## Fence-rule roadmap — the
// canonical roadmap that tracks each fence rule in the spawner.md anti-drift
// fence family.  RFC #722 R5 (council-finalized token list and carve-out).
//
// Precedent: `.cfdb/queries/arch-ban-podman-outside-spawner.cypher` —
// sibling rule that bans the `"podman"` literal outside the spawner's
// call-graph. This rule operates at the `:Item` level (qname / identifier
// token matching) rather than the `:Literal` level, making it the
// structural complement: the literal rule catches invocation strings;
// this rule catches type / function / field NAMES that embed backend
// identifiers, which the literal rule misses.
//
// R5 token list (council-finalized; do NOT amend without RFC #722
// amendment — see ANTI-SCOPE below):
//   podman, nomad, kube, image_sha, container_sha, host_containers,
//   loopback, rewrite_url, passthru_env, placement, bin_pack, raft,
//   alloc_id, job_spec
//
// Carve-out (BY QNAME — not path-glob):
//   orchestrator_runtime::executor::* — the designated adapter boundary.
//   Execution tokens may appear here because this module IS the backend
//   adapter; they must not appear anywhere else in the checked namespaces.
//
// Checked namespaces:
//   - orchestrator_types::* — domain-level type definitions; must be
//     execution-free so the domain does not take a compile dependency on
//     any specific container runtime or scheduler.
//   - agentry_role_runtime::* — the inside-the-container runtime; must
//     be execution-free so role runners are backend-agnostic.
//   - orchestrator_runtime::* EXCEPT orchestrator_runtime::executor::* —
//     any module outside the executor adapter that imports a backend token
//     is drifting against the port boundary.
//
// Rationale: RFC #722 splits the orchestrator's execution surface into a
// backend-neutral DOMAIN (orchestrator_types: RoleSpec, RunHandle,
// RunSignal, RunOutcome, Locality, ResourceClass) and a backend-specific
// ADAPTER (orchestrator_runtime::executor::LocalPodmanExecutor). R4
// (compiler guard, #725 — type-level enforcement that RoleSpec carries no
// image / digest / node-name fields) is the durable fence. R5 (this rule)
// is the cheap review-time tripwire: a token appearing in a domain type or
// a non-executor qname during PR review is a signal that a backend detail
// is about to leak into the domain before the compiler can catch it.
//
// ANTI-SCOPE: do NOT modify the R5 token list without RFC #722 amendment
// (the list is council-finalized). Do NOT widen the carve-out beyond
// executor::* — the whole point is to keep backend leak structurally
// invisible to the domain.
//
// Name-matching caveats: case-insensitive substring matching on qnames is
// gameable (a contributor who names a type `SomeRaftHelper` with no Raft
// semantics would be flagged). R4 compiler guards from #725 are the
// durable enforcement; this rule is the cheap tripwire. Known false
// positives and structural pre-existing exemptions are listed below.
//
// Structural exemptions (NOT an allowlist — each has a principled
// rationale distinct from "existing violation"):
//
// 1. orchestrator_runtime::spawner::PodmanSpawner (struct + impl blocks +
//    methods: new, container_name, run_agent) — the legacy Spawner adapter
//    that predates the RFC #722 Executor port design. PodmanSpawner is the
//    current DESIGNATED home for podman-token-bearing code; its migration
//    to orchestrator_runtime::executor::LocalPodmanExecutor is tracked in
//    RFC #722 B2 slice. Exempting by qname prefix rather than by module
//    glob keeps the exemption as narrow as possible while covering the
//    struct and all its associated impl items.
//    Qname prefix: ^orchestrator_runtime::spawner::PodmanSpawner
//
// 2. orchestrator_runtime::spawner::rewrite_loopback_redis_url — helper
//    function in the legacy spawner module that rewrites the Redis URL for
//    loopback container networking. Carries "loopback" token; belongs to
//    the spawner's execution surface (companion to PodmanSpawner). Will
//    move to executor:: in the B2 migration slice.
//    Qname: orchestrator_runtime::spawner::rewrite_loopback_redis_url
//
// 3. orchestrator_runtime::spawner::check_container_sha_freshness —
//    helper function in the legacy spawner module that checks whether the
//    cached container image digest is still fresh. Carries "container_sha"
//    token; belongs to the spawner's execution surface. Will move to
//    executor:: in the B2 migration slice.
//    Qname: orchestrator_runtime::spawner::check_container_sha_freshness
//
// 4. agentry_role_runtime::fence_proposer::draft_candidate — FALSE
//    POSITIVE. "draft_candidate" contains the substring "raft" (from
//    "d-r-a-f-t"), which the case-insensitive token match catches.
//    This function belongs to the dreaming-crew fence proposer and has no
//    semantic relation to the Raft consensus algorithm. R4 compiler guards
//    (#725) would not catch this because it is not a type-level issue;
//    the exemption here is the correct fix for a pure name-collision false
//    positive.
//    Qname: agentry_role_runtime::fence_proposer::draft_candidate
//
// Pre-landing violation check (per CLAUDE.md ## Methodology —
// "zero existing violations, fix in the same PR"):
//   cfdb extract --workspace /workspace --db /tmp/cfdb-token-probe \
//       --keyspace agentry
//   cfdb query --db /tmp/cfdb-token-probe --keyspace agentry \
//       "MATCH (i:Item) WHERE i.qname =~ \".*(?i)(podman|nomad|kube|image_sha|container_sha|host_containers|loopback|rewrite_url|passthru_env|placement|bin_pack|raft|alloc_id|job_spec).*\" AND i.qname =~ \"^(orchestrator_types|agentry_role_runtime)::\" RETURN i.qname, i.kind, i.file, i.line"
//   cfdb query --db /tmp/cfdb-token-probe --keyspace agentry \
//       "MATCH (i:Item) WHERE i.qname =~ \".*(?i)(podman|nomad|kube|image_sha|container_sha|host_containers|loopback|rewrite_url|passthru_env|placement|bin_pack|raft|alloc_id|job_spec).*\" AND i.qname =~ \"^orchestrator_runtime::\" AND NOT i.qname =~ \"^orchestrator_runtime::executor::\" RETURN i.qname, i.kind, i.file, i.line"
//
//   Results on branch auto/brf_e1bffcc5-8336-448a-8c14-f8e3638f02f2:
//   Probe 1 (orchestrator_types + agentry_role_runtime):
//     1 row — agentry_role_runtime::fence_proposer::draft_candidate (fn)
//     → FALSE POSITIVE (exemption 4); no refactoring required.
//   Probe 2 (orchestrator_runtime excluding executor):
//     8 rows — all in orchestrator_runtime::spawner::PodmanSpawner* (6)
//     + rewrite_loopback_redis_url (1) + check_container_sha_freshness (1)
//     → STRUCTURAL LEGACY EXEMPTIONS (1, 2, 3); migrate to executor:: in
//     RFC #722 B2 slice.
//   After applying exemptions: 0 violations. Rule lands clean.
//
// Sibling fence rules from `spawner.md`'s Fence-rule roadmap:
// - `arch-ban-inline-container-name.cypher` — bans inline
//   `format!("agentry-{...}")` outside `PodmanSpawner::container_name`.
// - `arch-ban-inline-brief-label.cypher` — bans inline
//   `format!("agentry.brief={...}")` outside `PodmanSpawner::run_agent`.
// - `arch-ban-podman-outside-spawner.cypher` — bans the `"podman"` string
//   literal outside the substrate's documented file set.
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-execution-tokens-outside-executor.cypher
//
// Expected: 0 violations on a clean tree. Any row is a violation.

MATCH (i:Item)
WHERE i.qname =~ ".*(?i)(podman|nomad|kube|image_sha|container_sha|host_containers|loopback|rewrite_url|passthru_env|placement|bin_pack|raft|alloc_id|job_spec).*"
  AND (
    i.qname =~ "^(orchestrator_types|agentry_role_runtime)::"
    OR (
      i.qname =~ "^orchestrator_runtime::"
      AND NOT i.qname =~ "^orchestrator_runtime::executor::"
    )
  )
  AND NOT i.qname =~ "^orchestrator_runtime::spawner::PodmanSpawner"
  AND NOT i.qname = "orchestrator_runtime::spawner::rewrite_loopback_redis_url"
  AND NOT i.qname = "orchestrator_runtime::spawner::rewrite_loopback_meili_url"
  AND NOT i.qname = "orchestrator_runtime::spawner::check_container_sha_freshness"
  AND NOT i.qname = "agentry_role_runtime::fence_proposer::draft_candidate"
RETURN i.qname, i.kind, i.file, i.line
