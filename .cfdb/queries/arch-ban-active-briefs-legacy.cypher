// arch-ban-active-briefs-legacy.cypher — ban the literal
// `agentry:active_briefs` Redis key in production source. Defends the
// deprecation declared in
// `specs/concepts/brief_state_stream.md:134-138`.
//
// Spec source: `specs/concepts/brief_state_stream.md:134-138`
// (`#### Operational invariants (not enforced by graph-specs)`,
// bullet 6): "The legacy `agentry:active_briefs` set is **deprecated**
// by the FSM: consumers that previously polled it for 'is this brief
// still running?' must instead read the state key and inspect the
// `BriefState` discriminator (`Shipped` and `Failed` are the only
// terminals)."
// INV-back-link: INV-brief_state_stream-active-briefs-deprecated
//
// Rationale: the per-brief FSM lifecycle (PR-set #246, #300) replaced
// the SADD-on-intake / SREM-after-handle_brief invariant of
// `agentry:active_briefs` with the state-key derivation
// (`agentry:brief:*:state` + `BriefState` discriminator). The dashboard
// migrated in `derive_active_briefs`
// (`crates/orchestrator-dashboard/src/routes/views.rs:40`), which
// scans `agentry:brief:*:state` and filters out `Shipped` and
// `Failed`. The legacy key is no longer maintained anywhere; any
// production read or write of it would interpret a stale view of
// the system.
//
// Mechanism: match every `:Literal` node whose `value` is exactly
// `'agentry:active_briefs'` in production scope. cfdb v0.4.0+
// extracts string literals from `syn::Lit::Str` occurrences (RFC-041);
// doc comments and `cfg(feature=)` literals are not modelled and not
// in scope.
//
// Scope filter:
// - `l.value = 'agentry:active_briefs'` — exact-equality match on
//   the deprecated key.
// - `l.is_test = false` — production-only. Migration / contract
//   tests may legitimately reference the literal as a negative
//   assertion ("this key MUST NOT appear in active read paths");
//   such tests live under `#[cfg(test)]` and are excluded from
//   the production scope.
//
// Why workspace-wide instead of file-scoped (cf.
// `arch-ban-dollar-literal-in-lifecycle-redis`): the legacy key is
// deprecated EVERYWHERE — no crate or file is exempt. The dollar-
// literal rule was scoped because `"$"` is a doctrine-correct XREAD
// start for different streams (`agentry:verdicts` live-tail in the
// dashboard, `agentry:briefs` submit-time cursor in the daemon).
// `agentry:active_briefs` has no doctrine-correct production use.
//
// Pre-landing fix list (must be in the same brief that lands this rule):
//   None. Verified zero `:Literal` matches on `origin/develop` tip
//   5f0affe (post-#660 merge, 2026-05-18). The dashboard's previous
//   `active_briefs()` SMEMBERS path is gone; the current
//   `derive_active_briefs` reads `agentry:brief:*:state` instead.
//
// Companion-trigger surface: a violation of this rule is itself the
// negative test — adding e.g. `conn.sadd("agentry:active_briefs", ...)`
// to any production fn would emit one `:Literal` row matching the
// filter. No separate snippet-based test fixture is required.
//
// Out of scope (deferred to follow-up issues):
// - `crates/orchestrator-runtime/src/daemon.rs:1710` — stale doc
//   comment "The dashboard's `active_briefs()` does SMEMBERS+MGET"
//   describes the pre-deprecation read path. The body-backfill
//   function it documents is still load-bearing for the new
//   `derive_active_briefs` MGET path; only the SMEMBERS reference
//   is stale.
// - `specs/concepts/monitoring.md:221-225` — describes
//   `agentry:active_briefs` as "the source of truth for briefs in
//   flight", which contradicts `brief_state_stream.md`'s deprecation.
//   Spec-vs-spec drift across bounded contexts; reconcile via spec
//   PR.
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-active-briefs-legacy.cypher
//
// Expected: 0 violations on a clean tree. Any row is a violation.

MATCH (l:Literal)
WHERE l.value = 'agentry:active_briefs'
  AND l.is_test = false
RETURN l.file, l.line, l.col, l.value
