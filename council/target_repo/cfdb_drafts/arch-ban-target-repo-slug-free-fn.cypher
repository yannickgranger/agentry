// arch-ban-target-repo-slug-free-fn.cypher — bans direct calls to the
// free function `sanitize_target_repo_slug` outside the canonical
// `TargetRepo::slug` method on the typed routing-key value.
//
// Rationale: slug derivation is the single most security-load-bearing
// transformation of target_repo (it determines the cfdb keyspace name,
// the filesystem path component, and the cache marker name). After
// brief 1 lands the typed `TargetRepo`, the slug derivation lives on
// `TargetRepo::slug()` — collision-resistant via `_` → `__` pre-encoding.
// The free `sanitize_target_repo_slug` function is preserved for
// source-compat (one caller in `anchor_resolver.rs::for_target_repo`
// delegates to `TargetRepo::slug()`); any NEW caller is a violation
// because the free fn accepts `&str`, allowing arbitrary unvalidated
// strings to be slugged as if they were routing keys — exactly the
// cross-target collision risk the typed accessor exists to close.
//
// The cfdb extractor surfaces a `:CallSite` per call expression with
// `callee_path` carrying the textual callee identifier the author
// wrote. For `sanitize_target_repo_slug(...)` (free fn call form),
// `callee_path = 'sanitize_target_repo_slug'`. Exact equality is
// safe — the function name is unique in the agentry workspace.
//
// Filters:
// - cs.callee_path = 'sanitize_target_repo_slug' — restricts to the
//   bare-name call form for the free function.
// - caller.is_test = false AND cs.is_test = false — exempt test scopes
//   per the same convention as arch-ban-unwrap-in-prod.cypher.
// - NOT caller.qname =~ '.*::sanitize_target_repo_slug$' — exempt the
//   function body itself from matching its own forward-compat
//   delegation to TargetRepo::slug.
// - NOT caller.qname =~ 'orchestrator_runtime::anchor_resolver::for_target_repo$'
//   — exempt the one legitimate caller during the migration window.
//   Filter by `caller.qname` regex, not by `cs.file` regex, because
//   cfdb path normalization differs across environments (process-exit
//   rule precedent).
//
// Pre-landing fix list (must be in the same brief that lands this rule):
//   None. Brief 1's migration converts `for_target_repo` to delegate
//   to `TargetRepo::slug()`, leaving the free fn body itself as the
//   only post-migration caller — already exempt by the qname filter.
//
// Verified zero violations on develop tip after brief 1 migration.
//
// Expected: 0 violations on a clean tree. Any row is a violation.

MATCH (caller:Item)-[:INVOKES_AT]->(cs:CallSite)
WHERE cs.callee_path = 'sanitize_target_repo_slug'
  AND caller.is_test = false
  AND cs.is_test = false
  AND NOT caller.qname =~ '.*::sanitize_target_repo_slug$'
  AND NOT caller.qname =~ 'orchestrator_runtime::anchor_resolver::for_target_repo$'
RETURN caller.qname, caller.crate, cs.file, cs.line
