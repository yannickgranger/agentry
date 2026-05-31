// arch-ban-dollar-literal-in-lifecycle-redis.cypher — ban the `"$"`
// string literal in the lifecycle-Redis adapter module. Defends the
// per-brief trace cursor invariant in
// `specs/concepts/brief_state_stream.md`.
//
// Spec source: `specs/concepts/brief_state_stream.md:113-117`
// (`#### Operational invariants (not enforced by graph-specs)`, bullet
// 1): "`RedisEventSource` MUST start `XREAD` from `\"0-0\"`, never
// from `\"$\"`. Starting at `\"$\"` would miss events emitted between
// the brief's dispatch and the daemon's first `XREAD` call — the
// trace stream is empty at dispatch and every entry arrives after, so
// the `\"0-0\"` start is race-free by construction."
// INV-back-link: INV-brief_state_stream-xread-from-zero
//
// Rationale: the per-brief trace stream
// `agentry:brief:{id}:trace` is empty at dispatch and every event
// arrives strictly after the first `XREAD` returns. Starting the
// cursor at `"0-0"` reads from the beginning of the stream race-free;
// starting at `"$"` reads only entries posted AFTER the XREAD call,
// which drops the daemon's startup-window events for that brief. The
// spec section marks this as one of the "subsumed bug classes" the
// FSM lifecycle exists to close.
//
// Mechanism: cfdb v0.4.0+ models `:Literal` nodes for `syn::Lit::Str`
// occurrences in production source (RFC-041). This rule matches the
// `"$"` literal narrowly: orchestrator-runtime crate, lifecycle_redis*
// file path, non-test scope. The constructor `RedisEventSource::new`
// and any future split-file siblings (`lifecycle_redis_*.rs`) are
// covered by the regex.
//
// Why a literal-ban and not a constructor-shape check: cfdb models
// `:Item`, `:Field`, `:Param`, and `:CallSite` nodes but does not
// introspect fn bodies to assert field-init shapes. The presence of
// `"$"` in this file is a tight proxy for the invariant breach —
// any author writing `cursor: "$".to_string()` in `RedisEventSource`
// or its siblings will trip the rule. Defence in depth: spec prose
// + ban rule + `RedisEventSource::new` doc comment together flag the
// mistake at three layers.
//
// Scope filter:
// - `l.crate = 'orchestrator-runtime'` — narrow to the daemon
//   lifecycle Redis adapter crate. The dashboard's separate `XREAD
//   $` usage (live-only fanout on `agentry:verdicts`,
//   `crates/orchestrator-dashboard/src/store.rs:444`) is doctrine-
//   correct for that stream — history is irrelevant for SSE clients
//   and "$" is the right starting cursor — and lives in a different
//   crate, so this scope filter excludes it.
// - `l.file =~ '.*lifecycle_redis.*\\.rs$'` — narrow to the file
//   (and any future split modules) hosting `RedisEventSource`. The
//   daemon's submit-time `agentry:briefs` cursor (`daemon.rs:173`,
//   `let mut last_id = "$".to_string(); // only new briefs`) is a
//   different stream — daemon-wide global brief intake, not per-
//   brief trace consumption — and its `"$"` start is doctrine-
//   correct. The file-regex excludes it without naming it.
// - `l.is_test = false` — production-only. Test fixtures may
//   legitimately exercise `resume_from` with arbitrary cursor
//   strings including `"$"`.
//
// Pre-landing fix list (must be in the same brief that lands this rule):
//   None. Verified zero violations on `origin/develop` tip 1da5db7
//   (2026-05-18). The file's only `"$"` references are in the
//   constructor doc comment (which `:Literal` does not emit — doc
//   comments are not `syn::Lit::Str`) and parametric `xread_options`
//   callsites that read from `self.cursor.as_str()`.
//
// Companion-trigger surface: a violation of this rule is itself the
// negative test — adding `cursor: "$".to_string()` to
// `RedisEventSource::new` would emit one `:Literal` row matching all
// filters. No separate snippet-based test fixture is required.
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-dollar-literal-in-lifecycle-redis.cypher
//
// Expected: 0 violations on a clean tree. Any row is a violation.

MATCH (l:Literal)
WHERE l.value = '$'
  AND l.crate = 'orchestrator-runtime'
  AND l.file =~ '.*lifecycle_redis.*\\.rs$'
  AND l.is_test = false
RETURN l.file, l.line, l.col, l.value
