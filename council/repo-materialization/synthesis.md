# Council synthesis — repo-materialization canonical spec

Lenses: ddd, clean-arch, rust-systems, solid (trading lenses omitted — no
money-path). Source: `docs/audit/repo-materialization-architecture-audit.md`.
Outcome: **converged, no second round.** Genuine cross-lens contested
non-negotiables < 3 (threshold for re-deliberation).

## Convergence (unanimous across all 4 lenses)

- **CREATE `specs/concepts/repo_materialization.md`; do NOT extend
  `anchor_resolver.md`.** All four applied the bounded-context test:
  anchor_resolver owns *resolution* (read); the cache/snapshot lifecycle
  (produce, key, invalidate) is a distinct concept that resolution,
  captain freshness, and future Executor nodes all consume. rust-systems
  confirmed a grep across all 35 `specs/concepts/*.md` found no existing
  owner. (Each lens flagged this CONTESTED defensively expecting another to
  prefer EXTEND — but all four independently landed on CREATE, so it is
  resolved, not contested.)
- **Zero `##`/`###` headings until the implementing types exist.** agentry
  graph-specs has no `status: draft` suppression; a heading without a
  matching root `pub` type breaks the gate. The spec is prose + `####`
  sections only. rust-systems mapped every existing in-scope pub type
  (`ResolverContext`, `AnchorResolution`, `IntakeError`,
  `EnsureExtractedRequest`, `EnsureExtractedOutcome`) to its current owning
  spec; none move until their restructure PR moves the code.
- **Cache identity = resolved 40-char commit SHA, never a branch name**
  (the F1 root cause; SSOT/idempotency).
- **One config-driven cache root**, precedence config → relative-to-base →
  never an absolute literal (F2/F8; DIP).
- **One writer / one reader / one key per `(slug, commit_sha)`** (F4; SRP/SSOT).
- **cfdb + specs co-derived from one SHA-pinned tree, invalidated
  together** (CCP — they share the SHA change trigger; splitting them is a
  new split-brain).
- **Remove the `contract.is_some()` gate** (F5).
- **cfdb ban-rule on the hardcoded path literals**, landing in the S1 PR
  that fixes the literals to zero violations.

## Contested items and their resolution

1. **Context Mapping pattern (the one genuine contest).** DDD: ACL toward
   anchor_resolver + Published Language toward consumers + Conformist toward
   the Executor `WorkspaceRef`, and explicitly NOT shared kernel ("must not
   co-own a type" — co-ownership is the split-brain risk we are removing).
   clean-arch: Shared Kernel between the intake and freshness consumers.
   **Resolution:** per the council synthesis rule, the DDD lens owns
   ubiquitous-language / context-mapping. Published Language is adopted as
   primary (one owner publishes a stable contract, consumers conform — no
   co-ownership), with ACL (resolver-side translation) and Conformist (to
   the Executor identity) recorded as the secondary relationships. This
   also satisfies clean-arch's underlying concern (single source consumed by
   both), without the co-ownership Shared Kernel implies.

2. **Resolver consumes a bare `PathBuf` (DDD ACL) vs a richer
   `Materialization` struct (clean-arch).** Deferred to S2 implementation —
   the spec records the invariant (resolver reads the canonical root, does
   not hardcode/duplicate it); PathBuf-vs-struct does not change the
   invariant and both satisfy "one source." Not a spec-day decision.

3. **Field name `commit_sha`/`resolved_sha` vs keeping `head_sha` (DDD
   N3).** Adopted `commit_sha` per DDD ubiquitous-language priority — the
   `head_sha` homonym (branch-name / cache-marker / PR-commit) is exactly
   the kind of language collapse that produced F1. solid did not oppose.

4. **`from_env` `/tmp` elimination (clean-arch N5) vs `/tmp` as a legit
   fallback (rust-systems).** Reconciled: the *standalone bypass* literal
   `/tmp/agentry-cfdb-db-local` is eliminated; a temp path as the
   *documented last resort inside the same config precedence chain* (the
   `default_work_root_inner` pattern, `daemon.rs:41`) is acceptable. The
   ban-rule targets the specific divergent literals, NOT `/tmp/agentry-work`.

5. **Atomic S1 PR sequencing (solid N2).** Recorded in the S1 landing
   recipe below — config section, literal fixes, and the ban-rule land in
   one PR so the rule meets the zero-existing-violations requirement.

## Per-lens unique contributions

- **clean-arch:** materialization is a missing PORT (git/forge adapters
  behind it); the composition root for the cache path is split across three
  sites; `ResolverContext` leaks `PathBuf` (infra type) into a domain
  boundary.
- **ddd:** the homonym report (`head_sha`, `work_root`, ground/cache/
  snapshot/workspace); ACL/Published-Language/Conformist mapping; the
  "different sentences a domain expert says" test for the context split.
- **rust-systems:** the existing-type→existing-spec-heading map; confirmed
  forward types absent from the codebase; `Materialization` belongs in
  `orchestrator-runtime`, no new crate; the exact `####`-only spec shape
  that keeps graph-specs at 0.
- **solid:** `ensure_target_extracted` = 5 responsibilities / 4 change axes
  (SRP); CCP keeps cfdb+specs together; ISP on the three `ResolverContext`
  constructors; DIP on the hardcoded path; CRP on the four caches.

## S1 landing recipe (the "fix the key" slice, ships independently)

In one PR (so the ban-rule meets zero-violations):
1. Add `[materialization]` (`MaterializationConfig { cache_root }`) to the
   `Config` struct (`configuration.md` updated same PR; `## MaterializationConfig`
   heading added if it is a top-level pub struct).
2. Resolve `target_repo@base_branch → commit_sha` at intake; pin the clone
   to that SHA; write the real 40-char SHA to the marker.
3. Point the writer and reader at the same config-driven `cache_root`
   (eliminate `/var/lib/agentry/cfdb` at `anchor_resolver.rs:37` and
   `/tmp/agentry-cfdb-db-local` at `intake_validation.rs:263`).
4. Land `arch-ban-hardcoded-cfdb-cache-path.cypher` (now zero violations).
5. (Optional, stronger) introduce a `CommitSha` newtype so branch-name-as-key
   fails at compile time.

S2–S5 (unify the four caches into one `materialize(repo, ref)` subsystem,
migrate `EnsureExtractedRequest`/`EnsureExtractedOutcome` headings here,
node-agnostic seam) fold into the Executor port R3 (#727).
