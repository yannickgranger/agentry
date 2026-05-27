# Repo materialization

The bounded context that owns *producing and caching a content-addressed
local snapshot of a target repository at a resolved commit SHA*. A
materialization is the artifact that contract anchor resolution, captain
freshness probes, and (future) Executor nodes consume when they need to
read the code structure (cfdb keyspace) or spec files of a specific
revision of a remote repo.

This context is distinct from two neighbours it is easily confused with:

- `anchor_resolver` READS a materialized snapshot (does this qname exist
  in the cfdb at this root? does this spec section exist?) but does not
  produce, key, or invalidate it.
- `intake_validation` VALIDATES a brief against a materialized snapshot but
  does not own the caching policy.

Materialization owns the write side and the cache identity; the resolver
owns the read side; intake validation orchestrates them. The split exists
because the two sides change for different reasons: resolution changes when
anchor semantics change; materialization changes when the clone strategy,
the cache identity, the invalidation policy, or the storage substrate
change. Folding the write side into `anchor_resolver` would blur a
boundary the resolver spec already draws.

This doc declares the canonical invariants in prose. The implementing
types do not exist yet (the restructure is sequenced as slices S1–S5 in
`docs/audit/repo-materialization-architecture-audit.md`); per the spec
dialect (`specs/dialect.md`), a `##` heading must map to a real top-level
`pub` type, so no concept headings are declared here until each type's
implementation PR creates it. The forward types are listed below for
agents reading this during `/discover`.

## CommitSha

The resolved 40-character lowercase-hex commit identity used as the
materialization cache key; it constructs only from a validated SHA, so a
mutable branch name can never be assigned to it (the compile-time fence for
audit F1).

## CommitShaParseError

The typed rejection reasons returned when a string fails `CommitSha`
validation: a wrong length, or a byte that is not a lowercase hex digit.

## Materialization

The content-addressed snapshot handle: a resolved `commit_sha` plus the
per-(slug, sha) `root` directory under which the cfdb keyspace and the specs
view are co-derived from the same SHA-pinned tree. The daemon-side construction
entry is `materialize_for_brief` in `materialization.rs`, which resolves a
brief's target repo at intake (see ## RedisIntakeAdapter in `intake_validation.md`)
and delegates to `materialize()` to populate or hit the per-(slug, commit_sha)
cache.

## MaterializeOutcome

The rich result of a `materialize` call: `Cached` or `Materialized` (each
carrying the `Materialization` handle) on success, or `Failed { reason }` when
a clone or extract subprocess fails.

> See `docs/context-map.md` § Repo Materialization for the cross-context relationships of this concept (extracted 2026-05-23).

#### Operational invariants

- INV-repo_materialization-cache-identity-commit-sha: **Cache identity is the resolved 40-character commit SHA, never a branch
  name.** Every entry is keyed by `(slug, commit_sha)` where `commit_sha`
  is obtained by resolving `target_repo@base_branch` via `git ls-remote` or
  the forge API at materialization time. **WHY:** a branch name is a
  mutable pointer; `develop` advances continuously. Keying by the branch
  name makes the idempotency guard (`existing == req.head_sha`,
  `intake_validation.rs:123`) compare `"develop" == "develop"` forever,
  freezing the cache at first-populate — the root cause of #620, #709, and
  the operator re-extract runbook. A SHA is immutable: a hit on
  `(slug, commit_sha)` means the content is identical, not merely that the
  name matches. **ENFORCED (#736):** the cache key is the `CommitSha` newtype;
  `intake_validation::resolve_commit_sha` resolves `base_branch` to a SHA via
  `git ls-remote refs/heads/<base_branch>` at intake (no clone), and the
  marker guard now compares the resolved SHA, so a new SHA misses and
  re-extracts — the cache is self-invalidating.
  [enforced-by: type fence (CommitSha newtype — branch name fails at compile time) + intake_validation::resolve_commit_sha at intake (#736); retire-when: never]

- INV-repo_materialization-one-config-driven-cache-root: **One config-driven cache root; never an absolute compile-time literal.**
  All producers and consumers derive the root from a single configured
  value, with precedence: explicit `agentry.toml` value →
  `AGENTRY_*`-overridable path relative to a known base (the work root /
  home) → as a documented last resort, a temp path *inside that same
  precedence chain* — never a standalone hardcoded literal. **WHY
  (historical — F2 pre-fix):** the reader path (hardcoded
  `/var/lib/agentry/cfdb/<slug>`) and the writer path
  (`work_root/cfdb/<slug>`) were different directories, so the intake
  refresh wrote a directory the resolver never read. A single configured
  root read by everyone is the structural fix — now implemented via
  `cfg.materialization.resolve_cache_root()` — and is also the seam for
  per-node placement under the Executor port (F7, F8).
  [enforced-by: cfdb rule (.cfdb/queries/arch-ban-hardcoded-cfdb-cache-path.cypher — bans /var/lib/agentry/cfdb and /tmp/agentry-cfdb-db-local literals in production scope); retire-when: never]

- INV-repo_materialization-one-writer-one-reader-per-key: **One writer, one reader, one key per `(slug, commit_sha)`.**
  A given `(slug, commit_sha)` is produced by exactly one writer and read by all
  consumers from the same directory under the config-driven root. **WHY:**
  the four divergent caches the audit flagged (`work_root/cfdb`,
  `/var/lib/agentry/cfdb`, the `from_env` `/tmp/agentry-cfdb-db-local`, and the
  captain-ground dir) were independent populators (F4); multiple writers mean
  no single source of truth — any of them can be stale while another is fresh.
  The `from_env` `/tmp/agentry-cfdb-db-local` cache has since been removed —
  `ResolverContext::from_env` was deleted as dead code once every consumer was
  rewired to `for_target_repo(&Materialization)` — collapsing that cache
  surface; the captain-ground dedup is the deferred remaining half.
  [enforced-by: prose-only — structural by config-driven root design; single-root design collapses four previously divergent caches; retire-when: never]

- INV-repo_materialization-cfdb-specs-co-derived: **cfdb and specs are co-derived from the same SHA-pinned tree and
  invalidated together.** One materialization for `(slug, commit_sha)`
  produces exactly one cfdb keyspace and one specs view, both extracted
  from the same `git checkout <commit_sha>` tree, stored under the same
  `<cache_root>/<slug>/<commit_sha>/` directory. **WHY:** if cfdb and specs
  derive from different revisions, anchor resolution can succeed for a qname
  (cfdb says it exists) while the spec section that references it has moved
  — a new split-brain. They share a change trigger (the SHA), so by the
  common-closure principle they are one cohesive unit, not two
  separately-schedulable derives.
  [enforced-by: prose-only — materialize() writes both cfdb keyspace and specs view under same <cache_root>/<slug>/<commit_sha>/; retire-when: never]

- INV-repo_materialization-clone-exact-sha: **The clone fetches and checks out the exact resolved SHA, not the
  default-branch HEAD.** **WHY:** `git clone --depth 1 <url>`
  (`intake_validation.rs:137`) checks out the remote default-branch tip with
  no `--branch`/SHA checkout, so the extracted content is not pinned to any
  specific revision (F3) — it may not even be the brief's `base_branch`.
  Content must be pinned to the identity used as the cache key. **ENFORCED
  (#736, S2 landed):** `materialize()`
  (`crates/orchestrator-runtime/src/materialization.rs`) clones with
  `git clone --depth 1 --branch <base_branch> <url>`, then fetches the exact
  `commit_sha`, checks it out, and verifies `git rev-parse HEAD` before
  deriving or caching any content — per-`(slug, commit_sha)` directory layout
  makes the cache self-invalidating.
  [enforced-by: materialize() at crates/orchestrator-runtime/src/materialization.rs — clones with --branch then fetches + checks out exact commit_sha (#736, S2 landed); retire-when: never]

- INV-repo_materialization-triggered-by-resolution-need: **Materialization is triggered by resolution-need, not run
  unconditionally.** It runs for a brief whose `contract` carries anchors to
  resolve; the daemon's `if brief.contract.is_some()` gate (`daemon.rs:260`)
  is RETAINED and correct, gating materialize+resolve on that resolution-need.
  A contractless brief rightly skips materialization — no clone is performed
  for a brief that has nothing to resolve. **WHY:** SHA-keying — not eager
  refresh — is what guarantees freshness: the cache self-invalidates (new SHA
  → miss → re-extract), so there is no lazy-refresh staleness to design around
  (the original F5 concern is dissolved by SHA-keying, not by removing the
  gate). Gating on resolution-need therefore scopes the clone to the briefs
  that actually consume a resolved snapshot.
  [enforced-by: prose-only — daemon.rs:260 if brief.contract.is_some() gate retained and correct; retire-when: never]

- INV-repo_materialization-address-node-agnostic: **The `(repo, commit_sha)` address is node-agnostic.**
  A consumer on any node derives its local cache path from its own config; the address itself
  carries no host-specific path. **WHY:** `/var/lib/agentry/cfdb` and
  `~/.local/share/agentry/work` exist only on the daemon's filesystem (F7).
  Under the Executor port (RFC #722 R3/R7) a brief materializes on a remote
  node where those paths do not exist; a SHA is portable, a daemon-local
  absolute path is not.
  [enforced-by: prose-only — config-driven root design ensures no daemon-local absolute path is embedded in the address; retire-when: Executor port (RFC #722) multi-node materialization lands]

> See `docs/ubiquitous-language.md` § Repo Materialization for the synonym ban + canonical term policy (extracted 2026-05-23).

#### Forward types (each gets its `##` heading in its implementation PR)

- `MaterializationConfig` — the `[materialization]` section added to the
  `Config` struct (`configuration.md`); its `##` heading lands in the S1 PR
  if it is a top-level `pub struct`.
- `Materialization` / `MaterializeOutcome` — the S2 write-side types;
  their `##` headings are live in this doc (see `## Materialization` and
  `## MaterializeOutcome` above). `EnsureExtractedRequest` /
  `EnsureExtractedOutcome` are gone — removed when S2 landed.

#### Enforcement

- **cfdb ban-rule** `arch-ban-hardcoded-cfdb-cache-path.cypher` — bans the
  `/var/lib/agentry/cfdb` and `/tmp/agentry-cfdb-db-local` literals in
  production scope. It ships in the S1 PR (which fixes
  `anchor_resolver.rs:37` and `intake_validation.rs:263` to zero
  violations); it cannot land before then per the project rule (each new
  `.cypher` ships with zero existing violations). Landed at
  `.cfdb/queries/arch-ban-hardcoded-cfdb-cache-path.cypher`.
- **Type fence (preferred for cache identity).** F1 (branch-name-as-key) is
  a data flow, not a literal, so it is not cleanly expressible as a cfdb
  literal ban. The durable fence is a `CommitSha` newtype that only
  constructs from a validated 40-char hex string: assigning a branch name
  to it then fails at compile time — a stronger guarantee than a cfdb rule.
