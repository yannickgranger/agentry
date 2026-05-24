// arch-ban-dol-callers.cypher — ban calls to the dispatch-on-landing
// (DOL) entry/composer functions (`dol_on_brief_terminal`,
// `compose_meta_verdict`) from production code outside the
// `dispatch_on_landing` module and the daemon's terminal-handler
// hook sites.
//
// Spec source: RFC v4 step 9c plus
// `specs/concepts/orchestration.md ## DolEmitPort / ## DolRecordPort /
// ## EmitGuardOutcome`. The DOL reducer is invoked exactly once per
// brief by the daemon's terminal-handler hook (`daemon.rs`); every
// other access to the meta-verdict compose path must go through the
// declared ports rather than reaching directly into the dispatch_on_landing
// free fns. The composer is a closed reducer; sprinkling its callers
// across the codebase would re-open the double-emit / out-of-order
// race window that the SETNX `EmitGuardOutcome` guard exists to close.
//
// Mechanism: `:CallSite { callee_path = 'dol_on_brief_terminal' |
// 'compose_meta_verdict' }` joined to the caller via `[:INVOKES_AT]`.
// The rule excludes:
//   - dispatch_on_landing.rs itself (intra-module recursive calls:
//     dol_on_brief_terminal → compose_meta_verdict,
//     on_all_children_resolved → compose_meta_verdict, etc.);
//   - daemon.rs's two hook sites (the legitimate terminal-handler
//     entry points after handle_brief returns).
//
// Tests are excluded via the standard `is_test = false` filter; the
// integration test in `tests/daemon_test.rs` references
// `compose_meta_verdict` via the re-export pinned for backward
// compat and stays test-scoped.
//
// Pre-existing violations after RFC v4 step 7 lands: 0.
//
// Exemption list (spelled out file-by-file per RFC v4 step 9c):
//   - crates/orchestrator-runtime/src/dispatch_on_landing.rs (the
//     module that owns the reducer; recursive helper calls are
//     legitimate).
//   - crates/orchestrator-runtime/src/daemon.rs (the daemon's post-
//     handle_brief terminal-handler hook; the only production caller
//     of dol_on_brief_terminal, lines 629 + 653).
//
// Pre-landing violation check:
//   cfdb extract --workspace . --db /tmp/cfdb-dol-probe \
//       --keyspace agentry
//   cfdb query --db /tmp/cfdb-dol-probe --keyspace agentry \
//       "MATCH (caller:Item)-[:INVOKES_AT]->(cs:CallSite) \
//        WHERE cs.callee_path IN ['dol_on_brief_terminal', 'compose_meta_verdict'] \
//          AND caller.is_test = false AND cs.is_test = false \
//          AND NOT cs.file =~ '.*/dispatch_on_landing\\.rs$' \
//          AND NOT cs.file =~ '.*/daemon\\.rs$' \
//        RETURN caller.qname, cs.callee_path, cs.file, cs.line"
//   Expected: 0 rows.
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-dol-callers.cypher
//
// Expected: 0 violations on a clean tree.

MATCH (caller:Item)-[:INVOKES_AT]->(cs:CallSite)
WHERE cs.callee_path IN [
    'dol_on_brief_terminal',
    'compose_meta_verdict'
  ]
  AND caller.is_test = false
  AND cs.is_test = false
  AND NOT cs.file =~ '.*/dispatch_on_landing\\.rs$'
  AND NOT cs.file =~ '.*/daemon\\.rs$'
RETURN caller.qname, cs.callee_path, cs.file, cs.line
