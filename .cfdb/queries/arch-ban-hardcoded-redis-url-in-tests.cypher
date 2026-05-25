// arch-ban-hardcoded-redis-url-in-tests.cypher — ban hardcoded local/private
// Redis URL literals in integration tests.
//
// The anti-pattern: a test helper that silently defaults to a hardcoded
// loopback/private host when its env-injection is unset. Shape:
//
//   let url = std::env::var("AGENTRY_TEST_REDIS_URL")
//       .unwrap_or_else(|_| "redis://127.0.0.1:6380".into());
//
// The fallback hides the test's dependency on a live Redis. Operators
// running locally without the env get silent connects to whatever happens
// to be listening on `127.0.0.1:6380`; CI without Redis gets confused
// failures instead of a clean skip. The correct pattern is fail-loud or
// early-return:
//
//   let url = std::env::var("AGENTRY_TEST_REDIS_URL").ok()?;  // helper returns Option
//   // OR
//   let Some(url) = std::env::var("AGENTRY_TEST_REDIS_URL").ok() else {
//       eprintln!("skipping: AGENTRY_TEST_REDIS_URL not set");
//       return;
//   };
//
// User directive (2026-05-25, verbatim): "AGAIN 2 anti-patterns you keep
// repeating: - hardcoded connection strings - poll/wait !!!!" — flagged
// REPEATEDLY. See ~/.claude/projects/-var-mnt-workspaces-agentry/memory/
// feedback_test_no_hardcoded_conn_no_poll.md for the binding rule.
//
// Scope: literal value matches `^redis://([credentials@])?(loopback|RFC1918):port`
// in any file under `tests/` (integration test surface). The rule does NOT
// apply to production code (production already uses RedisConfig injection
// throughout; this fence is specifically the test-time anti-pattern).
//
// Filters:
// - `l.value =~ '^redis://...'` — matches full Redis connection URL with
//   loopback (127.0.0.1, localhost) or RFC1918 private (10.*, 192.168.*)
//   host. Non-private hosts (`redis://test.example:1234` in config_test.rs)
//   are valid test fixtures and not matched.
// - `l.file =~ '.*/tests/.*\\.rs$'` — integration test files only.
// - `NOT l.file =~ '.*/spawner_test\\.rs$'` — spawner_test.rs is the
//   `rewrite_loopback_redis_url` unit-test file; its Redis URL literals
//   are TEST INPUTS to the URL-rewriter function under test, not
//   connection targets. Exempted by file path.
//
// Pre-existing violations confirmed cleared in same PR (2026-05-25):
//   crates/orchestrator-runtime/tests/delivery_test.rs:14         → ok()?
//   crates/orchestrator-runtime/tests/fsm_merge_status_skip.rs:52 → ok()?
//   crates/orchestrator-dashboard/tests/store_test.rs:38          → ok()?
//
// Cross-references:
// - qbot-core RFC 3058 §7.6 / RFC 018 §4 — bounded test-infra connection
//   discipline. Same principle here for Redis as for Postgres there.
// - Sibling rule (separate larger PR, deferred): `arch-ban-test-sleep`
//   for the wall-clock / poll-loop anti-pattern in tests. The two
//   patterns frequently compose — a hardcoded-conn test that polls
//   shared substrate is the canonical worst case.
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-hardcoded-redis-url-in-tests.cypher
//
// Expected: 0 violations on a clean tree. Any row is a violation.

MATCH (l:Literal)
WHERE l.value =~ '^redis://([^"]*@)?(127\\.0\\.0\\.1|localhost|10\\.|192\\.168\\.).*:\\d+.*$'
  AND l.file =~ '.*/tests/.*\\.rs$'
  AND NOT l.file =~ '.*/spawner_test\\.rs$'
RETURN l.value, l.crate, l.file, l.line
