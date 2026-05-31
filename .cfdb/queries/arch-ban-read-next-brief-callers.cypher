// arch-ban-read-next-brief-callers.cypher — the blocking intake reader
// `redis_io::read_next_brief` (XREAD BLOCK 5000 on agentry:briefs) MUST be
// called from exactly ONE site: the daemon intake loop in `brief_sequencer.rs`.
//
// Rationale: a blocking XREAD occupies the single multiplexed client socket
// for its whole block window, so any consumer sharing that connection has
// its commands client-side-serialized behind the block (monitoring.md's
// connection-ownership invariant). The intake reader runs on a dedicated
// `IntakeConn` (a newtype whose only constructor opens a fresh connection,
// so it can never be a clone of the dispatch connection). Allowing
// `read_next_brief` to be called from a SECOND site would reintroduce the
// risk of a blocking read on a shared/command connection — the 2026-05-29
// ~5s/step dispatch latency, where every per-step `handle_brief` read
// serialized behind the 5s intake block.
//
// Mechanism: `:CallSite { callee_path = 'read_next_brief' }` joined to the
// caller via `[:INVOKES_AT]` (same vocabulary as
// arch-ban-dol-callers.cypher). Unlike the ConnectionManager-in-ports rule,
// this is NOT documentation-only: cfdb models call sites, so the
// single-call-site constraint is enforced structurally here. The companion
// `IntakeConn` newtype is the compiler fence (the shared `ConnectionManager`
// cannot be passed to `read_next_brief`); the `scripts/arch-check.sh`
// "intake dedicated-connection fence" grep asserts the brief_sequencer call uses
// `intake_conn`, not the shared `conn`; and `monitoring.md ## IntakeConn`
// is the graph-specs equivalence anchor. Four layers, one invariant.
//
// Pre-landing violation check (expected 0 rows on a clean tree):
//   cfdb extract --workspace . --db /tmp/cfdb-rnb-probe --keyspace agentry
//   cfdb query --db /tmp/cfdb-rnb-probe --keyspace agentry \
//       "MATCH (caller:Item)-[:INVOKES_AT]->(cs:CallSite) \
//        WHERE cs.callee_path = 'redis_io::read_next_brief' AND caller.is_test = false \
//          AND cs.is_test = false AND NOT cs.file =~ '.*/brief_sequencer\\.rs$' \
//        RETURN caller.qname, cs.file, cs.line"
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-read-next-brief-callers.cypher
//
// Expected: 0 violations on a clean tree.

// `callee_path =~ '.*read_next_brief$'` matches both the path-qualified call
// cfdb stores today (`redis_io::read_next_brief`, from the `use ...{redis_io}`
// import) AND a bare `read_next_brief` a future direct-import refactor would
// store — so the fence does not silently go vacuous if the import style
// changes. The `scripts/arch-check.sh` grep + the `IntakeConn` newtype are
// the other backstops.
MATCH (caller:Item)-[:INVOKES_AT]->(cs:CallSite)
WHERE cs.callee_path =~ '.*read_next_brief$'
  AND caller.is_test = false
  AND cs.is_test = false
  AND NOT cs.file =~ '.*/brief_sequencer\\.rs$'
RETURN caller.qname, cs.callee_path, cs.file, cs.line
