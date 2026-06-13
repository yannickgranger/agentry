// arch-ban-role-merge-not-ci-watcher.cypher — pin the Gitea merge endpoint
// to the two authorised callers.
//
// Surfaces every `:Literal` whose value names the Gitea PR-merge endpoint
// pattern (`.../pulls/{...}/merge`) anywhere in production code OUTSIDE
// the two explicitly authorised callers:
//
//   1. `crates/agentry-role-runtime/src/bin/ci_watcher_runner.rs` — the
//      ci-watcher role: polls CI, detects success, POSTs the merge call
//      for a live Walking brief (see `dispatch_ci_state`). This is the
//      hot-path merger for briefs whose CI resolves while the ci-watcher
//      leg is still alive.
//
//   2. `crates/orchestrator-runtime/src/fsm_merge_status.rs` — the
//      shipped-PR merge sweep (#1956 D2): a daemon-side background pass
//      that merges open PRs for briefs already in terminal Shipped state
//      when CI goes green AFTER the ci-watcher leg has exited. These two
//      callers are in deliberately SEPARATE bounded contexts (role-runner
//      vs daemon); they are never de-duplicated into a shared helper
//      (specs/concepts/orchestration.md ## BriefSequencer, D2 prose).
//      The race guard (sweep skips non-terminal Walking briefs) makes
//      double-merge the non-common path; a second POST to an already-merged
//      PR returns 405 (benign), so the guard does not need to be perfect.
//
// The fence catches format-string literals like
//   format!("https://{}/api/v1/repos/{}/{}/pulls/{}/merge", ...)
// and bare-string equivalents. It does NOT catch a hand-rolled split
// across multiple `concat!` arms (low-value evasion vector — reviewer
// catches it because the literal still names `/merge` somewhere).
//
// Filters:
// - `l.is_test = false` — production source only; integ tests that drive
//   the forge directly through HTTP mocks are exempt.
// - Two allowlisted callers, both explicitly documented above.
//
// Pre-existing violations confirmed pre-merge (2026-05-24, fsm-merge-rail
// audit):
//   grep -rn 'pulls/.*/merge' crates/ --include='*.rs' \
//     | grep -v ci_watcher_runner | grep -v tests
//   → 0 matches
//
// #1956 D2 addition (2026-06-13): fsm_merge_status.rs added as second
// authorised caller; zero new violations post-addition confirmed:
//   grep -rn 'pulls/.*/merge' crates/ --include='*.rs' \
//     | grep -v ci_watcher_runner | grep -v fsm_merge_status | grep -v tests
//   → 0 matches
//
// Usage:
//   cfdb violations --db <dir> --keyspace agentry \
//       --rule .cfdb/queries/arch-ban-role-merge-not-ci-watcher.cypher
//
// Expected: 0 violations on a clean tree. Any row is a violation.

MATCH (l:Literal)
WHERE l.value =~ '.*pulls/\\{[^}]*\\}/merge.*'
  AND l.is_test = false
  AND NOT l.file =~ '.*/agentry-role-runtime/src/bin/ci_watcher_runner\\.rs$'
  AND NOT l.file =~ '.*/orchestrator-runtime/src/fsm_merge_status\\.rs$'
RETURN l.value, l.crate, l.file, l.line
