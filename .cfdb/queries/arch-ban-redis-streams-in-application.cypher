// arch-ban-redis-streams-in-application.cypher — ban application
// code from importing or referencing `redis::streams::*` types
// directly. The intent: stream-shape parsing belongs in the
// `orchestrator-infra::redis_io` adapter facade (or in `*_redis.rs`
// sibling adapter modules), NOT in business-logic modules. Forcing
// every reader through the adapter keeps the `redis` crate's
// stream-reply shape behind one boundary and makes future redis
// version bumps a one-file change.
//
// Spec source: RFC v4 §cfdb rules row `arch-ban-redis-streams-in-
// application.cypher` (originally deferred to follow-up RFC per
// `## Inherited bugs`; landed by issue #1036).
//
// Mechanism: `:Literal { value =~ 'redis::streams::.*' }` matches
// any source line carrying the string `redis::streams::` — covers
// `use redis::streams::{...}` import statements, `let x: redis::
// streams::Type` type annotations, and `redis::streams::Type::new`
// constructor calls. Tests are excluded via `is_test = false`.
// Adapter files are excluded by file-path filter:
//   - `*_redis.rs` (existing per-context adapter convention —
//     `lifecycle_redis.rs`, `lesson_store_redis.rs`, `reaper_redis.rs`)
//   - `redis_io.rs` (the orchestrator-infra facade — single source
//     of truth for stream-shape parsing)
//   - `*/tests/*` (test fixtures)
//
// Doc-comment hits (`///` and `//!`) are NOT matched because cfdb's
// `:Literal` model captures string and identifier literals only, not
// markdown commentary. A stale doc-comment mentioning `redis::streams`
// inside a non-adapter file is therefore allowed by the fence; the
// rule's load-bearing target is real type references in code.
//
// Pre-landing violation cleanup (#1036): 14 violators across 11
// files routed through new `redis_io::StreamEntry` + `xrange`,
// `xrange_count`, `xrevrange_count`, `xread_block` helpers. Each
// violator file now consumes domain-shaped `StreamEntry` rows and
// holds zero `redis::streams::*` references.
//
// Pre-landing violation check:
//   cfdb extract --workspace . --db /tmp/cfdb-redis-streams \
//       --keyspace agentry
//   cfdb query --db /tmp/cfdb-redis-streams --keyspace agentry \
//       "MATCH (l:Literal) WHERE l.value =~ '.*redis::streams::.*' \
//          AND l.is_test = false \
//          AND NOT l.file =~ '.*_redis\\.rs$' \
//          AND NOT l.file =~ '.*/redis_io\\.rs$' \
//          AND NOT l.file =~ '.*/tests/.*' \
//        RETURN l.file, l.line, l.col, l.value"
//   Expected: 0 rows.
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-redis-streams-in-application.cypher
//
// Expected: 0 violations on a clean tree.

MATCH (l:Literal)
WHERE l.value =~ '.*redis::streams::.*'
  AND l.is_test = false
  AND NOT l.file =~ '.*_redis\\.rs$'
  AND NOT l.file =~ '.*/redis_io\\.rs$'
  AND NOT l.file =~ '.*/tests/.*'
RETURN l.file, l.line, l.col, l.value
