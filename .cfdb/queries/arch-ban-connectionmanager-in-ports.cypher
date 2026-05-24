// arch-ban-connectionmanager-in-ports.cypher — ban
// `redis::aio::ConnectionManager` from appearing as a
// type-qualified path in `lifecycle_ports.rs`. The lifecycle ports
// describe ABSTRACT contracts (`EventSource`, `StateProjector`,
// `TraceWriter`, `TraceReader`); leaking a concrete Redis connection
// type through their signatures destroys the abstraction the RFC v4
// cleavage introduced.
//
// Spec source: RFC v4 §Landing sequence step 9 (cfdb rules) plus the
// per-port spec H2s in `specs/concepts/brief_state_stream.md`. The
// port contracts return `Result<..., EventSourceError>` etc.; none
// of them take or return a `ConnectionManager`.
//
// Schema constraint: cfdb's `:Item` qname-shape captures fully-
// qualified item names but not parameter types. A "ConnectionManager
// appears in a fn parameter" check requires the `:Use` model which
// cfdb does not expose today. The fallback below uses `:Literal`
// matching on the type identifier as a string — this catches the
// rare case where the type name appears as a doc-comment string
// literal in production source (false positive) but does NOT catch
// the actual semantic violation of taking `ConnectionManager` as a
// parameter (false negative).
//
// Companion text-grep fence in `scripts/arch-check.sh`
// (`ConnectionManager-in-lifecycle-ports fence`) catches the
// semantic violation directly via grep — that is the load-bearing
// guard. This cypher rule is doctrine documentation that lights up
// only if `ConnectionManager` appears as a Rust string literal in
// `lifecycle_ports.rs` (which would itself be a smell).
//
// Pre-landing violation check:
//   cfdb extract --workspace . --db /tmp/cfdb-cm-probe --keyspace agentry
//   cfdb query --db /tmp/cfdb-cm-probe --keyspace agentry \
//       "MATCH (l:Literal) WHERE l.value = 'ConnectionManager' \
//        AND l.file =~ '.*lifecycle_ports\\.rs$' RETURN l.file, l.line"
//   Result: 0 rows on a clean tree.
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-connectionmanager-in-ports.cypher
//
// Expected: 0 violations on a clean tree.

MATCH (l:Literal)
WHERE l.value = 'ConnectionManager'
  AND l.file =~ '.*lifecycle_ports\\.rs$'
  AND l.is_test = false
RETURN l.file, l.line, l.col, l.value
