// arch-ban-fence-severity-warn.cypher — ban Severity::Warn inside the
// FENCE_MATRIX const definition in precommit_gate.rs.
//
// Policy source: reviewer_fence.md INV-reviewer_fence-threshold-comparison:
// "No fence emits a Warn-severity finding (all are Blocker by construction)".
// The diff-scope safety that makes Blocker safe for metric fences is provided
// by run_fence, which filters ra-query invocations to git-diff changed files
// (so pre-existing debt in untouched code is never flagged).
//
// Scope: ONLY the FENCE_MATRIX const definition. The following Severity::Warn
// sites elsewhere in precommit_gate.rs are legitimate and intentionally out
// of scope:
//   - parse_severity default arm — maps unknown severity strings to Warn
//     (daemon-side fallback, not a metric-fence policy path)
//   - callers_fence_skipped / pub_surface_unresolved / callers_unresolved —
//     degraded-path signals (substrate or resolution failures, not code quality)
//   - parse_unwraps_findings — auditor-runner path, Warn is doctrine per
//     reviewer_fence.md ## RaQueryPrePass
//
// Mechanism: cfdb models each `Severity::Warn` literal as a CallSite node
// with callee_path = 'Severity::Warn'. The rule joins to the enclosing
// Item via [:INVOKES_AT] and filters to items whose qname matches
// FENCE_MATRIX, scoping the check to the const initialiser exclusively.
//
// Verified zero violations on develop tip post-S3b (all four metric-fence
// rows changed to Severity::Blocker).
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-fence-severity-warn.cypher
//
// Expected: 0 violations on a clean tree. Any row is a violation.

MATCH (caller:Item)-[:INVOKES_AT]->(cs:CallSite)
WHERE cs.callee_path = 'Severity::Warn'
  AND caller.qname =~ '.*FENCE_MATRIX'
RETURN caller.qname, cs.callee_path, cs.file, cs.line
