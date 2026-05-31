// arch-ban-reaper-clone-conn.cypher — ban Redis(Inventory|ReaperSink)::new
// call sites that receive a .clone() argument whose source is NOT the
// dedicated reaper connection (`reaper_conn`).
//
// Invariant: the reaper's RedisInventory and RedisReaperSink MUST be
// constructed from a dedicated connection (redis_io::connect), not a
// clone of the daemon's dispatch ConnectionManager. Sharing one
// multiplexed socket with the continuous blocking XREAD readers (main
// loop + agent-state projector) client-side-serializes the reaper's
// non-blocking sweeps (#748).
//
// The one allowed clone pattern: build_reaper_adapters clones the
// reaper's *own* dedicated connection between the inventory and the
// sink halves (`reaper_conn.clone()`). Both halves share one dedicated
// connection that is NOT the dispatch loop's. This is the only
// legitimate source for a `.clone()` argument at these call sites.
//
// cfdb vocabulary used: :CallSite nodes connected via -[:HAS_ARG]->
// to :Argument nodes. Each :Argument carries `source_text`, `kind`,
// and `position` attrs, introduced in the cfdb develop tip pinned in
// .cfdb/cfdb.rev (5f5bf644...). Prior cfdb versions lacked HAS_ARG
// edges; this rule requires the pinned tip.
//
// Replaces the text-pattern grep in scripts/arch-check.sh (removed in
// the same PR) that approximated this constraint via identifier naming.
// The cypher form is structural: it checks the actual data-flow edge
// (HAS_ARG) and argument source text, not just identifier substrings.
//
// Pre-landing fix list:
//   None. Verified zero violations on origin/develop tip with the
//   reaper_conn.clone() exemption applied.
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-reaper-clone-conn.cypher
//
// Expected: 0 violations on a clean tree. Any row is a violation.

MATCH (cs:CallSite)-[:HAS_ARG]->(arg:Argument)
WHERE cs.qname =~ ".*Redis(Inventory|ReaperSink)::new.*"
  AND arg.kind = "method_call"
  AND arg.source_text =~ ".*\\.clone\\(\\).*"
  AND NOT arg.source_text =~ "reaper_conn\\.clone\\(\\)"
RETURN cs.qname, cs.file, cs.line, arg.source_text
