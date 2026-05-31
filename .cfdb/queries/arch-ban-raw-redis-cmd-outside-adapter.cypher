// arch-ban-raw-redis-cmd-outside-adapter.cypher — ban application
// code from issuing raw `redis::cmd(...)` invocations directly.
// Application code should reach for either:
//   - typed `AsyncCommands` / `Commands` trait methods
//     (`conn.set_ex(...)`, `conn.expire(...)`, `conn.xadd(...)`,
//     `conn.lrange(...)`, `redis::Commands::lrange(...)`, etc.), or
//   - one of the `orchestrator_infra::redis_io` adapter helpers
//     (`set_nx_ex`, `xadd_capped`, `xtrim_capped`, `xtrim_exact`,
//     `scan_match`, `xrange`, `xrevrange_count`, `xread_block`, …)
//
// Why: `redis::cmd("STRING")` is stringly-typed and bypasses the
// adapter facade. The fence keeps every Redis command in either the
// typed trait API (compile-time-checked) or behind an adapter helper
// (one place to add tracing/metrics/timeouts uniformly).
//
// Spec source: RFC v4 §Out of scope row
// `arch-ban-raw-redis-cmd-outside-adapter.cypher`; landed by #1037.
//
// Mechanism: `:Literal { value =~ '.*redis::cmd\\(.*' }` matches any
// source line containing the literal `redis::cmd(`. Tests are
// excluded via `is_test = false`. File-path exclusions cover the
// adapter facade and the standalone sync-redis query tool:
//   - `*_redis.rs` (per-context adapter convention)
//   - `redis_io.rs` (the orchestrator-infra facade — every adapter
//     helper lives here, and they internally call `redis::cmd(...)`)
//   - `*/trace-query/src/*.rs` (standalone read-only query tool;
//     uses sync `redis::Connection`, has no orchestrator-infra dep
//     so cannot call the async helpers — the manual `redis::Value`
//     walking and the LRANGE typed call are the only redis surface
//     in the entire crate; the one remaining `redis::cmd("XRANGE")`
//     is for sync stream reads with no typed `redis::Commands`
//     equivalent in scope today)
//   - `*/tests/*` (test fixtures)
//
// Pre-landing violation cleanup (#1037): 19 violators across 10
// files (orchestrator-runtime + agentry-role-runtime + dashboard)
// rewired through typed `AsyncCommands` methods or
// `orchestrator_infra::redis_io` helpers. Each violator file now
// holds zero `redis::cmd(` calls.
//
// Pre-landing violation check:
//   cfdb extract --workspace . --db /tmp/cfdb-redis-cmd \
//       --keyspace agentry
//   cfdb query --db /tmp/cfdb-redis-cmd --keyspace agentry \
//       "MATCH (l:Literal) WHERE l.value =~ '.*redis::cmd\\\\(.*' \
//          AND l.is_test = false \
//          AND NOT l.file =~ '.*_redis\\\\.rs$' \
//          AND NOT l.file =~ '.*/redis_io\\\\.rs$' \
//          AND NOT l.file =~ '.*/trace-query/src/.*\\\\.rs$' \
//          AND NOT l.file =~ '.*/tests/.*' \
//        RETURN l.file, l.line, l.col, l.value"
//   Expected: 0 rows.
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-raw-redis-cmd-outside-adapter.cypher
//
// Expected: 0 violations on a clean tree.

MATCH (l:Literal)
WHERE l.value =~ '.*redis::cmd\\(.*'
  AND l.is_test = false
  AND NOT l.file =~ '.*_redis\\.rs$'
  AND NOT l.file =~ '.*/redis_io\\.rs$'
  AND NOT l.file =~ '.*/trace-query/src/.*\\.rs$'
  AND NOT l.file =~ '.*/tests/.*'
RETURN l.file, l.line, l.col, l.value
