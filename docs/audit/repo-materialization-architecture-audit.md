# Architecture Audit — Repo Materialization & Anchor-Resolution Cache

- **Status:** draft for review
- **Date:** 2026-05-20
- **Author:** Captain (agentry self-host)
- **Scope:** the daemon's per-`target_repo` cfdb + specs cache that backs
  contract anchor resolution at intake, `captain ground`, and
  `captain freshness`.
- **Deliverables this audit scopes:** (1) **fix the key** — make cache
  identity the resolved commit SHA; (2) **restructure** — collapse the
  N divergent caches into one SHA-addressed materialization subsystem.

---

## 1. Trigger — recurrence is the signal

This audit exists because the same defect class keeps coming back as
point-fixes:

- **#620** — cfdb intake cache `/var/lib/agentry/cfdb/<slug>` stale after
  merges; assertions fail to resolve newly-added qnames. (open)
- **#709** — specs cache `~/.local/share/agentry/work/specs/<slug>/`
  stale; sibling of #620. (open)
- **#616** — no-state orphan briefs need a separate sweep. (open)
- **Operator runbook** — manual `cfdb extract …` / `git show …:spec.md >
  cache` to unblock briefs (documented inside #620, #709).
- **Memory** `feedback_daemon_cfdb_cache_stale` — "refresh before brief
  dispatch; intake rejects briefs that anchor on newly-merged qnames."

A bug that recurs is not N bugs; it is one brittle design surfacing
repeatedly. Each fix added a refresh point or a manual step without
unifying the thing that is actually broken: **cache identity**.

---

## 2. As-Is Architecture (facts, file:line)

### 2.1 The flow

```
brief (with contract)
  └─ daemon.rs:260  if brief.contract.is_some()        ← gate
       └─ ensure_target_extracted(req)   [WRITER]      intake_validation.rs:117
            • git clone --depth 1 <clone_url>          intake_validation.rs:137
            • cfdb extract → work_root/cfdb/<slug>      intake_validation.rs:119,167
            • copy specs/concepts → work_root/specs/<slug>  intake_validation.rs:193
            • write marker work_root/cfdb/<slug>/<slug>.head_sha = req.head_sha  :207
       └─ validate_brief_contract_for_target(brief, work_root)  intake_validation.rs:78
            └─ ResolverContext::for_target_repo        [READER]   anchor_resolver.rs:35
                 • cfdb_db   = /var/lib/agentry/cfdb/<slug>   ← HARDCODED  anchor_resolver.rs:37
                 • specs_dir = work_root/specs/<slug>         anchor_resolver.rs:39
            └─ resolve_cfdb_anchor → `cfdb query --db <cfdb_db>`  anchor_resolver.rs:102
```

### 2.2 The cache map

| Cache | Location | Key / freshness | Writer | Reader |
|---|---|---|---|---|
| cfdb (intake writer) | `work_root/cfdb/<slug>/` (`~/.local/share/agentry/work/cfdb/<slug>`, daemon.rs:52) | marker = `req.head_sha` = `base_branch` **name** (daemon.rs:273) | `ensure_target_extracted` (intake_validation.rs:119) | **nobody** |
| cfdb (resolver reader) | `/var/lib/agentry/cfdb/<slug>/` **hardcoded** (anchor_resolver.rs:37) | `.head_sha` holds a real SHA on disk | out-of-band (manual `cfdb extract`) | `resolve_cfdb_anchor` (anchor_resolver.rs:102) |
| cfdb (`captain ground`) | `captain_ground_cache_dir(...)`, keyspace `ground` (captain_freshness.rs:57) | populated by `captain ground --target-repo` | `captain ground` | `captain freshness` pub-name probe |
| cfdb (`from_env`) | `/tmp/agentry-cfdb-db-local`, keyspace `agentry` (intake_validation.rs:261-265) | none | varies | `ResolverContext::from_env` callers |
| specs (intake) | `work_root/specs/<slug>/` (intake_validation.rs:195) | shares the cfdb `.head_sha` marker | `ensure_target_extracted` | `resolve_spec_concept_anchor` (anchor_resolver.rs:188) — **same dir, aligned** |

On-disk evidence (2026-05-20):

```
~/.local/share/agentry/work/cfdb/yg_agentry/yg_agentry.head_sha  →  [develop]
/var/lib/agentry/cfdb/yg_agentry/yg_agentry.head_sha             →  [b4e8f2dc63314b4746630a1abc6b7708b496d33d]
~/.local/share/agentry/work/specs/yg_agentry/                    →  flat .md copy, no .git
```

---

## 3. Findings

**F1 — Cache key is a mutable branch name, not the resolved commit SHA.**
`daemon.rs:273` sets `head_sha = payload.base_branch` (the string
`"develop"`). The idempotency guard (`intake_validation.rs:123`,
`existing == req.head_sha`) therefore compares `"develop" == "develop"`
forever — a permanent cache hit. The cache is frozen at first-populate and
**can never invalidate as `develop` advances**. The variable is even named
`head_sha`; the value is a branch name. `intake_validation.rs:114-116`
admits the gap: *"V1 limitation: shallow-clones the default branch HEAD
rather than the requested head_sha. F1c.tight (future) will fetch +
checkout the exact sha."* — deferred, never landed.

**F2 — The cfdb writer and reader use different directories (critical).**
Writer populates `work_root/cfdb/<slug>` (intake_validation.rs:119);
reader queries the hardcoded `/var/lib/agentry/cfdb/<slug>`
(anchor_resolver.rs:37). **The intake cfdb refresh writes a directory the
resolver never reads.** cfdb anchors only resolve because
`/var/lib/agentry/cfdb` is filled out-of-band by the manual runbook. This
is why #620's "re-extract" fix and the operator `cfdb extract` step exist
at all — the automatic path targets the wrong dir.

**F3 — The clone fetches the wrong ref.** `git clone --depth 1
<clone_url>` (intake_validation.rs:137) checks out the remote's default
branch HEAD with no `--branch` / no SHA checkout. Even if F1/F2 were
fixed, the materialized content would not be pinned to the brief's
`base_branch`, let alone a SHA.

**F4 — Four cfdb caches, two specs views, divergent keys/populators.** §2.2.
There is no single source of truth; `captain ground` (keyspace `ground`),
the intake writer (keyspace `<slug>`), the resolver reader (`/var/lib`),
and the `from_env` default (`/tmp`, keyspace `agentry`) are independent.
This is split-brain in the cache layer itself.

**F5 — Refresh is gated behind `contract.is_some()`.** `daemon.rs:260`.
Contractless briefs (most Captain briefs today) never invoke the writer at
all — so the cache only ever moves when a contract-bearing brief arrives,
which is the exact moment it is needed and finds the cache stale.

**F6 — Hand-rolled snapshot caching reinvents git.** A `--depth 1` clone
copied into a flat directory plus a text `.head_sha` marker
(intake_validation.rs:193-211, `copy_dir_recursive`) re-implements — badly,
without invalidation — what git already provides: content-addressing by
SHA. A SHA-pinned checkout/worktree *is* the cache.

**F7 — Daemon-local absolute paths assume single-host.**
`/var/lib/agentry/cfdb` and `~/.local/share/agentry/work` (anchor_resolver.rs:37,
daemon.rs:52) exist only on the daemon's filesystem. Under the Executor
port (RFC #722, R3/R7) a brief materializes on a *remote* node where these
paths do not exist. The cache architecture is structurally single-host.

**F8 — Cache paths are hardcoded source constants, not config.** The
reader root `/var/lib/agentry/cfdb/<slug>` (anchor_resolver.rs:37) and the
`from_env` fallback `/tmp/agentry-cfdb-db-local` (intake_validation.rs:263)
are compile-time string literals — they cannot be relocated per
deployment, per node, or in tests without editing source, and are not even
overridable the way `AGENTRY_WORKSPACE__WORK_ROOT` is (formerly `AGENTRY_WORK_ROOT`,
migrated to the figment double-underscore convention in Slice F1). `agentry.toml`
already centralizes `[forge]`, `[sccache]`, `[redis]`, etc. via the
`Config` struct, but there is **no config surface for the cache root** — so
the one path that must agree between writer and reader is the one path that
is hardcoded and divergent. Config-driving the root is both the fix for
divergence (one configured value, read by all consumers) and a
precondition for per-node placement under the Executor port.

> **Path precedence (target):** config-driven value (best) → a path
> relative to a known base such as the work root or repo root (acceptable
> floor) → an absolute compile-time literal (eliminated). The current
> `/var/lib/agentry/cfdb` and `/tmp/...` constants are the eliminated form.

---

## 4. Root cause

**Cache identity is divorced from the thing that makes it stale, and is
split across multiple populators and readers that do not agree.**

The unit of staleness for "the code/specs of `target_repo`" is the commit
SHA. The system instead keys by a branch name (F1), targets inconsistent
directories (F2, F4), and never pins the clone to a ref (F3). Every prior
fix added a refresh trigger or a manual step on top of a key that cannot
invalidate and dirs that do not line up. That is the complexity to remove.

---

## 5. Target Architecture

A single **repo materialization** subsystem, content-addressed by SHA.

```
materialize(target_repo, base_branch) -> Materialization { sha, root }
  1. resolve  ref → SHA           (git ls-remote <url> <branch>, or forge API)  ← one call
  2. if cache_root/<slug>/<sha>/ exists → cache hit (immutable, self-validating)
  3. else fetch + checkout that SHA once; derive BOTH:
        - cfdb keyspace   (cfdb extract over the SHA-pinned tree)
        - specs view      (the SHA-pinned specs/concepts/)
  4. one cache root, SHA-keyed, read by intake / ground / freshness alike
```

Properties:

- **Self-invalidating by construction.** `develop` advances → new SHA →
  cache miss → materialize. No refresh discipline, no boot re-extract, no
  contract gating, no manual runbook (deletes F1, F5, and the runbook).
- **One writer, one reader, one key.** Intake, `captain ground`, and
  `captain freshness` all read the same SHA-keyed root (deletes F2, F4).
- **Config-driven root, never a hardcoded literal.** The cache root comes
  from `agentry.toml` / `AGENTRY_*` (precedence: config value → relative-
  to-known-base → never an absolute compile-time literal). One configured
  value is what makes "one writer, one reader" enforceable, and is the
  per-node placement seam under the Executor port (deletes F8).
- **One materialization, two derived artifacts.** cfdb and specs both come
  from the same SHA-pinned tree (deletes the specs/cfdb divergence).
- **Build on the giant.** git resolves and content-addresses; we add only
  the resolve-and-derive seam (addresses F6).
- **`(repo, sha)`-portable.** A SHA is node-agnostic; any executor node can
  materialize it from the remote. This is the same `WorkspaceRef =
  (repo_url, branch_ref)` shape the Executor port's **R3** already
  prescribes (addresses F7, aligns with RFC #722).

What gets **deleted**: the contract-gated refresh branch (daemon.rs:260),
the `work_root/cfdb` writer that nobody reads, the hardcoded `/var/lib`
reader path, the `from_env` `/tmp` default divergence, and the operator
re-extract runbook.

---

## 6. Feature Scope — vertical slices (dependency order)

> Decompose with `/to-issues` after this audit is accepted. Each slice is a
> vertical, BDD-testable change with its owning `specs/concepts/*.md`
> updated in the same PR.

- **S1 — Fix the key (correctness; ships independently, urgent).**
  Resolve `base_branch → SHA` at intake; pin the clone to that SHA
  (`--branch`/fetch+checkout); write the real SHA to `.head_sha`; **point
  the writer and reader at the same cfdb dir — a single config-driven root,
  not the hardcoded `/var/lib` literal.** This alone makes a brief
  that anchors on a qname merged minutes ago resolve on first dispatch.
  Closes the staleness as the *correct first structural step* — not a
  throwaway hotfix.
  - AC: dispatch a contract brief anchoring on a qname added to `develop`
    within the last hour → resolves with no manual extract; `.head_sha`
    holds a 40-char SHA; writer dir == reader dir, both derived from one
    config value (no hardcoded `/var/lib` literal remains).

- **S2 — Single materialization function.** Collapse cfdb-extract +
  specs-copy into one `materialize(repo, sha)` that derives both from one
  SHA-pinned tree under one cache root. Replace `ensure_target_extracted` +
  the two `ResolverContext` constructors with reads of that root.

- **S3 — Dedup the parallel caches.** Route `captain ground` and
  `from_env` consumers onto the unified SHA-keyed root; remove the `/tmp`
  and `/var/lib` special cases. Single source of truth.

- **S4 — Remove the contract gate.** Materialize for any brief whose
  resolution path needs it; delete the `if contract.is_some()` branch.

- **S5 — Multi-host seam (folds into Executor R3).** Expose materialization
  as the `(repo, ref)`-addressed primitive the `NomadExecutor` consumes;
  cache root becomes node-local-but-SHA-addressed (or shared object store).
  Validated by the R8 two-host gate.

**Dependency graph:** S1 → S2 → {S3, S4} → S5. S1 is independently
shippable and unblocks the daily pain immediately.

---

## 7. Spec impact

- `specs/concepts/anchor_resolver.md` — `ResolverContext` paths become
  SHA-addressed; remove the `/var/lib` convention prose.
- `specs/concepts/captain_freshness.md` — `captain_ground_cache_dir`
  unifies onto the materialization root.
- `specs/concepts/target_repo.md` — `slug` + a `(slug, sha)` cache identity.
- New `specs/concepts/repo_materialization.md` (or fold into
  `anchor_resolver.md` if the bounded context is the same) — the
  `materialize(repo, ref) -> Materialization{sha, root}` surface. Decide
  REUSE/EXTEND/CREATE via `/prescribe` against the existing concepts.
- `specs/concepts/validation.md` — intake resolution now reads the
  SHA-keyed root.
- `specs/concepts/configuration.md` — add the cache/materialization root to
  the `Config` schema (`agentry.toml` + `AGENTRY_*`); document the
  config → relative → never-absolute precedence.

---

## 8. Relationship to the Executor arc (RFC #722)

This is the **same `(repo, ref)`-addressing root** as the Executor port:

- **R3** already says `WorkspaceRef = local-path | (repo_url, branch_ref)`
  and that multi-host re-dispatch needs a durable remote anchor. A
  SHA-addressed materialization is the read-side of that same idea.
- **S1 (fix the key)** is independent and urgent → ship before / parallel
  to #725.
- **S2–S5** should sequence into / precede the Executor port's R3 (#727)
  rather than run as a competing arc; the materialization subsystem is a
  precondition for a node-agnostic executor that must obtain repo state by
  `(repo, sha)` rather than a daemon-local path.

---

## 9. Done / acceptance for the arc

- A brief anchoring on a `develop`-tip qname/spec-section resolves on first
  dispatch, with zero manual cache operations.
- Exactly one cfdb cache identity per `(slug, sha)`; `.head_sha` holds a
  real 40-char SHA; the intake writer and the resolver reader share it.
- #620 and #709 close; the #616 orphan pressure drops (cache-reject
  intake failures — a leading orphan source — are eliminated).
- No operator cache-refresh runbook remains in the issue tracker.
- No absolute cache path is a compile-time literal; the root is read from
  config (relative-to-base at worst), so it relocates per deployment/node
  without a source edit.

---

## 10. Risks & open questions

- **Extraction latency per new SHA.** `cfdb extract` was ~30s for agentry
  (#620). SHA-keying means it runs once per *new* SHA, not per brief —
  acceptable; warm-on-merge (webhook) is a later optimization, not a
  requirement.
- **Cache growth.** SHA-keyed dirs accumulate; needs a simple GC (keep last
  N SHAs per slug). Cheap, bounded.
- **Multi-keyspace coexistence.** Already handled by per-slug keyspaces;
  S3 must preserve the `ground` vs `<slug>` separation or justify merging.
- **Standalone vs folded into RFC #722.** Recommendation: S1 standalone +
  urgent; S2–S5 folded into the Executor arc's R3. Architect to confirm.
