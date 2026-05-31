// arch-ban-test-sleep.cypher — ban wall-clock sleep calls in test code.
//
// Stage C of issue #1154 (fleet_idle_tracker negative-property migration):
// all 16 pre-existing violations resolved; this rule lands in BLOCK
// (zero-tolerance) mode. No future sleep introduction is permitted without
// a new brief and a deterministic replacement.
//
// Anti-pattern (FORBIDDEN):
//   tokio::time::sleep(Duration::from_secs(N)).await;   // wall-clock wait
//   std::thread::sleep(Duration::from_secs(N));          // blocking sleep
//
// Preferred replacements (from #1154 cluster briefs):
//   - XREAD BLOCK N on a boundary stream — deterministic, fail-fast on
//     first unexpected emission (specs/concepts/boundary_signaling.md
//     ## Operational invariants)
//   - CompletionSignal + notify/notified — in-process synchronization
//   - std::future::pending::<()>().await; unreachable!() — never-resolve mock
//
// cfdb scope note: the extractor walks src/ only; tests/ integration files
// are not extracted into :Item or :CallSite nodes (see comments in
// arch-ban-inline-cfg-test-in-src.cypher and scripts/arch-check.sh).
// This rule therefore gates:
//   (a) sleep calls within cfg(test) scopes in src/ — caller.is_test = true
//   (b) sleep calls in any tests/ path — cs.file regex (future-proof: triggers
//       automatically when cfdb extends its extraction scope to tests/).
// The companion enforcement path for (b) today is the grep fence in
// scripts/arch-check.sh (==> bare-sleep fence (tests/)).
//
// User directive (2026-05-25, verbatim): "AGAIN 2 anti-patterns you keep
// repeating: - hardcoded connection strings - poll/wait !!!!" — flagged
// REPEATEDLY. See feedback_test_no_hardcoded_conn_no_poll.md for the binding
// rule. See the hardcoded-redis-url fence in scripts/arch-check.sh for the
// other anti-pattern in the same family.
//
// Pre-existing violations confirmed cleared in same PR cluster (#1154):
//   crates/orchestrator-runtime/tests/fleet_idle_tracker_test.rs   → XREAD BLOCK (this PR)
//   (15 other sites resolved in prior briefs #1265, #1259, #1318)
//
// Cross-references:
// - specs/concepts/boundary_signaling.md ## Operational invariants
// - specs/concepts/dreaming.md ## Trigger ingress
// - issue #1154 Stage C: 'All 16 violations resolved'
// - scripts/arch-check.sh ==> bare-sleep fence (tests/) (companion grep enforcement)
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-test-sleep.cypher
//
// Expected: 0 violations on a clean tree. Any row is a violation.

MATCH (caller:Item)-[:INVOKES_AT]->(cs:CallSite)
WHERE (cs.callee_path = 'sleep'
    OR cs.callee_path = 'tokio::time::sleep'
    OR cs.callee_path = 'std::thread::sleep'
    OR cs.callee_path = 'thread::sleep')
  AND (caller.is_test = true
    OR cs.file =~ '.*/tests/.*\\.rs$')
RETURN caller.qname, caller.crate, cs.file, cs.line, cs.callee_path
