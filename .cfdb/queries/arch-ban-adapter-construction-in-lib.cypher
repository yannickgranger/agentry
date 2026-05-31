// arch-ban-adapter-construction-in-lib.cypher — ban construction of
// concrete infra adapters (`LocalPodmanExecutor`, `RedisInventory`,
// `RedisReaperSink`) anywhere outside the composition root
// (`bin/orchestratord.rs`). The daemon library MUST NOT construct
// concrete adapters — both adapter selection and connection allocation
// are responsibilities of the composition root per RFC v4 step 3.
//
// Spec source: RFC v4 step 9b plus
// `specs/concepts/orchestration.md ## DaemonAdapters`. The
// `DaemonAdapters` bundle is the structural enforcement of this
// invariant — the binary builds the bundle and hands it to
// `daemon::run` / `daemon::boot`; the lib never calls `::new` on any
// adapter type.
//
// Mechanism: `:CallSite { callee_path = "LocalPodmanExecutor::new" |
// "RedisInventory::new" | "RedisReaperSink::new" }` joined to the
// caller via `[:INVOKES_AT]` — any caller whose qname starts with
// `orchestrator_runtime::` (i.e. is in the library, not a bin) is a
// violation. Tests are excluded via the standard `is_test = false`
// filter.
//
// Pre-existing violations after RFC v4 step 3 lands: 0. The only
// production callers today are in `bin/orchestratord.rs::build_executor`
// and `bin/orchestratord.rs::build_reaper_adapters` — these are
// categorized under `orchestrator_runtime::*` qnames by cfdb (since
// the bin lives inside the `orchestrator-runtime` crate as
// `src/bin/orchestratord.rs`), so the rule excludes them via file-path
// filter rather than qname-prefix filter.
//
// Pre-landing violation check:
//   cfdb extract --workspace . --db /tmp/cfdb-adapter-probe \
//       --keyspace agentry
//   cfdb query --db /tmp/cfdb-adapter-probe --keyspace agentry \
//       "MATCH (caller:Item)-[:INVOKES_AT]->(cs:CallSite) \
//        WHERE cs.callee_path IN ['LocalPodmanExecutor::new', \
//                                  'RedisInventory::new', \
//                                  'RedisReaperSink::new'] \
//          AND caller.qname =~ '^orchestrator_runtime::.*' \
//          AND caller.is_test = false AND cs.is_test = false \
//        RETURN caller.qname, cs.callee_path, cs.file, cs.line"
//   Expected: 0 rows.
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-adapter-construction-in-lib.cypher
//
// Expected: 0 violations on a clean tree.

MATCH (caller:Item)-[:INVOKES_AT]->(cs:CallSite)
WHERE cs.callee_path IN [
    'LocalPodmanExecutor::new',
    'RedisInventory::new',
    'RedisReaperSink::new'
  ]
  AND caller.is_test = false
  AND cs.is_test = false
  AND NOT cs.file =~ '.*/src/bin/.*\\.rs$'
RETURN caller.qname, cs.callee_path, cs.file, cs.line
