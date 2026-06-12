// arch-ban-test-hook-call-in-src.cypher — ban production code from calling
// the `*_for_test` hooks: test-only mutation surfaces must never be invoked
// from src/ (#1918 item 2, audit cluster-7).
//
// Spec source: specs/concepts/configuration.md ## WorkspaceConfig prose —
//   "`reset_for_test` is `pub` (not `#[cfg(test)]`) per the design rationale
//   that the peer `tests/` integration-test crate cannot see test-gated
//   items in the lib." The pub-ness is adjudicated design (inline
//   `#[cfg(test)]` under src/ is banned by
//   arch-ban-inline-cfg-test-in-src.cypher, and cargo gives integration
//   tests no view of test-gated lib items). This rule fences the residual
//   hazard that pub-ness creates: a production call site.
//
// Precedent: .cfdb/queries/arch-ban-read-next-brief-callers.cypher
//   (same `:CallSite` / `[:INVOKES_AT]` vocabulary; same single-permitted-
//   caller-population shape — here the permitted population is empty).
//
// Rationale: the hooks reset or expose process-wide statics —
// `BriefWorkspace::reset_for_test`, `__bare_clone_locks_for_test`,
// `__lock_for_bare_for_test`, `__workspace_root_for_test` (workspace.rs),
// `__registry_for_test` (runtime_registry.rs), `__conn_for_test`
// (observe state.rs). Called from production they would wipe the daemon's
// workspace root, leak the container registry, or hand out the SQLite
// connection outside its lock discipline. Today zero src call sites exist;
// this rule makes that permanent for the whole `*_for_test` family,
// including hooks added later under the same naming convention.
//
// Mechanism: cfdb extracts `:CallSite` nodes from src/ only (test crates
// under tests/ are not extracted), storing method and fn calls by callee
// path that ends with the bare fn name. Any production call to a
// `*_for_test` fn therefore surfaces as a `:CallSite` whose `callee_path`
// matches the suffix pattern below; the tests/-crate callers that
// legitimately consume the hooks never appear in the graph. The `is_test`
// filters are defensive parity with the read_next_brief fence — they keep
// the rule correct even if a future extractor version starts indexing
// test code.
//
// The naming convention is the contract: a test-only hook in src/ MUST be
// named `*_for_test` (existing convention, 6/6 hooks conform), which is
// what makes this fence total over the family without enumerating qnames.
//
// Pre-landing violation check (expected 0 rows on a clean tree):
//   cfdb extract --workspace . --db /tmp/cfdb-probe --keyspace agentry
//   cfdb query --db /tmp/cfdb-probe --keyspace agentry \
//       "MATCH (caller:Item)-[:INVOKES_AT]->(cs:CallSite) \
//        WHERE cs.callee_path =~ '.*_for_test$' \
//          AND caller.is_test = false AND cs.is_test = false \
//        RETURN caller.qname, cs.callee_path, cs.file, cs.line"
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-test-hook-call-in-src.cypher
//
// Expected: 0 violations on a clean tree.

MATCH (caller:Item)-[:INVOKES_AT]->(cs:CallSite)
WHERE cs.callee_path =~ '.*_for_test$'
  AND caller.is_test = false
  AND cs.is_test = false
RETURN caller.qname, cs.callee_path, cs.file, cs.line
