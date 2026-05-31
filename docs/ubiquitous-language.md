# Ubiquitous Language

This doc collects cross-cutting domain-language doctrine extracted from
specs/concepts/ during the 2026-05-23 concept-extraction drain (PR #861
worklist, PR #864 methodology). Per DDD, ubiquitous language is shared
vocabulary across bounded contexts. When a spec defines synonym bans,
canonical term choices, or "considered and rejected" alternatives that
serve multiple contexts, the language entry lives here.

Source specs that contributed entries retain a one-line cross-reference
stub pointing back to the relevant section here.

## Target Repo

The following names appear in the codebase, specs, or operator docs
and refer either to the same routing-key concept (deprecated) or to
related-but-distinct concepts (kept). Enumerated exhaustively per
council survey.

**Same concept, different encodings (deprecated):**

- `repo_url` — full clone URL (`https://forge.example/owner/repo.git`).
  Lives on `Project` as a typed `Option<String>`. Same concept,
  encoded as a URL rather than a slug. Slated for removal in a
  follow-up Project council; rename candidate `repo_clone_url` to
  disambiguate from the routing-key vocabulary in the interim.

- `clone_url` — derived value computed at the dispatch boundary from
  `(target_repo, forge_host)`. Adapter-layer artifact, never the
  canonical name. Constructed at the boundary, not propagated.

- `repo_name` — the `name` half of `org/name`. Accessor on
  `TargetRepo` (`repo()`), not a separate field.

- `repo` standalone — forbidden in new code (too ambiguous; every
  code site has *a* repo). Always qualify as `target_repo`.

**Considered and rejected:**

- `routing_target`, `routing_key`, `repo_slug`, `target_slug`,
  `workspace_repo`, `project_repo`, `forge_repo`, `repo_id`,
  `target_owner` — all unattested in the codebase (zero hits in
  `crates/`, `specs/`, `docs/`). Picking any of them would be a
  top-down rename against zero adoption, sacrificing the
  ubiquitous-language property that took 50+ briefs to establish.

- `tenant`, `tenant_id` — appear only in narrative aspiration docs
  (`docs/PROPOSAL.md:36`); never reached code or live specs.
  Forbidden in new code.

**Related-but-distinct concepts (kept, NOT aliases):**

- `Project` / `ProjectSlug` — a higher-level grouping. A `Project`
  carries a routing key (its primary `TargetRepo`) plus standing
  orders, budget, default topology. SUPERSET of the routing key,
  never a synonym. Briefs may carry `project: Option<ProjectSlug>`
  OR `target_repo` in the payload; when both are present, the
  project resolves to its `TargetRepo` and that wins.

- `Project.forges` — a project's 1:N enumeration of forge
  identities (`agency:yg/qbot-core`-style shorthand). Different
  shape, different concept. NOT a list of routing keys.

## Repo Materialization

- Canonical term: **materialization** (the act) / **materialized snapshot**
  (the artifact).
- The cache-identity field is named **`commit_sha`** (or `resolved_sha`),
  NOT `head_sha`. `head_sha` is a homonym: it is a branch name at
  `daemon.rs:271`, a cache marker at `intake_validation.rs:91`, and the
  latest PR-branch commit in `RunData::PrTracking`. The materialization
  context uses `commit_sha` to keep the identity unambiguous.
- The config-driven directory root is **`cache_root`**, NOT `work_root`.
  `work_root` is the daemon's persistent data base dir and is overloaded;
  `cache_root` is the materialization root derived from it.
- Aliases (do not use in type names or `##` headings): "cfdb cache" (infra
  term, acceptable in operator docs), "ground cache" (the captain-facing
  surface; keyspace `ground` is a view variant of the same artifact),
  "snapshot" (informal). **"workspace" is banned as a synonym** — it means
  a git worktree in the brief-execution context.
