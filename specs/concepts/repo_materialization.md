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
view are co-derived from the same SHA-pinned tree.

## MaterializeOutcome

The rich result of a `materialize` call: `Cached` or `Materialized` (each
carrying the `Materialization` handle) on success, or `Failed { reason }` when
a clone or extract subprocess fails.

#### Context mapping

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

#### Operational invariants (not enforced by graph-specs)

- **Cache identity is the resolved 40-character commit SHA, never a branch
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

- **One config-driven cache root; never an absolute compile-time literal.**
  All producers and consumers derive the root from a single configured
  value, with precedence: explicit `agentry.toml` value →
  `AGENTRY_*`-overridable path relative to a known base (the work root /
  home) → as a documented last resort, a temp path *inside that same
  precedence chain* — never a standalone hardcoded literal. **WHY:** the
  reader path (`/var/lib/agentry/cfdb/<slug>`, `anchor_resolver.rs:37`) and
  the writer path (`work_root/cfdb/<slug>`, `intake_validation.rs:119`) are
  currently different directories, so the intake refresh writes a directory
  the resolver never reads (F2). A single configured root read by everyone
  is the structural fix, and "config-driven" is also the seam for per-node
  placement under the Executor port (F7, F8). The existing
  `default_work_root_inner` (`daemon.rs:41`) is the correct precedence
  pattern to mirror; it was simply never applied to the cfdb path.

- **One writer, one reader, one key per `(slug, commit_sha)`.** A given
  `(slug, commit_sha)` is produced by exactly one writer and read by all
  consumers from the same directory under the config-driven root. **WHY:**
  the four divergent caches the audit flagged (`work_root/cfdb`,
  `/var/lib/agentry/cfdb`, the `from_env` `/tmp/agentry-cfdb-db-local`, and the
  captain-ground dir) were independent populators (F4); multiple writers mean
  no single source of truth — any of them can be stale while another is fresh.
  The `from_env` `/tmp/agentry-cfdb-db-local` cache has since been removed —
  `ResolverContext::from_env` was deleted as dead code once every consumer was
  rewired to `for_target_repo(&Materialization)` — collapsing that cache
  surface; the captain-ground dedup is the deferred remaining half.

- **cfdb and specs are co-derived from the same SHA-pinned tree and
  invalidated together.** One materialization for `(slug, commit_sha)`
  produces exactly one cfdb keyspace and one specs view, both extracted
  from the same `git checkout <commit_sha>` tree, stored under the same
  `<cache_root>/<slug>/<commit_sha>/` directory. **WHY:** if cfdb and specs
  derive from different revisions, anchor resolution can succeed for a qname
  (cfdb says it exists) while the spec section that references it has moved
  — a new split-brain. They share a change trigger (the SHA), so by the
  common-closure principle they are one cohesive unit, not two
  separately-schedulable derives.

- **The clone fetches and checks out the exact resolved SHA, not the
  default-branch HEAD.** **WHY:** `git clone --depth 1 <url>`
  (`intake_validation.rs:137`) checks out the remote default-branch tip with
  no `--branch`/SHA checkout, so the extracted content is not pinned to any
  specific revision (F3) — it may not even be the brief's `base_branch`.
  Content must be pinned to the identity used as the cache key. **ENFORCED
  (#736):** `ensure_target_extracted` clones with
  `git clone --depth 1 --branch <base_branch> <url>`, pinning the checkout to
  the brief's `base_branch` tip rather than the remote default HEAD (closes
  F3). Per-SHA-directory layout and the ls-remote↔clone race are sequenced
  for S2 (#737).

- **Materialization is triggered by resolution-need, not run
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

- **The `(repo, commit_sha)` address is node-agnostic.** A consumer on any
  node derives its local cache path from its own config; the address itself
  carries no host-specific path. **WHY:** `/var/lib/agentry/cfdb` and
  `~/.local/share/agentry/work` exist only on the daemon's filesystem (F7).
  Under the Executor port (RFC #722 R3/R7) a brief materializes on a remote
  node where those paths do not exist; a SHA is portable, a daemon-local
  absolute path is not.

#### Ubiquitous language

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

#### Forward types (each gets its `##` heading in its implementation PR)

- `MaterializationConfig` — the `[materialization]` section added to the
  `Config` struct (`configuration.md`); its `##` heading lands in the S1 PR
  if it is a top-level `pub struct`.
- `EnsureExtractedRequest` / `EnsureExtractedOutcome` — currently the V1
  write-side surface, owned by `intake_validation.md`. Their `##` headings
  migrate here in S2 when the code moves; until then they stay in
  `intake_validation.md` (a heading must live with its type's home).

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
